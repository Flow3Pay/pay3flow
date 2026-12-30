//! OTC submits restricted commands and reconciles finalized escrow receipts.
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

mod fuel;
mod relay;

#[derive(Clone, Copy, PartialEq)]
enum Quote<'a> {
    Deposit(&'a str),
    Fuel,
    Preview,
    Withdrawal,
    Refund,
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

    async fn vault_quote(
        &self,
        source: &str,
        asset: &str,
        address: &str,
        amount: u128,
        kind: Quote<'_>,
    ) -> Result<Value> {
        let vault = self.vault_account(false)?;
        let deposit = matches!(kind, Quote::Deposit(_));
        let refund = kind == Quote::Refund;
        let mut request = json!({
            "dry":kind==Quote::Preview,"swapType":if refund {"EXACT_INPUT"} else {"EXACT_OUTPUT"},
            "slippageTolerance":0,"depositMode":"SIMPLE",
            "originAsset":source,"destinationAsset":asset,
            "depositType":"ORIGIN_CHAIN","recipientType":if kind==Quote::Fuel {"INTENTS"} else {"DESTINATION_CHAIN"},
            "recipient":if deposit {vault} else {address},
            "refundType":if kind==Quote::Fuel {"INTENTS"} else {"ORIGIN_CHAIN"},"refundTo":if deposit {address} else {vault},
            "amount":amount.to_string(),"quoteWaitingTimeMs":3000,
            "deadline":(Utc::now()+Duration::hours(24)).to_rfc3339_opts(chrono::SecondsFormat::Millis,true)
        });
        if let Quote::Deposit(order) = kind {
            if address.is_empty() {
                return Err(invalid("provide the sending wallet before a QR deposit"));
            }
            request["customRecipientMsg"] = json!(order);
        }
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
            || response["quoteRequest"]["appFees"]
                .as_array()
                .is_some_and(|fees| !fees.is_empty())
            || !quote["depositMemo"].is_null()
            || units(quote, if refund { "amountIn" } else { "amountOut" })? != amount
        {
            return Err(invalid("1Click quote differs from escrow terms"));
        }
        if matches!(kind, Quote::Withdrawal | Quote::Refund | Quote::Fuel) {
            // Signed projection from the 1Click SDK. The companion contract
            // checks the manager signature and binds it to the frozen order.
            let mut fields = request;
            fields.as_object_mut().unwrap().remove("depositMode");
            fields["timestamp"] = response["timestamp"].clone();
            for key in [
                "amountIn",
                "amountInFormatted",
                "amountInUsd",
                "minAmountIn",
                "amountOut",
                "amountOutFormatted",
                "amountOutUsd",
                "minAmountOut",
                "depositAddress",
                "deadline",
                "timeWhenInactive",
                "timeEstimate",
                "refundFee",
                "withdrawFee",
            ] {
                if !quote[key].is_null() && quote[key] != 0 && quote[key] != "" {
                    fields[key] = quote[key].clone();
                }
            }
            return Ok(json!({"fields":fields,"signature":response["signature"]}));
        }
        Ok(quote.clone())
    }

    async fn withdrawal_quote(&self, body: &Value, refund: bool) -> Result<Value> {
        let t = &body["vault_terms"];
        let net = units(t, "net")?;
        let budget = units(t, "budget")?;
        let (network, recipient, amount, kind) = if refund {
            (
                field(t, "network")?,
                field(t, "payer")?,
                budget
                    + units(&body["fee_policy"], "fee_units")?
                    + units(&body["fee_policy"], "execution_units")?,
                Quote::Refund,
            )
        } else {
            (
                field(&t["mirror"], "network")?,
                field(&t["mirror"], "payee")?,
                net,
                Quote::Withdrawal,
            )
        };
        let symbol = field(t, "symbol")?;
        let proposal = self
            .vault_quote(
                asset("near", symbol)?,
                asset(network, symbol)?,
                recipient,
                amount,
                kind,
            )
            .await?;
        if !refund && units(&proposal["fields"], "amountIn")? > budget {
            return Err(Error::RouteUnavailable);
        }
        Ok(proposal)
    }

    pub(super) async fn vault_deposit(
        &self,
        terms: &mut Value,
        seller: Option<&Value>,
        order: Uuid,
        target: Option<Uuid>,
        payee: &str,
        key: Option<&str>,
        execution: u128,
    ) -> Result<(String, u128)> {
        use sha2::{Digest, Sha256};
        let source = field(terms, "stablecoin_asset_id")?;
        let network = field(terms, "stablecoin_network")?;
        let symbol = field(terms, "stablecoin")?;
        let native = asset("near", symbol)?;
        let net = units(terms, "usdt_units")?;
        // A resting buyer funds one fixed ceiling for any enabled seller
        // network. No second wallet interaction is possible after funding.
        let networks = match seller {
            Some(s) => vec![field(s, "stablecoin_network")?.to_owned()],
            None => self.cfg.funding_networks(),
        };
        let mut budget = net;
        for dest in networks {
            let sample = match dest.as_str() {
                "near" => continue,
                "ethereum" => "0x0000000000000000000000000000000000000001",
                "solana" => "7cuUHfeapsxvtXWy2WsCPHpqrjXucV7A86ieYcDMzTjW",
                _ => return Err(Error::RouteUnavailable),
            };
            let recipient = seller
                .map(|s| field(s, "usdt_address"))
                .transpose()?
                .unwrap_or(sample);
            let price = self
                .vault_quote(
                    native,
                    asset(&dest, symbol)?,
                    recipient,
                    net,
                    Quote::Preview,
                )
                .await?;
            budget = budget.max(units(&price, "amountIn")?);
        }
        let fee = units(&terms["fee_policy"], "fee_units")?;
        let locked = budget
            .checked_add(fee)
            .and_then(|v| v.checked_add(execution))
            .ok_or(Error::RouteUnavailable)?;
        let commitment = json!([
            order,
            target,
            network,
            terms["usdt_units"],
            terms["ever_units"],
            budget.to_string(),
            terms["usdt_address"],
            payee,
            key
        ]);
        let digest = bs58::encode(Sha256::digest(serde_json::to_vec(&commitment)?)).into_string();
        let message = format!("v5:{symbol}:{locked}:{digest}");
        let q = self
            .vault_quote(
                source,
                native,
                field(terms, "usdt_address")?,
                locked,
                Quote::Deposit(&message),
            )
            .await?;
        let id = order_address(network, field(&q, "depositAddress")?)?;
        let gross = units(&q, "amountIn")?;
        if gross < net + fee {
            return Err(Error::RouteUnavailable);
        }
        let policy = &mut terms["fee_policy"];
        policy["execution_units"] = json!(execution.to_string());
        policy["route_cost_units"] = json!((gross - net - fee).to_string());
        policy["gross_units"] = json!(gross.to_string());
        terms["vault_message"] = json!(message);
        Ok((id, budget))
    }

    pub(super) async fn check_vault_credit(&self, route: &Value, hash: &str) -> Result<()> {
        let account = self.vault_account(false)?;
        let id = field(route, "vault_order")?;
        let policy = &route["fee_policy"];
        let locked = units(route, "vault_budget")?
            + units(policy, "fee_units")?
            + units(policy, "execution_units")?;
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
        if route["vault_contract"] != account
            || status.status != "SUCCESS"
            || !same(field(&response["quote"], "depositAddress")?, id)
            || request["originAsset"] != route["payer_asset_id"]
            || request["destinationAsset"] != asset("near", field(route, "stablecoin")?)?
            || request["depositType"] != "ORIGIN_CHAIN"
            || request["recipientType"] != "DESTINATION_CHAIN"
            || request["recipient"] != account
            || request["customRecipientMsg"] != route["vault_message"]
            || request["refundType"] != "ORIGIN_CHAIN"
            || request["refundTo"] != route["usdt_payer"]
            || units(details, "amountIn")? != units(policy, "gross_units")?
            || units(details, "amountOut")? != locked
            || !details["originChainTxHashes"]
                .as_array()
                .is_some_and(|list| {
                    list.iter()
                        .any(|tx| tx["hash"].as_str().is_some_and(|seen| same(seen, hash)))
                })
            || self
                .vault_view(account, "credited", json!({"id":route["vault_message"]}))
                .await?
                != true
        {
            return Err(Error::RouteUnavailable);
        }
        Ok(())
    }

    async fn delivery_receipt(&self, body: &Value, order: &Value) -> Result<String> {
        let id = field(&order["route"], "account")?;
        let status = self
            .near_intents
            .as_ref()
            .ok_or(Error::Disabled)?
            .status(id)
            .await?;
        let response = &status.raw["quoteResponse"];
        let request = &response["quoteRequest"];
        let details = &status.raw["swapDetails"];
        let t = &body["vault_terms"];
        let symbol = field(t, "symbol")?;
        let (network, recipient, minimum) = if order["phase"] == "Returning" {
            (field(t, "network")?, field(t, "payer")?, 1)
        } else {
            (
                field(&t["mirror"], "network")?,
                field(&t["mirror"], "payee")?,
                units(t, "net")?,
            )
        };
        if status.status != "SUCCESS"
            || response["quote"]["depositAddress"] != id
            || request["originAsset"] != asset("near", symbol)?
            || request["destinationAsset"] != asset(network, symbol)?
            || request["recipientType"] != "DESTINATION_CHAIN"
            || request["recipient"] != recipient
            || units(details, "amountIn")? != units(&order["route"], "input")?
            || units(details, "amountOut")? < minimum
        {
            return Err(Error::RouteUnavailable);
        }
        Ok(field(&details["destinationChainTxHashes"][0], "hash")?.to_owned())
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
        if let Err(error) = self.fuel_tick().await {
            tracing::warn!(%error,"otc.intents.refill_pending");
        }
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
        let vault = self.vault_account(false)?;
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
            "Refunded" if !refund && !paid => {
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
fn asset(network: &str, symbol: &str) -> Result<&'static str> {
    pay3flow_wallets::intents_asset::token(network, symbol).ok_or(Error::RouteUnavailable)
}
