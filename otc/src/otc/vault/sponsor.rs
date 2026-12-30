//! Run on an independent host behind an authenticated reverse proxy. The
//! public OTC process never loads this key. The only signed receiver is the
//! configured vault, with zero attached deposit and fixed method names.
use super::{field, units, Command, Error, Result, Service};
use crate::otc::{amount, chain::EvmNet, error::invalid, funding::order_address, model::Leg};
use axum::{extract::State, routing::post, Json, Router};
use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::{Duration, Utc};
use near_api_types::{
    transaction::{actions::FunctionCallAction, SignedTransaction, Transaction, TransactionV0},
    AccountId, Action, CryptoHash, NearGas, NearToken, SecretKey,
};
use serde_json::{json, Value};
use std::{env, sync::Arc};

struct Sponsor {
    service: Service,
    account: AccountId,
    key: SecretKey,
    vault: AccountId,
    endpoints: Vec<String>,
    fee: String,
    jwt: Option<String>,
    nonce: tokio::sync::Mutex<()>,
}

pub async fn run() -> anyhow::Result<()> {
    // Chain readers share the service type. No DB connection, session route,
    // treasury, or settlement worker is started in the sponsor process.
    let mut config = deadpool_postgres::Config::new();
    config.dbname = Some("unused".into());
    let pool = config.create_pool(
        Some(deadpool_postgres::Runtime::Tokio1),
        tokio_postgres::NoTls,
    )?;
    let jwt = env::var("NEAR_INTENTS_JWT").ok();
    let provider = crate::route_engine::NearIntentsProvider::new(
        "https://1click.chaindefuser.com",
        jwt.clone(),
    )?;
    provider.load_supported_tokens().await?;
    let service = Service::build(
        pool,
        "https://localhost",
        &uuid::Uuid::new_v4().to_string(),
        &uuid::Uuid::new_v4().to_string(),
    )?
    .with_near_intents(provider);
    anyhow::ensure!(!service.cfg.demo && !service.cfg.temp_wallets);
    let sponsor = Sponsor {
        account: env::var("OTC_OBSERVER_ACCOUNT")?.parse()?,
        key: env::var("OTC_OBSERVER_FUNCTION_KEY")?
            .parse()
            .map_err(|_| anyhow::anyhow!("invalid observer key"))?,
        vault: env::var("OTC_INTENTS_VAULT")?.parse()?,
        fee: service
            .cfg
            .fee_recipients
            .get("near")
            .ok_or(Error::Disabled)?
            .clone(),
        endpoints: service
            .cfg
            .p2p_chain_endpoints("near")
            .ok_or(Error::Disabled)?
            .to_vec(),
        service,
        jwt,
        nonce: tokio::sync::Mutex::new(()),
    };
    let config = sponsor.view("config", json!({})).await?;
    anyhow::ensure!(
        config["version"] == 1
            && config["observer"] == sponsor.account.as_str()
            && config["fee_recipient"] == sponsor.fee,
        "unexpected vault configuration"
    );
    for endpoint in sponsor.endpoints.iter().take(2) {
        let rpc = json!({"jsonrpc":"2.0","id":1,"method":"query","params":{
            "request_type":"view_access_key","finality":"final","account_id":sponsor.account.as_str(),
            "public_key":sponsor.key.public_key().to_string()}});
        let result = sponsor.service.near_read(endpoint, rpc).await?;
        anyhow::ensure!(
            restricted_key(&result["result"]["permission"], sponsor.vault.as_str()),
            "observer requires a limited function-call key for the vault"
        );
    }
    let routes = Router::new()
        .route("/v1/order", post(handle))
        .with_state(Arc::new(sponsor));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:8097").await?;
    axum::serve(listener, routes).await?;
    Ok(())
}

fn restricted_key(permission: &Value, vault: &str) -> bool {
    let methods = [
        "open",
        "credit",
        "pair",
        "dispatch",
        "returned",
        "delivered",
    ];
    let key = &permission["FunctionCall"];
    key["receiver_id"] == vault
        && key["allowance"].is_string()
        && key["method_names"].as_array().is_some_and(|names| {
            names.len() == methods.len() && methods.iter().all(|m| names.iter().any(|n| n == *m))
        })
}

