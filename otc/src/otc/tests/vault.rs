//! 1Click, verifier and finalized NEAR RPC fixtures.
use super::{deposit, funding_request, p2p_fixture, Arc, Service, Uuid};
use axum::{
    extract::{Query, State},
    routing::{get, post},
    Json, Router,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::{collections::HashMap, sync::Mutex};

pub(super) fn enable(service: &mut Service) {
    let cfg = Arc::make_mut(&mut service.cfg);
    cfg.verifier_token = Some("quota".into());
    cfg.intents_vault = Some("escrow.near".into());
    cfg.intents_swap_vault = Some("swap.near".into());
    let base = &cfg.relay_origin;
    cfg.p2p_chain_rpcs.insert(
        "near".into(),
        vec![format!("{base}/rpc/a"), format!("{base}/rpc/b")],
    );
    cfg.fee_recipients.insert("near".into(), "fees.near".into());
}

const SOL: &str = "nep141:sol-c800a4bd850783ccb82c2b2c7e84175443606352.omft.near";
const MINT: &str = "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB";
const NEAR: &str = "nep141:usdt.tether-token.near";

#[derive(Clone)]
struct Fixture {
    pool: crate::db::DbPool,
    polls: Arc<Mutex<HashMap<String, usize>>>,
}

pub(super) fn routes(pool: crate::db::DbPool) -> Router {
    Router::new()
        .route("/verify", post(verify))
        .route("/v0/quote", post(quote))
        .route("/v0/status", get(status))
        .route("/rpc/:reader", post(read))
        .with_state(Fixture {
            pool,
            polls: Default::default(),
        })
}

async fn quote(Json(request): Json<Value>) -> Json<Value> {
    let mut amount = request["amount"].as_str().unwrap().parse::<u128>().unwrap();
    let mut quote = json!({"amountOut":request["amount"]});
    if request["dry"] == true {
        assert_eq!(request["depositType"], "INTENTS");
        if request["originAsset"] == SOL && request["destinationAsset"] == NEAR {
            amount += 116123;
        } else if request["destinationAsset"] == SOL {
            amount += 25000;
        }
    } else if request["depositType"] == "INTENTS" {
        assert_eq!(request["swapType"], "EXACT_INPUT");
        assert_eq!(request["originAsset"], request["destinationAsset"]);
        assert_eq!(request["recipientType"], "DESTINATION_CHAIN");
        assert_eq!(request["refundType"], "INTENTS");
        assert!(matches!(
            request["refundTo"].as_str(),
            Some("escrow.near" | "swap.near")
        ));
        quote["minAmountOut"] = json!((amount
            - if request["destinationAsset"] == SOL {
                25000
            } else {
                0
            })
        .to_string());
        quote["depositAddress"] = json!("b".repeat(64));
    } else {
        assert_eq!(request["depositType"], "ORIGIN_CHAIN");
        assert_eq!(request["recipientType"], "INTENTS");
        assert_eq!(request["originAsset"], request["destinationAsset"]);
        assert!(matches!(
            request["recipient"].as_str(),
            Some("swap.near" | "escrow.near")
        ));
        if request["recipient"] == "escrow.near" && request["originAsset"] == SOL {
            amount += 1000;
        }
        quote["depositAddress"] = json!(match request["originAsset"].as_str().unwrap() {
            SOL => bs58::encode([2; 32]).into_string(),
            NEAR => format!("{}.near", Uuid::new_v4().simple()),
            _ => format!("0x00000000{}", Uuid::new_v4().simple()),
        });
    }
    quote["amountIn"] = json!(amount.to_string());
    Json(json!({"quoteRequest":request,"quote":quote}))
}

async fn status(
    State(f): State<Fixture>,
    Query(query): Query<HashMap<String, String>>,
) -> Json<Value> {
    let id = &query["depositAddress"];
    let db = f.pool.get().await.unwrap();
    let body: Value = db
        .query_one(
            "SELECT route FROM otc_offer_funding WHERE route->>'vault_order'=$1",
            &[id],
        )
        .await
        .unwrap()
        .get(0);
    let asset = &body["payer_asset_id"];
    let gross = &body["fee_policy"]["gross_units"];
    let locked = body["vault_budget"]
        .as_str()
        .unwrap()
        .parse::<u128>()
        .unwrap()
        + body["fee_policy"]["fee_units"]
            .as_str()
            .unwrap()
            .parse::<u128>()
            .unwrap();
    Json(
        json!({"status":"SUCCESS","quoteResponse":{"quote":{"depositAddress":id},
        "quoteRequest":{"originAsset":asset,"destinationAsset":asset,"depositType":"ORIGIN_CHAIN",
        "recipientType":"INTENTS","recipient":body["vault_contract"]}},
        "swapDetails":{"amountIn":gross,"amountOut":locked.to_string(),"originChainTxHashes":[
            {"hash":id},{"hash":format!("0x{}","a".repeat(64))},{"hash":format!("0x{}","9".repeat(64))}
        ]}}),
    )
}

async fn verify(
    State(f): State<Fixture>,
    headers: axum::http::HeaderMap,
    Json(req): Json<Value>,
) -> Json<Value> {
    assert_eq!(headers["authorization"], "Bearer quota");
    assert_eq!(req["verifier"], "a".repeat(64));
    let phase = match req["op"].as_str().unwrap() {
        "register" => {
            assert_eq!(req["registration"]["id"], req["id"]);
            assert!(req["registration"]["gross"].is_string());
            if req["registration"]["payee"] == "" {
                assert_eq!(req["registration"]["key"], "qr-public-key");
            }
            return Json(json!({"ok":true}));
        }
        "bind" => {
            assert_eq!(req["signature"], "qr-signature");
            return Json(json!({"ok":true}));
        }
        "lock" => {
            if matches!(
                req["terms"]["mirror"]["network"].as_str(),
                Some("ethereum" | "solana")
            ) {
                assert_eq!(req["account"], "b".repeat(64));
            }
            "Matched"
        }
        "route" if req["refund"] == true => "Returning",
        "route" => "Bridging",
        "release" => {
            assert!(req["receipt"].is_string());
            "Bridging"
        }
        "delivered" if req["refund"] == true => "Refunded",
        "delivered" => "Settled",
        "progress" => "Matched",
        "cancel_unfilled" => "Returning",
        _ => unreachable!(),
    };
    assert_eq!(req["nonce"], 42);
    assert_eq!(req["block"], STANDARD.encode([5u8; 32]));
    let db = f.pool.get().await.unwrap();
    db.execute("UPDATE otc_p2p_trades SET body=body || $1::jsonb WHERE body->>'vault_order'=$2 AND body ? 'fixture_auto'",
        &[&json!({"fixture_phase":phase}), &req["id"].as_str().unwrap()]).await.unwrap();
    Json(json!({"ok":true,"transaction":STANDARD.encode(b"signed")}))
}

async fn read(State(f): State<Fixture>, Json(req): Json<Value>) -> Json<Value> {
    if req["method"] == "block" {
        return Json(json!({"result":{"header":{"hash":bs58::encode([5u8;32]).into_string()}}}));
    }
    if req["method"] == "broadcast_tx_commit" {
        assert_eq!(req["params"][0], STANDARD.encode(b"signed"));
        return Json(json!({"result":{"transaction":{"hash":"broadcast"}}}));
    }
    if req["params"]["request_type"] == "view_access_key" {
        return Json(json!({"result":{"nonce":41}}));
    }
    assert_eq!(req["method"], "query");
    let params = &req["params"];
    assert_eq!(params["request_type"], "call_function");
    assert_eq!(params["finality"], "final");
    let args: Value = serde_json::from_slice(
        &STANDARD
            .decode(params["args_base64"].as_str().unwrap())
            .unwrap(),
    )
    .unwrap();
    let view = match params["method_name"].as_str().unwrap() {
        "config" => {
            json!({"version":3,"verifier":"a".repeat(64),"canister":"aaaaa-aa","swap":params["account_id"]=="swap.near","fee_recipient":"fees.near"})
        }
        "liquidity" => json!("0"),
        "order" => {
            let id = args["id"].as_str().unwrap();
            let db = f.pool.get().await.unwrap();
            let row = db
                .query_one(
                    "SELECT t.body,s.ever_state,s.ever_reference FROM otc_p2p_trades t
                JOIN otc_temp_settlements s ON s.trade_id=t.id WHERE t.body->>'vault_order'=$1",
                    &[&id],
                )
                .await
                .unwrap();
            let body: Value = row.get(0);
            assert_eq!(params["account_id"], body["vault_contract"]);
            let paid = row.get::<_, Option<String>>(1).as_deref() == Some("paid");
            let refund = body["offer_refund"] == "usd";
            let mut polls = f.polls.lock().unwrap();
            let count = polls.entry(id.to_owned()).or_default();
            let phase = if let Some(phase) = body["fixture_phase"].as_str() {
                phase
            } else if paid || refund {
                *count += 1;
                match (paid, *count > 2) {
                    (true, true) => "Settled",
                    (true, false) => "Bridging",
                    (false, true) => "Refunded",
                    (false, false) => "Returning",
                }
            } else {
                "Matched"
            };
            let mut terms = body["vault_terms"].clone();
            if body["fixture_tamper"] == true {
                terms["mirror"]["payee"] = json!("server.near");
            }
            if phase == "absent" {
                Value::Null
            } else {
                json!({"terms":terms,"route":{"account":"b".repeat(64)},"phase":phase,"fill_deadline":9999999999u64,"ever_reference":row.get::<_,Option<String>>(2)})
            }
        }
        _ => unreachable!(),
    };
    Json(json!({"result":{"result":serde_json::to_vec(&view).unwrap()}}))
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn solana_bid_pays_the_route_cost_for_a_selected_near_ask() {
    cross_network(false).await;
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn cancelled_unfilled_swap_returns_ever_without_collecting_a_fee() {
    cross_network(true).await;
}

async fn cross_network(cancel: bool) {
    use crate::otc::repo::temp_wallets as wallets;
    let (mut service, task, owner, taker) = p2p_fixture().await;
    enable(&mut service);
    enable_solana(&mut service).await;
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
    assert_eq!(mirror["terms"]["vault_contract"], "swap.near");
    let (attempt, id, proof) = super::deposit_proof(&mirror);
    assert!(service
        .credit_funding(attempt, id, &proof, Some("unrelated"))
        .await
        .is_err());
    deposit(&service, &mirror).await;
    let client = service.pool.get().await.unwrap();
    assert!(wallets::due_ever_payouts(&client).await.unwrap().is_empty());
    if cancel {
        client
            .execute(
                "UPDATE otc_p2p_trades SET body=body || $1::jsonb",
                &[&json!({"fixture_phase":"Refunded"})],
            )
            .await
            .unwrap();
        service.vault_tick().await.unwrap();
        let payouts = wallets::due_ever_payouts(&client).await.unwrap();
        assert_eq!(payouts.len(), 1);
        assert_eq!(payouts[0].body["offer_refund"], "ever");
        assert_eq!(payouts[0].body["ever_payee"], payouts[0].body["ever_payer"]);
        assert!(client
            .query("SELECT id FROM otc_p2p_fees", &[])
            .await
            .unwrap()
            .is_empty());
        drop(client);
        super::cleanup(service, task).await;
        return;
    }
    for flag in [
        json!({"fixture_tamper":true}),
        json!({"fixture_phase":"AwaitingFill","fixture_tamper":false}),
        json!({"fixture_phase":"Matched"}),
    ] {
        client
            .execute("UPDATE otc_p2p_trades SET body=body || $1::jsonb", &[&flag])
            .await
            .unwrap();
        assert!(wallets::due_ever_payouts(&client).await.unwrap().is_empty());
        service.vault_tick().await.unwrap();
    }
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

async fn enable_solana(service: &mut Service) {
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
    cfg.p2p_chain_rpcs
        .insert("solana".into(), cfg.ethereum_rpc.clone());
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn direct_solana_separates_inbound_and_bridge_costs_from_walletconnect_fee() {
    let (mut service, task, owner, taker) = p2p_fixture().await;
    enable(&mut service);
    enable_solana(&mut service).await;
    let mut selected = None;
    for (buy, actor) in [(false, &owner), (true, &taker)] {
        let mut request = funding_request(buy, selected);
        request.offer.stablecoin_network = "solana".into();
        request.offer.stablecoin_asset_id = Some(SOL.into());
        request.offer.usdt_address = bs58::encode([if buy { 3 } else { 4 }; 32]).into_string();
        request.offer.usdt_amount = "5".into();
        request.offer.payment_walletconnect = buy;
        let order = service.fund_offer(actor, "direct", request).await.unwrap();
        if buy {
            let fee = &order["terms"]["fee_policy"];
            assert_eq!(fee["fee_units"], "150000");
            assert_eq!(fee["connection_fee_units"], "0");
            assert_eq!(fee["route_cost_units"], "26000");
            assert_eq!(fee["gross_units"], "5176000");
            assert_eq!(order["terms"]["vault_contract"], "escrow.near");
        }
        selected = Some(deposit(&service, &order).await);
    }
    let db = service.pool.get().await.unwrap();
    db.execute(
        "UPDATE otc_p2p_trades SET body=body || $1::jsonb",
        &[&json!({"fixture_auto":true,"fixture_phase":"absent"})],
    )
    .await
    .unwrap();
    service.vault_tick().await.unwrap();
    assert!(crate::otc::repo::temp_wallets::due_ever_payouts(&db)
        .await
        .unwrap()
        .is_empty());
    service.vault_tick().await.unwrap();
    let payouts = crate::otc::repo::temp_wallets::due_ever_payouts(&db)
        .await
        .unwrap();
    let terms = &payouts[0].body["vault_terms"];
    assert_eq!(terms["budget"], "5025000");
    assert_eq!(terms["mirror"]["output"], "5025000");
    drop(db);
    super::cleanup(service, task).await;
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn unattended_order_verifies_and_relays_each_step_without_operator_votes() {
    use crate::otc::repo::temp_wallets;
    let (mut service, task, owner, taker) = p2p_fixture().await;
    enable(&mut service);
    let sale = service
        .fund_offer(&owner, "sale", funding_request(false, None))
        .await
        .unwrap();
    let selected = deposit(&service, &sale).await;
    let bid = service
        .fund_offer(&taker, "bid", funding_request(true, Some(selected)))
        .await
        .unwrap();
    deposit(&service, &bid).await;
    let db = service.pool.get().await.unwrap();
    db.execute(
        "UPDATE otc_p2p_trades SET body=body || $1::jsonb",
        &[&json!({"fixture_auto":true,"fixture_phase":"absent"})],
    )
    .await
    .unwrap();
    service.vault_tick().await.unwrap();
    assert!(temp_wallets::due_ever_payouts(&db)
        .await
        .unwrap()
        .is_empty());
    service.vault_tick().await.unwrap();
    let payouts = temp_wallets::due_ever_payouts(&db).await.unwrap();
    assert_eq!(payouts.len(), 1);
    temp_wallets::set_ever_state(
        &db,
        &payouts[0].trade_id,
        "paid",
        Some("external-message"),
        None,
    )
    .await
    .unwrap();
    for fee in ["accrued", "accrued", "collected"] {
        service.vault_tick().await.unwrap();
        assert_eq!(
            db.query_one("SELECT state FROM otc_p2p_fees", &[])
                .await
                .unwrap()
                .get::<_, String>(0),
            fee
        );
    }
    drop(db);
    super::cleanup(service, task).await;
}
