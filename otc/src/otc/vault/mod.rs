//! The application can propose a match and observe finalized state. It has
//! no signer, withdrawal address, approval endpoint or executable swap quote.
use super::{
    amount,
    error::{invalid, Error, Result},
    funding::order_address,
    repo, Service,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::{Duration, Utc};
use serde_json::{json, Value};
use uuid::Uuid;

mod relay;

#[derive(Clone, Copy, PartialEq)]
enum Quote {
    Deposit,
    Preview,
    Withdrawal,
}

pub(super) fn field<'a>(data: &'a Value, key: &str) -> Result<&'a str> {
    data[key]
        .as_str()
        .ok_or_else(|| invalid("missing Intents order field"))
}

fn units(data: &Value, key: &str) -> Result<u128> {
    amount::integer(field(data, key)?)
}

impl Service {
    pub(super) fn vault_account(&self, swap: bool) -> Result<&str> {
        if swap {
            &self.cfg.intents_swap_vault
        } else {
            &self.cfg.intents_vault
        }
        .as_deref()
        .ok_or(Error::Disabled)
    }

    async fn vault_view(&self, account: &str, method: &str, args: Value) -> Result<Value> {
        let endpoints = self
            .cfg
            .p2p_chain_endpoints("near")
            .ok_or(Error::Disabled)?;
        let rpc = json!({"jsonrpc":"2.0","id":1,"method":"query","params":{
            "request_type":"call_function","finality":"final","account_id":account,
            "method_name":method,"args_base64":STANDARD.encode(serde_json::to_vec(&args)?)}});
        let mut previous = None;
        for endpoint in endpoints.iter().take(2) {
            let response = self.near_read(endpoint, rpc.clone()).await?;
            let bytes: Vec<u8> = serde_json::from_value(response["result"]["result"].clone())?;
            let value: Value = serde_json::from_slice(&bytes)?;
            if previous.as_ref().is_some_and(|other| other != &value) {
                return Err(Error::Unavailable);
            }
            previous = Some(value);
        }
        previous.ok_or(Error::Unavailable)
    }

    pub(super) async fn verify_vault(&self, swap: bool) -> Result<&str> {
        self.deployment(swap).await?;
        self.vault_account(swap)
    }

    // Executable quotes transfer the same asset. Only the vault exchanges
    // tokens. The verifier independently checks the complete withdrawal.
    async fn vault_quote(
        &self,
        vault: &str,
        source: &str,
        asset: &str,
        address: &str,
        amount: u128,
        kind: Quote,
    ) -> Result<Value> {
        let deposit = kind == Quote::Deposit;
        let withdrawing = kind == Quote::Withdrawal;
        if kind != Quote::Preview && source != asset {
            return Err(Error::RouteUnavailable);
        }
        let refund_origin = deposit && !address.is_empty();
        let request = json!({
            "dry":kind==Quote::Preview,"swapType":if withdrawing {"EXACT_INPUT"} else {"EXACT_OUTPUT"},"slippageTolerance":0,"depositMode":"SIMPLE",
            "originAsset":source,"destinationAsset":asset,
            "depositType":if deposit {"ORIGIN_CHAIN"} else {"INTENTS"},
            "recipientType":if deposit {"INTENTS"} else {"DESTINATION_CHAIN"},
            "recipient":if deposit {vault} else {address},
            "refundType":if refund_origin {"ORIGIN_CHAIN"} else {"INTENTS"},
            "refundTo":if refund_origin {address} else {vault},
            "amount":amount.to_string(),"quoteWaitingTimeMs":3000,
            "deadline":(Utc::now()+Duration::hours(24)).to_rfc3339_opts(chrono::SecondsFormat::Millis,true)
        });
        let provider = self.near_intents.as_ref().ok_or(Error::Disabled)?;
        let mut builder = self.http.post(provider.endpoint("quote")).json(&request);
        if let Ok(jwt) = std::env::var("NEAR_INTENTS_JWT") {
            builder = builder.bearer_auth(jwt);
        }
        let response: Value = builder.send().await?.error_for_status()?.json().await?;
        let quote = &response["quote"];
        if !request
            .as_object()
            .unwrap()
            .iter()
            .all(|(k, v)| response["quoteRequest"][k] == *v)
            || !quote["depositMemo"].is_null()
            || units(quote, if withdrawing { "amountIn" } else { "amountOut" })? != amount
        {
            return Err(invalid("1Click quote differs from escrow terms"));
        }
        Ok(quote.clone())
    }