async fn handle(
    State(s): State<Arc<Sponsor>>,
    Json(command): Json<Command>,
) -> Result<Json<Value>> {
    let id = match command {
        Command::Open {
            buy,
            network,
            asset,
            symbol,
            net,
            ever,
            supplement,
            payer,
            payee,
            target,
            ever_wallet,
        } => {
            let net = amount::integer(&net)?;
            let ever = amount::integer(&ever)?;
            let extra = amount::integer(&supplement)?;
            if !matches!(network.as_str(), "ethereum" | "near" | "solana")
                || !matches!(symbol.as_str(), "USDT" | "USDC")
                || !(1..=1_000_000_000_000).contains(&net)
                || !(1..=1_000_000_000_000_000_000_000).contains(&ever)
                || (extra != 0 && extra != s.service.cfg.connection_fee_units()?)
            {
                return Err(invalid("invalid escrow terms"));
            }
            let token = s
                .service
                .near_intents
                .as_ref()
                .ok_or(Error::Disabled)?
                .token_for_asset_id(
                    &crate::route_engine::Asset::new(&symbol, Some(&network))?,
                    &asset,
                )
                .await?;
            if token.decimals != Some(6) {
                return Err(Error::RouteUnavailable);
            }
            let token = token.contract_address.ok_or(Error::RouteUnavailable)?;
            let mut budget = net;
            let (id, gross) = if buy {
                // A resting bid can only match on the input network. Preview
                // addresses are used exclusively for non-executable dry runs.
                let dest = match &target {
                    Some(id) => s.order(id).await?["terms"].clone(),
                    None => json!({"asset":asset,"payee":match network.as_str() {
                        "near"=>"intents.near",
                        "ethereum"=>"0x0000000000000000000000000000000000000001",
                        _=>"EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
                    }}),
                };
                let preview = s
                    .quote(
                        true,
                        false,
                        &asset,
                        field(&dest, "asset")?,
                        field(&dest, "payee")?,
                        net,
                    )
                    .await?;
                budget = budget.max(units(&preview, "amountIn")?);
                let locked = budget
                    .checked_add((net * 3).div_ceil(100) + extra)
                    .ok_or(Error::RouteUnavailable)?;
                let deposit = s.quote(false, true, &asset, &asset, &payer, locked).await?;
                let gross = units(&deposit, "amountIn")?;
                let address = order_address(&network, field(&deposit, "depositAddress")?)?;
                (address, gross)
            } else {
                let gross = ever + amount::units(&s.service.cfg.p2p_ever_fee_reserve, 9)?;
                (
                    order_address("everscale", &ever_wallet.ok_or(Error::Disabled)?)?,
                    gross,
                )
            };
            let terms = json!({"buy":buy,"network":network,"symbol":symbol,"asset":asset,"token":token,
                "net":net.to_string(),"ever":ever.to_string(),"budget":budget.to_string(),
                "gross":gross.to_string(),"supplement":supplement,"payer":payer,"payee":payee,"target":target});
            s.call("open", json!({"id":id,"terms":terms})).await?;
            id
        }
        Command::Credit {
            id,
            payer,
            payee,
            reference,
        } => {
            let order = s.order(&id).await?;
            let terms = &order["terms"];
            if order["phase"] == "Open" {
                s.credit(&id, &order, &payer, &payee, &reference).await?;
            } else if terms["payer"] != payer || terms["payee"] != payee {
                return Err(invalid("credit changed"));
            }
            id
        }
        Command::Pair { id, seller } => {
            let order = s.order(&id).await?;
            if order["phase"] == "Funded" {
                s.call("pair", json!({"id":id,"seller":seller})).await?;
            } else if order["mirror"] != seller {
                return Err(invalid("different mirror"));
            }
            id
        }
        Command::Settle {
            id,
            reference,
            refund,
        } => {
            s.settle(&id, reference.as_deref(), refund).await?;
            id
        }
    };
    Ok(Json(
        json!({"contract":s.vault.as_str(),"fee_recipient":s.fee,"id":id,"order":s.order(&id).await?}),
    ))
}

fn locked(terms: &Value) -> Result<u128> {
    Ok(units(terms, "budget")?
        + (units(terms, "net")? * 3).div_ceil(100)
        + units(terms, "supplement")?)
}

impl Sponsor {
    async fn order(&self, id: &str) -> Result<Value> {
        let order = self.view("order", json!({"id":id})).await?;
        if order.is_null() {
            return Err(Error::NotFound);
        }
        Ok(order)
    }

