//! Immutable Internet Computer verifier. No operator, application key, upgrade
//! hook, generic signature request, URL override or caller-provided proof.
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

mod evidence;
mod gateway;
#[path = "../../../core/wallets/src/intents_asset.rs"]
mod intents_asset;

type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    direct: String,
    swap: String,
    // API quota only. Even the holder cannot bypass receipt checks.
    access_sha256: String,
    rpcs: BTreeMap<String, [String; 2]>,
}

#[derive(Clone, Deserialize, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
struct Registration {
    id: String,
    order: String,
    target: Option<String>,
    buy: bool,
    vault: String,
    network: String,
    symbol: String,
    net: String,
    ever: String,
    gross: String,
    budget: String,
    output: String,
    payer: String,
    payee: String,
    key: Option<String>,
}

#[derive(Default)]
struct Registry {
    deposits: BTreeMap<String, (Registration, u64)>,
    orders: BTreeMap<String, String>,
    locks: BTreeMap<String, Value>,
    sellers: BTreeMap<String, String>,
    transactions: BTreeMap<String, Vec<String>>,
}

fn check(ok: bool) -> Result<()> {
    ok.then_some(()).ok_or("order or receipt mismatch")
}

fn field<'a>(data: &'a Value, key: &str) -> Result<&'a str> {
    data[key].as_str().ok_or("missing field")
}

fn decode<const N: usize>(s: &str) -> Result<[u8; N]> {
    STANDARD
        .decode(s)
        .ok()
        .and_then(|v| v.try_into().ok())
        .ok_or("bad encoding")
}

fn units(s: &str) -> Result<u128> {
    let n: u128 = s.parse().map_err(|_| "invalid units")?;
    check(n.to_string() == s && n <= u64::MAX as u128)?;
    Ok(n)
}

impl Registry {
    fn register(&mut self, cfg: &Config, r: Registration, at: u64) -> Result<()> {
        check(r.vault == cfg.direct || (r.buy && r.vault == cfg.swap))?;
        check(intents_asset::token(&r.network, &r.symbol).is_some())?;
        check(
            !r.id.is_empty()
                && r.id.len() <= 128
                && r.id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".:-_".contains(&b)),
        )?;
        if r.id.starts_with("0x") || !r.buy {
            check(r.id == r.id.to_ascii_lowercase())?;
        }
        check(
            !r.order.is_empty()
                && !self.orders.contains_key(&r.order)
                && !self.deposits.contains_key(&r.id),
        )?;
        let net = units(&r.net)?;
        check((1..=1_000_000_000_000).contains(&net) && units(&r.ever)? > 0)?;
        if r.buy {
            let budget = units(&r.budget)?;
            check(
                units(&r.gross)? >= budget + (net * 3).div_ceil(100)
                    && budget >= units(&r.output)?
                    && units(&r.output)? >= net,
            )?;
            check(r.vault == cfg.direct || r.target.is_some())?;
        } else {
            check(units(&r.gross)? >= units(&r.ever)?)?;
        }
        if r.payee.is_empty() {
            decode::<32>(r.key.as_deref().ok_or("missing destination key")?)?;
        }
        self.orders.insert(r.order.clone(), r.id.clone());
        self.deposits.insert(r.id.clone(), (r, at));
        Ok(())
    }

    // A QR order may have an unknown payout address at deposit. Only the
    // browser that committed its key before then can complete that field.
    fn bind(&mut self, id: &str, payee: &str, signature: &str) -> Result<()> {
        let (r, _) = self.deposits.get_mut(id).ok_or("unknown deposit")?;
        check(!payee.is_empty() && payee.len() <= 128 && (r.payee.is_empty() || r.payee == payee))?;
        let key = decode(r.key.as_deref().ok_or("fixed destination")?)?;
        let message = format!("pay3flow/otc/v3\n{}\n{}\n{}", r.order, id, payee);
        ed25519_dalek::VerifyingKey::from_bytes(&key)
            .map_err(|_| "invalid key")?
            .verify_strict(
                message.as_bytes(),
                &ed25519_dalek::Signature::from_bytes(&decode(signature)?),
            )
            .map_err(|_| "unauthorized destination")?;
        r.payee = payee.into();
        Ok(())
    }

    fn pair(&self, id: &str, t: &Value) -> Result<Pair> {
        let (b, bt) = self.deposits.get(id).ok_or("unknown bid")?;
        check(
            b.buy
                && t["network"] == b.network
                && t["symbol"] == b.symbol
                && t["net"] == b.net
                && t["ever"] == b.ever
                && t["budget"] == b.budget
                && (b.payer.is_empty() || t["payer"] == b.payer)
                && t["ever_payee"] == b.payee,
        )?;
        let m = &t["mirror"];
        let seller = if m.is_null() {
            None
        } else {
            let (s, st) = self
                .deposits
                .get(field(m, "wallet")?)
                .ok_or("unknown seller")?;
            check(
                !s.buy
                    && !s.payee.is_empty()
                    && !b.payee.is_empty()
                    && s.net == b.net
                    && s.ever == b.ever
                    && s.symbol == b.symbol
                    && m["payee"] == s.payee
                    && (s.payer.is_empty() || m["payer"] == s.payer)
                    && m["network"] == s.network
                    && m["net"] == b.net
                    && m["ever"] == b.ever
                    && m["output"] == b.output
                    && b.target.as_ref().is_none_or(|target| target == &s.order)
                    && s.target.as_ref().is_none_or(|target| target == &b.order),
            )?;
            Some((s.clone(), *st))
        };
        Ok(Pair {
            bid: b.clone(),
            at: *bt,
            seller,
        })
    }

    // Recheck after every await. Two simultaneous proposals must not reuse
    // a seller, even across the two NEAR contracts.
    fn commit(&mut self, id: &str, t: &Value) -> Result<()> {
        let pair = self.pair(id, t)?;
        check(self.locks.get(id).is_none_or(|locked| locked == t))?;
        if let Some((s, _)) = pair.seller {
            check(self.sellers.get(&s.id).is_none_or(|buyer| buyer == id))?;
            self.sellers.insert(s.id, id.into());
        }
        self.locks.insert(id.into(), t.clone());
        Ok(())
    }
}

struct Pair {
    bid: Registration,
    at: u64,
    seller: Option<(Registration, u64)>,
}

// NEAR TransactionV0: one FunctionCall, no deposit and no caller-supplied
// actions. Borsh tuples serialize their fields sequentially (no tuple tag).
fn transaction(
    public: [u8; 32],
    nonce: u64,
    block: [u8; 32],
    vault: &str,
    method: &str,
    args: &Value,
) -> Result<Vec<u8>> {
    let action = (
        2u8,
        method,
        args.to_string().into_bytes(),
        280_000_000_000_000u64,
        0u128,
    );
    borsh::to_vec(&(
        hex::encode(public),
        0u8,
        public,
        nonce,
        vault,
        block,
        vec![action],
    ))
    .map_err(|_| "serialization failed")
}

#[cfg(test)]
mod tests;
