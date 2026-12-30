//! One-shot receipt checks on the approving device. No listener or signing key.
//! A server export cannot substitute for independently confirmed instructions.
use super::{field, units, Error, Result, Service};
use crate::otc::{amount, chain::EvmNet, error::invalid, funding::order_address, model::Leg};
use serde_json::{json, Value};
use std::env;

pub async fn verify_intents() -> anyhow::Result<()> {
    let path = env::args()
        .nth(2)
        .ok_or_else(|| anyhow::anyhow!("expected local approved terms file"))?;
    let expected: Value = serde_json::from_slice(&std::fs::read(path)?)?;
    let proposal: Value = serde_json::from_reader(std::io::stdin().lock())?;
    let terms = checked_terms(&proposal, &expected)?;
    let mut config = deadpool_postgres::Config::new();
    config.dbname = Some("unused".into());
    let pool = config.create_pool(
        Some(deadpool_postgres::Runtime::Tokio1),
        tokio_postgres::NoTls,
    )?;
    let jwt = env::var("NEAR_INTENTS_JWT").ok();
    let provider =
        crate::route_engine::NearIntentsProvider::new("https://1click.chaindefuser.com", jwt)?;
    provider.load_supported_tokens().await?;
    let service = Service::build(
        pool,
        "https://localhost",
        &uuid::Uuid::new_v4().to_string(),
        &uuid::Uuid::new_v4().to_string(),
    )?
    .with_near_intents(provider);
    anyhow::ensure!(!service.cfg.demo && !service.cfg.temp_wallets);

    let vault = service.verify_vault(expected["swap"] == true).await?;
    let id = field(&expected, "id")?;
    let order = service.vault_view(vault, "order", json!({"id":id})).await?;
    let mirror = &terms["mirror"];
    if !mirror.is_null() {
        let network = field(mirror, "network")?;
        let asset = pay3flow_wallets::intents_asset::token(network, field(terms, "symbol")?)
            .ok_or(Error::RouteUnavailable)?;
        let cost = service
            .bridge_cost(network, asset, field(mirror, "payee")?)
            .await?;
        let net = units(terms, "net")?;
        anyhow::ensure!(
            units(mirror, "output")?
                .checked_sub(cost)
                .is_some_and(|v| v >= net),
            "bridge cost exceeds the approved reserve"
        );
    }
    let (method, args) = if order.is_null() {
        service
            .verify_deposits(vault, id, terms, units(&expected, "gross")?)
            .await?;
        ("lock", json!({"id":id,"terms":terms}))
    } else {
        anyhow::ensure!(
            order["terms"] == *terms && order["phase"] == "Matched",
            "no matching release due"
        );
        let receipt = field(&proposal, "reference")?;
        let paid_at = service.verify_release(&order, receipt).await?;
        (
            "release",
            json!({"id":id,"receipt":receipt,"paid_at":paid_at}),
        )
    };
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({"vault":vault,"method":method,"args":args}))?
    );
    Ok(())
}

fn checked_terms<'a>(proposal: &Value, expected: &'a Value) -> Result<&'a Value> {
    if !expected["swap"].is_boolean()
        || expected != &proposal["order"]
        || !expected["terms"].is_object()
    {
        return Err(invalid("proposal differs from independent order record"));
    }
    Ok(&expected["terms"])
}

impl Service {
    async fn verify_deposits(&self, vault: &str, id: &str, t: &Value, gross: u128) -> Result<()> {
        let network = field(t, "network")?;
        let symbol = field(t, "symbol")?;
        let asset = pay3flow_wallets::intents_asset::token(network, symbol)
            .ok_or(Error::RouteUnavailable)?;
        let net = units(t, "net")?;
        let budget = units(t, "budget")?;
        if !(1..=1_000_000_000_000).contains(&net) || !(net..=u64::MAX as u128).contains(&budget) {
            return Err(invalid("invalid order amount"));
        }
        let locked = budget + (net * 3).div_ceil(100);
        if gross < locked {
            return Err(invalid("underfunded order"));
        }
        let token = self
            .near_intents
            .as_ref()
            .ok_or(Error::Disabled)?
            .token_for_asset_id(
                &crate::route_engine::Asset::new(symbol, Some(network))?,
                asset,
            )
            .await?;
        if token.decimals != Some(6) {
            return Err(Error::RouteUnavailable);
        }
        let reference = field(t, "deposit")?;
        self.verify_input(
            reference,
            token.contract_address.as_deref().ok_or(Error::Disabled)?,
            Leg {
                chain: network.into(),
                amount: gross.to_string(),
                transfer_amount: gross.to_string(),
                sender: field(t, "payer")?.into(),
                recipient: id.into(),
            },
        )
        .await?;
        self.confirm_credit(vault, id, asset, gross, locked, reference)
            .await?;
        let mirror = &t["mirror"];
        if !mirror.is_null() {
            let ever = units(t, "ever")?;
            let reserve = amount::units(&self.cfg.p2p_ever_fee_reserve, 9)?;
            self.verify_input(
                field(mirror, "deposit")?,
                "",
                Leg {
                    chain: "everscale".into(),
                    amount: ever.to_string(),
                    transfer_amount: ever
                        .checked_add(reserve)
                        .ok_or(Error::RouteUnavailable)?
                        .to_string(),
                    sender: field(mirror, "payer")?.into(),
                    recipient: field(mirror, "wallet")?.into(),
                },
            )
            .await?;
        }
        Ok(())
    }

