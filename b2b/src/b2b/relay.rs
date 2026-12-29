//! Relay deposit-address quotes and authoritative request reads for the B2B pilot.

use std::time::Duration;

use anyhow::{bail, Context, Result};
use chrono::{DateTime, Utc};
use reqwest::{Client, Url};
use serde_json::{json, Value};

use crate::route_engine::{atomic_to_decimal, decimal_to_atomic, Amount, Asset};

use super::{Exact, QuoteTarget};

pub(super) const PROVIDER: &str = "relay";
pub(super) const TRON: u64 = 728126428;
pub(super) const TON: u64 = 224235520;
const TRON_USDT: &str = "TR7NHqjeKQxGTCi8q8ZY4pL8otSzgjLj6t";

#[derive(Clone, Copy)]
pub(super) struct Token {
    pub chain: u64,
    pub address: &'static str,
    pub decimals: u8,
    pub near_id: &'static str,
}

pub(super) fn token(asset: &Asset) -> Option<Token> {
    let (chain, address, decimals, near_id) =
        match (asset.symbol.as_str(), asset.location.as_deref()) {
            ("USDT", Some("tron")) => (
                TRON,
                TRON_USDT,
                6,
                "nep141:tron-d28a265909efecdcee7c5028585214ea0b96f015.omft.near",
            ),
            ("USDC", Some("base")) => (
                8453,
                "0x833589fcd6edb6e08f4c7c32d4f71b54bda02913",
                6,
                "nep141:base-0x833589fcd6edb6e08f4c7c32d4f71b54bda02913.omft.near",
            ),
            ("GRAM", Some("ton")) => (
                TON,
                "EQAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAM9c",
                9,
                "nep245:v2_1.omni.hot.tg:1117_",
            ),
            _ => return None,
        };
    Some(Token {
        chain,
        address,
        decimals,
        near_id,
    })
}

#[derive(Clone)]
pub(super) struct Relay {
    client: Client,
    origin: Url,
    key: String,
    fee_recipient: Option<String>,
    executable: bool,
}

pub(super) struct Quote {
    pub input: Amount,
    pub output: Amount,
    pub expires_at: Option<DateTime<Utc>>,
    pub raw: Value,
}

impl Relay {
    pub fn new(
        origin: &str,
        key: String,
        fee_recipient: Option<String>,
        executable: bool,
    ) -> Result<Self> {
        let origin = Url::parse(origin)?;
        let local_fixture = origin.scheme() == "http" && origin.host_str() == Some("127.0.0.1");
        if (!local_fixture
            && (origin.scheme() != "https" || origin.host_str() != Some("api.relay.link")))
            || origin.path() != "/"
            || origin.query().is_some()
            || origin.fragment().is_some()
            || !origin.username().is_empty()
            || origin.password().is_some()
        {
            bail!("invalid B2B Relay origin");
        }
        if let Some(address) = &fee_recipient {
            crate::route_execution::validate_otc_wallet_address("base", address)
                .context("invalid B2B Relay fee recipient")?;
        }
        let client = Client::builder()
            .timeout(Duration::from_secs(8))
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        Ok(Self {
            client,
            origin,
            key,
            fee_recipient,
            executable,
        })
    }

    pub fn is_executable(&self, fee_bps: u32) -> bool {
        self.executable && (fee_bps == 0 || self.fee_recipient.is_some())
    }

    pub fn fee_recipient(&self) -> Option<&str> {
        self.fee_recipient.as_deref()
    }

