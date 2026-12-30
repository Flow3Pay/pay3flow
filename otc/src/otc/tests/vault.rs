//! In-memory sponsor boundary for the PostgreSQL order and worker tests.
use super::{deposit, funding_request, p2p_fixture, Arc, Service, Uuid};
use axum::{extract::State, routing::post, Json, Router};
use serde_json::{json, Value};
use std::{collections::HashMap, sync::Mutex};

pub(super) fn enable(service: &mut Service) {
    let cfg = Arc::make_mut(&mut service.cfg);
    cfg.intents_vault = Some("escrow.near".into());
    cfg.intents_sponsor = Some(format!("{}/vault", cfg.relay_origin));
    cfg.fee_recipients.insert("near".into(), "fees.near".into());
}

const SOL: &str = "nep141:sol-c800a4bd850783ccb82c2b2c7e84175443606352.omft.near";
const MINT: &str = "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB";
const NEAR: &str = "nep141:usdt.tether-token.near";

type Orders = Arc<Mutex<HashMap<String, Value>>>;

pub(super) fn routes() -> Router {
    Router::new()
        .route("/vault", post(command))
        .with_state(Orders::default())
}

async fn command(State(orders): State<Orders>, Json(mut body): Json<Value>) -> Json<Value> {
    let mut orders = orders.lock().unwrap();
    let action = body["action"].as_str().unwrap().to_owned();
    let id = if action == "open" {
        let mut id = body["ever_wallet"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| format!("0x00000000{}", Uuid::new_v4().simple()));
        let units = |key: &str| body[key].as_str().unwrap().parse::<u128>().unwrap();
        let (token, cost) = match body["network"].as_str().unwrap() {
            "solana" => {
                id = bs58::encode([2; 32]).into_string();
                (MINT, 116123)
            }
            "near" => ("usdt.tether-token.near", 0),
            _ => (crate::otc::config::USDT, 0),
        };
        let gross = if body["buy"] == true {
            (units("net") * 103).div_ceil(100) + units("supplement") + cost
        } else {
            units("ever") + 50_000_000
        };
        body["token"] = json!(token);
        body["gross"] = json!(gross.to_string());
        orders.insert(id.clone(), json!({"phase":"Open","terms":body}));
        id
    } else {
        let id = body["id"].as_str().unwrap();
        let order = orders.get_mut(id).unwrap();
        match action.as_str() {
            "credit" => {
                order["terms"]["payer"] = body["payer"].clone();
                order["terms"]["payee"] = body["payee"].clone();
                order["phase"] = json!("Funded");
            }
            "pair" => {
                order["mirror"] = body["seller"].clone();
                order["phase"] = json!("Matched");
            }
            "settle" => {
                order["withdrawal"] = json!("withdraw.near");
                order["phase"] = match (body["refund"] == true, order["phase"].as_str().unwrap()) {
                    (true, "Funded") => json!("RefundSent"),
                    (true, "RefundSent") => json!("Refunded"),
                    (false, "Matched") if body["reference"].is_string() => json!("Sent"),
                    (false, "Sent") => json!("Settled"),
                    _ => panic!("out of order or repeated settlement"),
                };
            }
            _ => unreachable!(),
        }
        id.into()
    };
    Json(json!({"id":id,"order":orders[&id],"contract":"escrow.near","fee_recipient":"fees.near"}))
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn solana_bid_pays_the_route_cost_for_a_selected_near_ask() {
    use crate::otc::repo::temp_wallets as wallets;
    let (mut service, task, owner, taker) = p2p_fixture().await;
    enable(&mut service);
    let provider = service.near_intents.as_ref().unwrap();
    let mut tokens = provider.supported_tokens().await;
    tokens.push(crate::route_engine::NearToken {
        asset_id: SOL.into(),
        blockchain: "sol".into(),
        symbol: "USDT".into(),
        decimals: Some(6),
        contract_address: Some(MINT.into()),
    });
    provider.set_supported_tokens(tokens);
    let cfg = Arc::make_mut(&mut service.cfg);
    for network in ["near", "solana"] {
        cfg.p2p_chain_rpcs
            .insert(network.into(), cfg.ethereum_rpc.clone());
    }
    let mut ask = funding_request(false, None);
    ask.offer.stablecoin_network = "near".into();
    ask.offer.stablecoin_asset_id = Some(NEAR.into());
    ask.offer.usdt_address = "seller.near".into();
    ask.offer.usdt_amount = "5".into();
    let sale = service.fund_offer(&owner, "fund-sale", ask).await.unwrap();
    let selected = deposit(&service, &sale).await;
    let mut bid = funding_request(true, Some(selected));
    bid.offer.stablecoin_network = "solana".into();
    bid.offer.stablecoin_asset_id = Some(SOL.into());
    bid.offer.usdt_address = bs58::encode([3; 32]).into_string();
    bid.offer.usdt_amount = "5".into();
    let mirror = service
        .fund_offer(&taker, "fund-mirror", bid)
        .await
        .unwrap();
    assert_eq!(
        mirror["attempt"]["instructions"]["call"]["amount"],
        "5266123"
    );
    assert!(mirror["attempt"]["instructions"]["temp_wallet_id"].is_null());
    deposit(&service, &mirror).await;
    let client = service.pool.get().await.unwrap();
    assert!(wallets::due_ever_payouts(&client).await.unwrap().is_empty());
    service.vault_tick().await.unwrap();
    let payouts = wallets::due_ever_payouts(&client).await.unwrap();
    assert_eq!(payouts.len(), 1);
    let matched = &payouts[0].body;
    assert_eq!(matched["fee_policy"]["net_units"], "5000000");
    assert_eq!(matched["fee_policy"]["fee_units"], "150000");
    assert_eq!(matched["fee_policy"]["route_cost_units"], "116123");
    assert_eq!(matched["payer_asset_id"], SOL);
    assert_eq!(matched["stablecoin_asset_id"], NEAR);
    assert_eq!(matched["usdt_payee"], "seller.near");
    assert_eq!(
        matched["vault_seller"],
        sale["attempt"]["instructions"]["leg"]["recipient"]
    );
    drop(client);
    super::cleanup(service, task).await;
}