    async fn view(&self, method: &str, args: Value) -> Result<Value> {
        let mut previous = None;
        for endpoint in self.endpoints.iter().take(2) {
            let rpc = json!({"jsonrpc":"2.0","id":1,"method":"query","params":{
                "request_type":"call_function","finality":"final","account_id":self.vault.as_str(),
                "method_name":method,"args_base64":STANDARD.encode(serde_json::to_vec(&args)?)}});
            let response = self.service.near_read(endpoint, rpc).await?;
            let bytes: Vec<u8> = serde_json::from_value(response["result"]["result"].clone())?;
            let value: Value = serde_json::from_slice(&bytes)?;
            if previous.as_ref().is_some_and(|other| other != &value) {
                return Err(Error::Unavailable);
            }
            previous = Some(value);
        }
        previous.ok_or(Error::Unavailable)
    }

    async fn call(&self, method: &'static str, args: Value) -> Result<()> {
        let _guard = self.nonce.lock().await;
        let public_key = self.key.public_key();
        let nonce = self
            .service
            .near_access_key_nonce(
                &self.endpoints,
                self.account.as_str(),
                &public_key.to_string(),
            )
            .await?;
        let transaction = Transaction::V0(TransactionV0 {
            signer_id: self.account.clone(),
            public_key,
            nonce: nonce + 1,
            receiver_id: self.vault.clone(),
            block_hash: CryptoHash(self.service.near_recent_block_hash(&self.endpoints).await?),
            actions: vec![Action::FunctionCall(Box::new(FunctionCallAction {
                method_name: method.into(),
                args: serde_json::to_vec(&args)?,
                gas: NearGas::from_gas(120_000_000_000_000),
                deposit: NearToken::from_yoctonear(0),
            }))],
        });
        let signed = SignedTransaction::new(self.key.sign(transaction.get_hash()), transaction);
        let bytes = borsh::to_vec(&signed).map_err(|_| invalid("NEAR encoding failed"))?;
        let rpc = json!({"jsonrpc":"2.0","id":1,"method":"send_tx","params":{
            "signed_tx_base64":STANDARD.encode(bytes),"wait_until":"FINAL"}});
        let response = self.service.near_read(&self.endpoints[0], rpc).await?;
        if response["result"]["final_execution_status"] != "FINAL"
            || response["result"]["status"].get("SuccessValue").is_none()
        {
            return Err(Error::RouteUnavailable);
        }
        Ok(())
    }