    pub async fn quote(
        &self,
        target: &QuoteTarget,
        fee_bps: u32,
        indicative: bool,
    ) -> Result<Quote> {
        let origin = token(&target.from).context("unsupported Relay source asset")?;
        let destination = token(&target.to).context("unsupported Relay receiving asset")?;
        if !indicative && (target.exact != Exact::Output || !self.is_executable(fee_bps)) {
            bail!("Relay checkout requires enabled exact-output execution");
        }
        let (trade_type, decimals) = match target.exact {
            Exact::Input => ("EXACT_INPUT", origin.decimals),
            Exact::Output => ("EXACT_OUTPUT", destination.decimals),
        };
        let amount = decimal_to_atomic(&target.amount.value, Some(decimals))?;
        let mut body = json!({
            "user": target.refund_address,
            "refundTo": target.refund_address,
            "recipient": target.recipient,
            "originChainId": origin.chain,
            "destinationChainId": destination.chain,
            "originCurrency": origin.address,
            "destinationCurrency": destination.address,
            "amount": amount,
            "tradeType": trade_type,
            "useDepositAddress": true,
            "strict": true,
            "indicativeQuote": indicative,
        });
        if let Some(recipient) = self.fee_recipient().filter(|_| fee_bps > 0) {
            body["appFees"] = json!([{ "recipient": recipient, "fee": fee_bps.to_string() }]);
        }
        let raw: Value = self
            .client
            .post(self.origin.join("quote/v3")?)
            .header("x-api-key", &self.key)
            .json(&body)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let quote = parse_quote(raw, target, origin, destination, &amount)?;
        if !indicative && fee_bps > 0 && !positive_atomic(&quote.raw["fees"]["app"]["amount"]) {
            bail!("Relay did not quote the requested platform fee");
        }
        Ok(quote)
    }

    pub async fn requests(&self, deposit: &str) -> Result<Vec<Value>> {
        let raw: Value = self
            .client
            .get(self.origin.join("requests/v3")?)
            .header("x-api-key", &self.key)
            .query(&[("depositAddress", deposit), ("limit", "20")])
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        raw["requests"]
            .as_array()
            .cloned()
            .context("missing Relay requests")
    }
}

fn positive_atomic(value: &Value) -> bool {
    value
        .as_str()
        .and_then(|text| text.parse::<u128>().ok())
        .is_some_and(|units| units > 0)
}

fn parse_quote(
    raw: Value,
    target: &QuoteTarget,
    origin: Token,
    destination: Token,
    amount: &str,
) -> Result<Quote> {
    let details = &raw["details"];
    if !details["recipient"]
        .as_str()
        .is_some_and(|recipient| same_address(recipient, &target.recipient, destination.chain))
    {
        bail!("Relay quote recipient mismatch");
    }
    let in_units = quote_amount(&details["currencyIn"], origin)?;
    let out_units = quote_amount(&details["currencyOut"], destination)?;
    let fixed = match target.exact {
        Exact::Input => in_units,
        Exact::Output => out_units,
    };
    if fixed != amount {
        bail!("Relay quote amount mismatch");
    }
    let expires_at = raw
        .pointer("/protocol/v2/orderData/output/deadline")
        .and_then(Value::as_i64)
        .and_then(|seconds| DateTime::from_timestamp(seconds, 0));
    Ok(Quote {
        input: Amount::new(
            atomic_to_decimal(in_units, origin.decimals)?,
            target.from.clone(),
        )?,
        output: Amount::new(
            atomic_to_decimal(out_units, destination.decimals)?,
            target.to.clone(),
        )?,
        expires_at,
        raw,
    })
}

fn quote_amount(value: &Value, token: Token) -> Result<&str> {
    let currency = &value["currency"];
    let address = currency["address"]
        .as_str()
        .context("missing Relay currency address")?;
    let matches_address = same_address(address, token.address, token.chain);
    if !matches_address
        || currency["chainId"].as_u64() != Some(token.chain)
        || currency["decimals"].as_u64() != Some(u64::from(token.decimals))
        || !positive_atomic(&value["amount"])
    {
        bail!("Relay quote currency or amount mismatch");
    }
    value["amount"]
        .as_str()
        .context("missing Relay atomic amount")
}

fn same_address(left: &str, right: &str, chain: u64) -> bool {
    match chain {
        8453 => left.eq_ignore_ascii_case(right),
        TON => pay3flow_wallets::canonical_ton_address(left).is_some_and(|address| {
            pay3flow_wallets::canonical_ton_address(right).as_deref() == Some(&address)
        }),
        _ => left == right,
    }
}