    async fn withdrawal_quote(&self, body: &Value, refund: bool) -> Result<Value> {
        let t = &body["vault_terms"];
        let m = &t["mirror"];
        let (network, recipient, input, minimum) = if refund {
            let net = units(t, "net")?;
            (
                field(t, "network")?,
                field(t, "payer")?,
                units(t, "budget")? + (net * 3).div_ceil(100),
                1,
            )
        } else {
            (
                field(m, "network")?,
                field(m, "payee")?,
                units(m, "output")?,
                units(t, "net")?,
            )
        };
        if network == "near" {
            return Ok(Value::Null);
        }
        let asset = pay3flow_wallets::intents_asset::token(network, field(t, "symbol")?)
            .ok_or(Error::RouteUnavailable)?;
        let q = self
            .vault_quote(
                field(body, "vault_contract")?,
                asset,
                asset,
                recipient,
                input,
                Quote::Withdrawal,
            )
            .await?;
        if units(&q, "minAmountOut")? < minimum {
            return Err(Error::RouteUnavailable);
        }
        Ok(json!(field(&q, "depositAddress")?))
    }

    pub(super) async fn vault_deposit(
        &self,
        terms: &mut Value,
        seller: Option<&Value>,
        swap: bool,
    ) -> Result<(String, u128, u128)> {
        let vault = self.verify_vault(swap).await?;
        let source = field(terms, "stablecoin_asset_id")?;
        let network = field(terms, "stablecoin_network")?;
        let net = units(terms, "usdt_units")?;
        let dest = seller.unwrap_or(terms);
        let asset = field(dest, "stablecoin_asset_id")?;
        let recipient = match seller {
            Some(s) => field(s, "usdt_address")?,
            None => match network {
                "near" => "intents.near",
                "ethereum" => "0x0000000000000000000000000000000000000001",
                // Dry pricing requires a recipient. Use a sample owner
                // without an associated token account to include its rent.
                "solana" => "7cuUHfeapsxvtXWy2WsCPHpqrjXucV7A86ieYcDMzTjW",
                _ => return Err(Error::RouteUnavailable),
            },
        };
        let output = if field(dest, "stablecoin_network")? == "near" {
            net
        } else {
            let price = self
                .vault_quote(vault, asset, asset, recipient, net, Quote::Preview)
                .await?;
            units(&price, "amountIn")?.max(net)
        };
        let budget = if swap {
            let preview = self
                .vault_quote(vault, source, asset, recipient, net, Quote::Preview)
                .await?;
            output.max(units(&preview, "amountIn")?)
        } else {
            output
        };
        let fee = (net * 3).div_ceil(100);
        let locked = budget.checked_add(fee).ok_or(Error::RouteUnavailable)?;
        let deposit = self
            .vault_quote(
                vault,
                source,
                source,
                field(terms, "usdt_address")?,
                locked,
                Quote::Deposit,
            )
            .await?;
        let id = order_address(network, field(&deposit, "depositAddress")?)?;
        let gross = units(&deposit, "amountIn")?;
        if gross < locked || units(&terms["fee_policy"], "fee_units")? != fee {
            return Err(Error::RouteUnavailable);
        }
        let policy = &mut terms["fee_policy"];
        policy["route_cost_units"] = json!((gross - net - fee).to_string());
        policy["gross_units"] = json!(gross.to_string());
        Ok((id, budget, output))
    }

    async fn confirm_credit(
        &self,
        vault: &str,
        id: &str,
        asset: &str,
        gross: u128,
        locked: u128,
        hash: &str,
    ) -> Result<()> {
        let status = self
            .near_intents
            .as_ref()
            .ok_or(Error::Disabled)?
            .status(id)
            .await?;
        let response = &status.raw["quoteResponse"];
        let request = &response["quoteRequest"];
        let details = &status.raw["swapDetails"];
        let same = |a: &str, b: &str| a == b || (a.starts_with("0x") && a.eq_ignore_ascii_case(b));
        if status.status != "SUCCESS"
            || !same(field(&response["quote"], "depositAddress")?, id)
            || request["originAsset"] != asset
            || request["destinationAsset"] != asset
            || request["depositType"] != "ORIGIN_CHAIN"
            || request["recipientType"] != "INTENTS"
            || request["recipient"] != vault
            || units(details, "amountIn")? != gross
            || units(details, "amountOut")? != locked
            || !details["originChainTxHashes"]
                .as_array()
                .is_some_and(|list| {
                    list.iter()
                        .any(|tx| tx["hash"].as_str().is_some_and(|seen| same(seen, hash)))
                })
        {
            return Err(Error::RouteUnavailable);
        }
        Ok(())
    }