    async fn quote(
        &self,
        dry: bool,
        deposit: bool,
        source: &str,
        asset: &str,
        address: &str,
        amount: u128,
    ) -> Result<Value> {
        let vault = self.vault.as_str();
        let refund_origin = deposit && !address.is_empty();
        let request = json!({
            "dry":dry,"swapType":if deposit || dry {"EXACT_OUTPUT"} else {"EXACT_INPUT"},
            "slippageTolerance":0,"depositMode":"SIMPLE",
            "originAsset":source,
            "destinationAsset":asset,
            "depositType":if deposit {"ORIGIN_CHAIN"} else {"INTENTS"},
            "recipientType":if deposit {"INTENTS"} else {"DESTINATION_CHAIN"},
            "recipient":if deposit {vault} else {address},
            "refundType":if refund_origin {"ORIGIN_CHAIN"} else {"INTENTS"},
            "refundTo":if refund_origin {address} else {vault},
            "amount":amount.to_string(),"quoteWaitingTimeMs":3000,
            "deadline":(Utc::now()+if deposit {Duration::hours(24)} else {Duration::minutes(15)}).to_rfc3339_opts(chrono::SecondsFormat::Millis,true)
        });
        let provider = self.service.near_intents.as_ref().ok_or(Error::Disabled)?;
        let mut builder = self
            .service
            .http
            .post(provider.endpoint("quote"))
            .json(&request);
        if let Some(jwt) = &self.jwt {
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
            || units(
                quote,
                if deposit || dry {
                    "amountOut"
                } else {
                    "amountIn"
                },
            )? != amount
        {
            return Err(invalid("1Click quote differs from escrow terms"));
        }
        Ok(quote.clone())
    }

    async fn credit(
        &self,
        id: &str,
        order: &Value,
        payer: &str,
        payee: &str,
        reference: &str,
    ) -> Result<()> {
        let t = &order["terms"];
        let buy = t["buy"] == true;
        let network = field(t, "network")?;
        let chain = if buy { network } else { "everscale" };
        if order_address(chain, payer)? != payer
            || (!payee.is_empty()
                && order_address(if buy { "everscale" } else { network }, payee)? != payee)
        {
            return Err(invalid("noncanonical escrow address"));
        }
        let leg = Leg {
            chain: chain.into(),
            amount: field(t, if buy { "gross" } else { "ever" })?.into(),
            transfer_amount: field(t, "gross")?.into(),
            sender: payer.into(),
            recipient: id.into(),
        };
        let token = field(t, "token")?;
        let cfg = &self.service.cfg;
        let evidence = match chain {
            "ethereum" if cfg.p2p_rpc().len() >= 2 => {
                self.service
                    .ethereum_evidence(
                        reference,
                        &leg,
                        None,
                        &EvmNet {
                            chain_id: 1,
                            rpcs: cfg.p2p_rpc().to_vec(),
                            usdt: token.into(),
                        },
                    )
                    .await?
            }
            "solana" => {
                self.service
                    .solana_evidence(
                        reference,
                        &leg,
                        token,
                        cfg.p2p_chain_endpoints(chain).ok_or(Error::Disabled)?,
                    )
                    .await?
            }
            "near" => {
                self.service
                    .near_evidence(
                        reference,
                        &leg,
                        token,
                        cfg.p2p_chain_endpoints(chain).ok_or(Error::Disabled)?,
                    )
                    .await?
            }
            "everscale" => {
                self.service
                    .everscale_deal_evidence(reference, &leg)
                    .await?
            }
            _ => return Err(Error::Disabled),
        }
        .ok_or(Error::Unavailable)?;
        if !evidence.canonical
            || !evidence.finalized
            || !evidence.successful
            || serde_json::to_value(evidence.leg)? != serde_json::to_value(leg)?
        {
            return Err(invalid("unconfirmed deposit"));
        }
        let received = if buy {
            let status = self
                .service
                .near_intents
                .as_ref()
                .ok_or(Error::Disabled)?
                .status(id)
                .await?;
            let locked = locked(t)?;
            confirm(
                &status.raw,
                id,
                (field(t, "asset")?, field(t, "asset")?),
                self.vault.as_str(),
                units(t, "gross")?,
                locked,
                Some(reference),
            )?;
            locked
        } else {
            // The application supplies the EVER wallet. Reject a historical
            // transfer even if the address and amount happen to match.
            if evidence.included_at.timestamp()
                < order["opened_at"].as_i64().ok_or(Error::Unavailable)?
            {
                return Err(invalid("EVER deposit predates the order"));
            }
            units(t, "gross")?
        };
        self.call(
            "credit",
            json!({"id":id,"payer":payer,"payee":payee,"received":received.to_string()}),
        )
        .await
    }

    async fn settle(&self, id: &str, reference: Option<&str>, refund: bool) -> Result<()> {
        let order = self.order(id).await?;
        let t = &order["terms"];
        let phase = field(&order, "phase")?;
        if t["buy"] != true || refund != reference.is_none() {
            return Err(invalid("invalid settlement"));
        }
        let (dest, amount, minimum) = if refund {
            (t.clone(), locked(t)?, 1)
        } else {
            let seller = field(&order, "mirror")?;
            let mirror = self.order(seller).await?;
            if mirror["mirror"] != id {
                return Err(invalid("unmatched offer"));
            }
            if phase == "Matched" {
                let data=self.service.ever_agree(
                    "query($id:String!){transactions(filter:{in_msg:{eq:$id}},limit:1){id now status aborted compute{success} action{success} out_messages{id src dst value bounced}}}",
                    json!({"id":reference})).await?;
                let tx = &data["transactions"][0];
                if tx["status"] != 3
                    || tx["now"].as_u64().ok_or(Error::Unavailable)?
                        < order["matched_at"].as_u64().ok_or(Error::Unavailable)?
                    || tx["aborted"] != false
                    || tx["compute"]["success"] != true
                    || tx["action"]["success"] != true
                {
                    return Err(invalid("EVER payout not final"));
                }
                self.service
                    .verify_ever_receipt(tx, seller, field(t, "payee")?, units(t, "ever")?)
                    .await?;
            }
            (
                mirror["terms"].clone(),
                units(t, "budget")?,
                units(t, "net")?,
            )
        };
        let asset = field(&dest, "asset")?;
        let recipient = field(&dest, if refund { "payer" } else { "payee" })?;
        match (phase, refund) {
            ("Funded", true) | ("Matched", false) => {
                let quote = self
                    .quote(false, false, field(t, "asset")?, asset, recipient, amount)
                    .await?;
                if units(&quote, "minAmountOut")? < minimum {
                    return Err(Error::IntentsQuoteOverBudget);
                }
                let receiver = field(&quote, "depositAddress")?;
                self.call(
                    "dispatch",
                    json!({"id":id,"receiver":receiver,"refund":refund}),
                )
                .await
            }
            ("Sent", false) | ("RefundSent", true) => {
                let receiver = field(&order, "withdrawal")?;
                let status = self
                    .service
                    .near_intents
                    .as_ref()
                    .ok_or(Error::Disabled)?
                    .status(receiver)
                    .await?;
                if status.raw["status"] == "REFUNDED" {
                    let response = &status.raw["quoteResponse"];
                    let request = &response["quoteRequest"];
                    if response["quote"]["depositAddress"] != receiver
                        || request["originAsset"] != t["asset"]
                        || request["depositType"] != "INTENTS"
                        || request["refundType"] != "INTENTS"
                        || request["refundTo"] != self.vault.as_str()
                        || units(&status.raw["swapDetails"], "refundedAmount")? != amount
                    {
                        return Err(Error::RouteUnavailable);
                    }
                    return self
                        .call(
                            "returned",
                            json!({"id":id,"receiver":receiver,
                        "amount":amount.to_string()}),
                        )
                        .await;
                }
                confirm(
                    &status.raw,
                    receiver,
                    (field(t, "asset")?, asset),
                    recipient,
                    amount,
                    minimum,
                    None,
                )?;
                self.call("delivered", json!({"id":id})).await
            }
            _ => Ok(()),
        }
    }
}

// Finality on the source chain alone does not prove that the vault received
// the swap. Likewise mt_transfer success does not prove delivery to the seller.
fn same_address(a: &str, b: &str) -> bool {
    a == b || (a.starts_with("0x") && a.eq_ignore_ascii_case(b))
}

fn confirm(
    status: &Value,
    id: &str,
    (source, asset): (&str, &str),
    recipient: &str,
    input: u128,
    minimum: u128,
    origin: Option<&str>,
) -> Result<()> {
    let response = &status["quoteResponse"];
    let request = &response["quoteRequest"];
    let details = &status["swapDetails"];
    let inbound = origin.is_some();
    if status["status"] != "SUCCESS"
        || !same_address(field(&response["quote"], "depositAddress")?, id)
        || request["originAsset"] != source
        || request["destinationAsset"] != asset
        || request["depositType"] != if inbound { "ORIGIN_CHAIN" } else { "INTENTS" }
        || request["recipientType"]
            != if inbound {
                "INTENTS"
            } else {
                "DESTINATION_CHAIN"
            }
        || !same_address(field(request, "recipient")?, recipient)
        || units(details, "amountIn")? != input
        || units(details, "amountOut")? < minimum
        || origin.is_some_and(|hash| {
            !details["originChainTxHashes"]
                .as_array()
                .is_some_and(|list| {
                    list.iter().any(|tx| {
                        tx["hash"]
                            .as_str()
                            .is_some_and(|seen| same_address(seen, hash))
                    })
                })
        })
    {
        return Err(Error::RouteUnavailable);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn observer_rejects_full_access_wrong_receiver_and_unrestricted_methods() {
        let mut p = json!({"FunctionCall":{"receiver_id":"vault.near","allowance":"100000",
            "method_names":["credit","open","pair","dispatch","returned","delivered"]}});
        assert!(restricted_key(&p, "vault.near"));
        assert!(!restricted_key(&p, "other.near"));
        assert!(!restricted_key(&json!("FullAccess"), "vault.near"));
        p["FunctionCall"]["method_names"] = json!([]);
        assert!(!restricted_key(&p, "vault.near"));
    }

    #[test]
    fn require_success_for_this_deposit_asset_amount_and_destination() {
        let mut status = json!({"status":"SUCCESS","quoteResponse":{"quote":{"depositAddress":"deposit"},
            "quoteRequest":{"originAsset":"sol","destinationAsset":"sol","depositType":"ORIGIN_CHAIN",
            "recipientType":"INTENTS","recipient":"vault.near"}},"swapDetails":{"amountIn":"5150001",
            "amountOut":"5150000","originChainTxHashes":[{"hash":"signature"}]}});
        let check = |s: &Value| {
            confirm(
                s,
                "deposit",
                ("sol", "sol"),
                "vault.near",
                5150001,
                5150000,
                Some("signature"),
            )
        };
        check(&status).unwrap();
        for path in [
            "/status",
            "/quoteResponse/quoteRequest/recipient",
            "/quoteResponse/quoteRequest/destinationAsset",
            "/swapDetails/originChainTxHashes/0/hash",
            "/swapDetails/amountOut",
            "/swapDetails/amountIn",
        ] {
            let mut wrong = status.clone();
            *wrong.pointer_mut(path).unwrap() = json!("1");
            assert!(check(&wrong).is_err());
        }
        status["status"] = json!("REFUNDED");
        assert!(check(&status).is_err());
    }
}

#[cfg(test)]
mod settlement_tests;