    async fn verify_input(&self, reference: &str, token: &str, leg: Leg) -> Result<()> {
        let chain = leg.chain.as_str();
        if order_address(chain, &leg.sender)? != leg.sender
            || order_address(chain, &leg.recipient)? != leg.recipient
        {
            return Err(invalid("noncanonical order address"));
        }
        let cfg = &self.cfg;
        let evidence = match chain {
            "ethereum" if cfg.p2p_rpc().len() >= 2 => {
                self.ethereum_evidence(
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
                self.solana_evidence(
                    reference,
                    &leg,
                    token,
                    cfg.p2p_chain_endpoints(chain).ok_or(Error::Disabled)?,
                )
                .await?
            }
            "near" => {
                self.near_evidence(
                    reference,
                    &leg,
                    token,
                    cfg.p2p_chain_endpoints(chain).ok_or(Error::Disabled)?,
                )
                .await?
            }
            "everscale" => self.everscale_deal_evidence(reference, &leg).await?,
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

        Ok(())
    }

    async fn verify_release(&self, order: &Value, receipt: &str) -> Result<u64> {
        let t = &order["terms"];
        let data=self.ever_agree(
            "query($id:String!){transactions(filter:{in_msg:{eq:$id}},limit:1){id now status aborted compute{success} action{success} out_messages{id src dst value bounced}}}",
            json!({"id":receipt})).await?;
        let tx = &data["transactions"][0];
        let paid_at = tx["now"].as_u64().ok_or(Error::Unavailable)?;
        if tx["status"] != 3
            || paid_at < order["matched_at"].as_u64().ok_or(Error::Unavailable)?
            || tx["aborted"] != false
            || tx["compute"]["success"] != true
            || tx["action"]["success"] != true
        {
            return Err(invalid("EVER payout not final"));
        }
        self.verify_ever_receipt(
            tx,
            field(&t["mirror"], "wallet")?,
            field(t, "ever_payee")?,
            units(t, "ever")?,
        )
        .await?;
        Ok(paid_at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{extract::State, routing::post, Json, Router};
    use std::sync::{
        atomic::{AtomicU64, Ordering::SeqCst},
        Arc,
    };

    #[test]
    fn refuse_redirect_even_with_genuine_deposits() {
        let expected = json!({"id":"bid","swap":true,"gross":"5150000","terms":{"mirror":{"payee":"seller.near"}}});
        let mut proposal = json!({"order":expected});
        assert!(checked_terms(&proposal, &expected).is_ok());
        proposal["order"]["terms"]["mirror"]["payee"] = json!("server.near");
        assert!(checked_terms(&proposal, &expected).is_err());
    }
    async fn ever(State(state): State<Arc<AtomicU64>>, Json(req): Json<Value>) -> Json<Value> {
        let tx = match req["variables"]["id"].as_str().unwrap() {
            "payout" => json!({"now":state.load(SeqCst),"status":3,"aborted":false,
            "compute":{"success":true},"action":{"success":true},"out_messages":[
            {"src":"ask","dst":"buyer","bounced":false,"id":"payment","value":"1000000000"}]}),
            "payment" => json!({"status":3,"account_addr":"buyer","balance_delta":"999999000"}),
            _ => unreachable!(),
        };
        Json(json!({"data":{"transactions":[tx]}}))
    }

    #[tokio::test]
    async fn check_ever_payout_time_and_credit_before_release() {
        let state = Arc::new(AtomicU64::new(199));
        let routes = Router::new()
            .route("/ever/a", post(ever))
            .route("/ever/b", post(ever))
            .with_state(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move { axum::serve(listener, routes).await.unwrap() });
        let mut service = crate::otc::tests::rpc_test_service();
        Arc::make_mut(&mut service.cfg).everscale_graphql =
            vec![format!("{base}/ever/a"), format!("{base}/ever/b")];
        let mut order = json!({"matched_at":200,"terms":{"mirror":{"wallet":"ask"},"ever_payee":"buyer","ever":"1000000000"}});
        assert!(service.verify_release(&order, "payout").await.is_err());
        state.store(201, SeqCst);
        assert_eq!(service.verify_release(&order, "payout").await.unwrap(), 201);
        order["terms"]["ever_payee"] = json!("other");
        assert!(service.verify_release(&order, "payout").await.is_err());
        task.abort();
        let _ = task.await;
    }
}