pub(super) fn strict_deposit(raw: &Value) -> Result<(&str, &str)> {
    let id = raw["requestId"]
        .as_str()
        .filter(|id| !id.is_empty())
        .context("missing Relay request ID")?;
    let steps = raw["steps"]
        .as_array()
        .context("missing Relay deposit step")?;
    if let [step] = steps.as_slice() {
        let deposit = &step["depositAddress"];
        if step["id"] == "deposit" && deposit["type"] == "strict" {
            let address = deposit["address"]
                .as_str()
                .context("missing Relay deposit address")?;
            crate::route_execution::validate_otc_wallet_address("tron", address)?;
            return Ok((id, address));
        }
    }
    bail!("Relay quote did not return a single strict deposit address")
}

pub(super) fn linked_request<'a>(
    rows: &'a [Value],
    deposit: &str,
    quote: &Value,
) -> Option<&'a Value> {
    use pay3flow_wallets::canonical_ton_address;
    let recipient = quote["recipient"]
        .as_str()
        .and_then(canonical_ton_address)?;
    let refund = quote["refund"].as_str()?;
    rows.iter()
        .filter(|row| {
            row["depositAddress"]["type"] == "strict"
                && row["depositAddress"]["address"] == deposit
                && row["refundTo"] == refund
                && row["recipient"]
                    .as_str()
                    .and_then(canonical_ton_address)
                    .as_deref()
                    == Some(&recipient)
                && row["depositAddress"]["depositTxHash"]
                    .as_str()
                    .is_some_and(|id| !id.is_empty())
                && row["duplicateDeposits"]["parentRequestId"].is_null()
                && row["supersededByRequestId"].is_null()
        })
        .min_by_key(|row| match row["status"].as_str() {
            Some("success") => 0,
            Some("refund") => 1,
            _ => 2,
        })
}

pub(super) fn successful_tx_hashes(row: &Value, chain: u64) -> impl Iterator<Item = &str> {
    row["data"]["outTxs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(move |tx| {
            if tx["chainId"].as_u64() == Some(chain) && tx["status"] == "success" {
                tx["txHash"].as_str().filter(|hash| !hash.is_empty())
            } else {
                None
            }
        })
}

pub(super) fn confirmed_refund<'a>(row: &'a Value, quote: &Value) -> Option<(&'a str, String)> {
    let address = quote["refund"].as_str()?;
    row["data"]["outTxs"].as_array()?.iter().find_map(|tx| {
        if tx["chainId"].as_u64() != Some(TRON) || tx["status"] != "success" {
            return None;
        }
        let hash = tx["txHash"].as_str().filter(|hash| !hash.is_empty())?;
        let impact = tx["stateChanges"].as_array()?.iter().find(|state| {
            state["address"] == address
                && state["change"]["data"]["tokenAddress"] == TRON_USDT
                && positive_atomic(&state["change"]["balanceDiff"])
        })?;
        Some((
            hash,
            atomic_to_decimal(impact["change"]["balanceDiff"].as_str()?, 6).ok()?,
        ))
    })
}

pub(super) fn collected_fee(row: &Value, quote: &Value) -> Option<(String, String)> {
    let recipient = quote["fee_recipient"].as_str()?;
    let fees = &row["data"]["appFees"];
    // Relay reports accrued fees in USDC. Require the actual entry, currency
    // and recipient together; the quote-time fee is never counted as revenue.
    if fees["currency"]["symbol"] != "USDC" || fees["currency"]["decimals"].as_u64() != Some(6) {
        return None;
    }
    let units = fees["actual"]
        .as_array()?
        .iter()
        .filter(|fee| {
            fee["recipient"]
                .as_str()
                .is_some_and(|address| address.eq_ignore_ascii_case(recipient))
        })
        .try_fold(0u128, |total, fee| {
            total.checked_add(fee["amount"].as_str()?.parse().ok()?)
        })?;
    if units == 0 {
        return None;
    }
    Some((
        recipient.into(),
        atomic_to_decimal(&units.to_string(), 6).ok()?,
    ))
}