    pub(super) async fn check_vault_credit(&self, route: &Value, hash: &str) -> Result<()> {
        let account = self.vault_account(route["vault_swap"] == true)?;
        if route["vault_contract"] != account {
            return Err(Error::Disabled);
        }
        let policy = &route["fee_policy"];
        self.confirm_credit(
            account,
            field(route, "vault_order")?,
            field(route, "payer_asset_id")?,
            units(policy, "gross_units")?,
            units(route, "vault_budget")?
                .checked_add(units(policy, "fee_units")?)
                .ok_or(Error::RouteUnavailable)?,
            hash,
        )
        .await
    }
    /// Reconcile from finalized vault state on every pass, including after a
    /// lost response. Only mark the DB fee collected after its callback.
    pub(super) async fn vault_tick(&self) -> Result<()> {
        let client = self.pool.get().await?;
        if repo::metrics::control_demo(&client)
            .await?
            .is_some_and(|mode| mode != self.cfg.demo)
        {
            return Err(Error::Disabled);
        }
        let rows = client.query("SELECT s.trade_id,t.body,s.ever_reference,s.ever_state,s.intents_progress
            FROM otc_temp_settlements s JOIN otc_p2p_trades t ON t.id=s.trade_id
            WHERE t.body ? 'vault_order' AND s.state='awaiting_payment'
            AND ((t.state='cancelled' AND t.body->>'offer_refund'='usd') OR
                (t.state='delivery_pending' AND (s.ever_state='paid' OR s.intents_progress IS NULL)))
            ORDER BY s.last_polled_at NULLS FIRST, s.trade_id LIMIT 20", &[]).await?;
        drop(client);
        for row in rows {
            let trade: Uuid = row.get(0);
            let body: Value = row.get(1);
            let paid = row.get::<_, Option<String>>(3).as_deref() == Some("paid");
            let result = self.advance_vault(trade, &body, paid, row.get(2)).await;
            let client = self.pool.get().await?;
            repo::temp_wallets::mark_polled(&client, &trade).await?;
            if let Err(error) = result {
                tracing::warn!(%trade,%error,"otc.intents.reconciliation_pending");
                client.execute("UPDATE otc_temp_settlements SET last_error=$2 WHERE trade_id=$1 AND state='awaiting_payment'",
                    &[&trade,&error.to_string()]).await?;
            }
        }
        Ok(())
    }

    async fn advance_vault(
        &self,
        trade: Uuid,
        body: &Value,
        paid: bool,
        reference: Option<String>,
    ) -> Result<()> {
        let id = field(body, "vault_order")?.to_owned();
        let refund = body["offer_refund"] == "usd";
        let vault = self.vault_account(body["vault_swap"] == true)?;
        if body["vault_contract"] != vault {
            return Err(Error::Disabled);
        }
        let order = self.vault_view(vault, "order", json!({"id":id})).await?;
        if order.is_null() {
            return self.relay_action(body, &order, None).await;
        }
        if order["terms"] != body["vault_terms"]
            || order["terms"]["mirror"].is_null() != refund
            || (paid
                && !order["ever_reference"].is_null()
                && order["ever_reference"] != json!(reference))
        {
            return Err(invalid("vault order differs from trade"));
        }
        self.relay_action(body, &order, reference.as_deref().filter(|_| paid))
            .await?;
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        match field(&order, "phase")? {
            "Matched" if !paid && !refund => {
                tx.execute(
                    "UPDATE otc_temp_settlements SET intents_progress='matched',last_error=NULL
                    WHERE trade_id=$1 AND state='awaiting_payment' AND intents_progress IS NULL",
                    &[&trade],
                )
                .await?;
            }
            "Settled"
                if paid
                    && !refund
                    && reference.is_some()
                    && order["ever_reference"] == json!(reference) =>
            {
                tx.execute(
                    "UPDATE otc_temp_settlements SET state='settled',last_error=NULL,reference=$2
                    WHERE trade_id=$1 AND ever_state='paid'",
                    &[&trade, &order["delivery"].as_str().unwrap_or(&id)],
                )
                .await?;
                repo::p2p::collect_fee(&tx, &trade).await?;
                repo::p2p::finish_trade(&tx, &trade).await?;
            }
            "Refunded" if !refund && !paid && body["vault_swap"] == true => {
                // A cancelled unfilled swap cannot subsequently become Matched.
                // Return EVER through the original seller's existing worker.
                if tx.execute("UPDATE otc_temp_settlements SET intents_progress='unfilled',last_error=NULL,reference=$2
                        WHERE trade_id=$1 AND state='awaiting_payment' AND ever_state IS NULL AND intents_progress IS NULL",
                    &[&trade,&order["delivery"].as_str().unwrap_or(&id)]).await? == 1 {
                    tx.execute("UPDATE otc_p2p_trades SET state='cancelled',updated_at=now(),
                        body=body || jsonb_build_object('offer_refund','ever','ever_payee',body->'ever_payer')
                        WHERE id=$1 AND state='delivery_pending'", &[&trade]).await?;
                    tx.execute("UPDATE otc_public_offers SET state='cancelled' WHERE state='taken' AND id IN
                        (SELECT unnest(ARRAY[offer_id,mirror_offer_id]) FROM otc_p2p_trades WHERE id=$1)", &[&trade]).await?;
                    tx.execute("DELETE FROM otc_p2p_fees WHERE trade_id=$1 AND state='accrued'", &[&trade]).await?;
                }
            }
            "Refunded" if refund && !paid => {
                tx.execute(
                    "UPDATE otc_temp_settlements SET state='refunded',last_error=NULL,reference=$2
                    WHERE trade_id=$1 AND ever_state IS NULL",
                    &[&trade, &order["delivery"].as_str().unwrap_or(&id)],
                )
                .await?;
            }
            _ => tracing::debug!(%trade,phase=?order["phase"],"otc.intents.pending"),
        }
        tx.commit().await?;
        Ok(())
    }
}
