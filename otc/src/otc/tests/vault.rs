//! 1Click and finalized NEAR RPC fixtures.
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
    cfg.command_key = Some(STANDARD.encode([3u8; 32]));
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

#[derive(Clone, Default)]
pub(super) struct Scenario {
    views: Arc<Mutex<Value>>,
    commands: Arc<Mutex<Vec<Value>>>,
}

#[derive(Clone)]
struct Fixture {
    scenario: Scenario,
    pool: crate::db::DbPool,
    polls: Arc<Mutex<HashMap<String, usize>>>,
}

pub(super) fn routes(pool: crate::db::DbPool, scenario: Scenario) -> Router {
    Router::new()
        .route("/v0/quote", post(quote))
        .route("/v0/status", get(status))
        .route("/rpc/:reader", post(read))
        .with_state(Fixture {
            scenario,
            pool,
            polls: Default::default(),
        })
}

async fn quote(Json(request): Json<Value>) -> Json<Value> {
    let mut amount = request["amount"].as_str().unwrap().parse::<u128>().unwrap();
    let mut quote = json!({"amountOut":request["amount"]});
    assert_eq!(request["depositType"], "ORIGIN_CHAIN");
    if request["destinationAsset"] == "nep141:wrap.near" {
        assert_eq!(request["recipientType"], "INTENTS");
        assert_eq!(request["recipient"], "escrow.near");
        assert_eq!(request["amount"], "100000000000000000000000");
        assert_eq!(request["refundType"], "INTENTS");
        quote["refundFee"] = json!("0");
        amount = 249000;
    } else {
        assert_eq!(request["refundType"], "ORIGIN_CHAIN");
        assert_eq!(request["recipientType"], "DESTINATION_CHAIN");
    }
    if request.get("customRecipientMsg").is_some() {
        assert_eq!(request["destinationAsset"], NEAR);
        assert_eq!(request["recipient"], "escrow.near");
        assert_ne!(request["refundTo"], "escrow.near");
        assert_ne!(request["refundTo"], "");
        if request["originAsset"] == SOL {
            amount += 1000;
        }
        quote["depositAddress"] = json!(match request["originAsset"].as_str().unwrap() {
            SOL => bs58::encode([2; 32]).into_string(),
            NEAR => format!("{}.near", Uuid::new_v4().simple()),
            _ => format!("0x00000000{}", Uuid::new_v4().simple()),
        });
    } else {
        assert_eq!(request["originAsset"], NEAR);
        assert_eq!(request["refundTo"], "escrow.near");
        if request["destinationAsset"] == SOL && request["swapType"] == "EXACT_OUTPUT" {
            amount += 25000;
        }
        quote["depositAddress"] = json!("b".repeat(64));
    }
    quote["amountIn"] = json!(amount.to_string());
    Json(json!({"quoteRequest":request,"quote":quote,"timestamp":"now","signature":"quote"}))
}
async fn status(
    State(f): State<Fixture>,
    Query(query): Query<HashMap<String, String>>,
) -> Json<Value> {
    let id = &query["depositAddress"];
    if id == &"a".repeat(64) {
        return Json(json!({"status":"REFUNDED"}));
    }
    let db = f.pool.get().await.unwrap();
    if id == &"b".repeat(64) {
        let body: Value = db
            .query_one(
                "SELECT body FROM otc_p2p_trades ORDER BY created_at DESC LIMIT 1",
                &[],
            )
            .await
            .unwrap()
            .get(0);
        let refund = body["offer_refund"] == "usd";
        let dest = if refund {
            &body["usdt_payer"]
        } else {
            &body["usdt_payee"]
        };
        return Json(
            json!({"status":"SUCCESS","quoteResponse":{"quote":{"depositAddress":id},
            "quoteRequest":{"originAsset":NEAR,"destinationAsset":body["stablecoin_asset_id"],"recipientType":"DESTINATION_CHAIN","recipient":dest}},
            "swapDetails":{"amountIn":body["vault_budget"],"amountOut":body["usdt_units"],"destinationChainTxHashes":[{"hash":"delivered"}]}}),
        );
    }
    let body: Value = db
        .query_one(
            "SELECT route FROM otc_offer_funding WHERE route->>'vault_order'=$1",
            &[id],
        )
        .await
        .unwrap()
        .get(0);
    let gross = &body["fee_policy"]["gross_units"];
    let locked = gross.as_str().unwrap().parse::<u128>().unwrap()
        - if body["payer_asset_id"] == SOL {
            1000
        } else {
            0
        };
    Json(
        json!({"status":body["fixture_status"].as_str().unwrap_or("SUCCESS"),"quoteResponse":{"quote":{"depositAddress":id},
        "quoteRequest":{"originAsset":body["payer_asset_id"],"destinationAsset":NEAR,"depositType":"ORIGIN_CHAIN",
        "refundType":"ORIGIN_CHAIN","refundTo":body["usdt_payer"],"customRecipientMsg":body["vault_message"],
        "recipientType":"DESTINATION_CHAIN","recipient":body["vault_contract"]}},
        "swapDetails":{"amountIn":gross,"amountOut":locked.to_string(),"originChainTxHashes":[
            {"hash":bs58::encode([7u8; 32]).into_string()},{"hash":id},{"hash":format!("0x{}","a".repeat(64))},{"hash":format!("0x{}","9".repeat(64))}
        ]}}),
    )
}
async fn command(f: &Fixture, encoded: &str) {
    use near_api_types::{transaction::TransactionV0, Action};
    // NEAR V0 wire format omits the enum tag, followed by an Ed25519 signature.
    let bytes = STANDARD.decode(encoded).unwrap();
    let (payload, signature) = bytes.split_at(bytes.len() - 65);
    assert_eq!(signature[0], 0);
    let tx: TransactionV0 = borsh::from_slice(payload).unwrap();
    assert_eq!(tx.signer_id, tx.receiver_id);
    assert_eq!(tx.receiver_id.as_str(), "escrow.near");
    assert_eq!(tx.nonce, 42);
    assert_eq!(tx.actions.len(), 1);
    let Action::FunctionCall(call) = &tx.actions[0] else {
        panic!()
    };
    assert_eq!(call.method_name, "command");
    assert_eq!(call.deposit.as_yoctonear(), 0);
    let req: Value = serde_json::from_slice(&call.args).unwrap();
    f.scenario.commands.lock().unwrap().push(req.clone());
    let phase = match req["op"].as_str().unwrap() {
        "refuel" | "fuel_step" | "recover_fuel" => return,
        "register" => {
            assert_eq!(req["registration"]["id"], req["id"]);
            if req["registration"]["payee"] == "" {
                assert!(req["registration"]["key"].is_string());
                assert_eq!(req["payee"].is_string(), req["signature"].is_string());
            }
            return;
        }
        "lock" => "Pricing",
        "route" => {
            assert_eq!(req["quote"]["fields"]["depositAddress"], "b".repeat(64));
            "Matched"
        }
        "release" => {
            assert!(req["receipt"].is_string());
            "Bridging"
        }
        "delivered" => {
            assert_eq!(req["receipt"], "delivered");
            "Settled"
        }
        _ => unreachable!(),
    };
    let db = f.pool.get().await.unwrap();
    db.execute("UPDATE otc_p2p_trades SET body=body || $1::jsonb WHERE body->>'vault_order'=$2 AND body ? 'fixture_auto'",
        &[&json!({"fixture_phase":phase}), &req["id"].as_str().unwrap()]).await.unwrap();
}
async fn read(State(f): State<Fixture>, Json(req): Json<Value>) -> Json<Value> {
    if req["method"] == "tx" {
        return Json(json!({"result":{"final_execution_status":"STARTED"}}));
    }
    if req["method"] == "block" {
        return Json(json!({"result":{"header":{"hash":bs58::encode([5u8;32]).into_string()}}}));
    }
    if req["method"] == "broadcast_tx_commit" {
        command(&f, req["params"][0].as_str().unwrap()).await;
        return Json(
            json!({"result":{"status":{"SuccessValue":""},"transaction":{"hash":"broadcast"}}}),
        );
    }
    if req["params"]["request_type"] == "view_access_key" {
        return Json(
            json!({"result":{"nonce":41,"permission":{"FunctionCall":{"receiver_id":"escrow.near","method_names":["command"]}}}}),
        );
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
    let method = params["method_name"].as_str().unwrap();
    let scenario = f.scenario.views.lock().unwrap().clone();
    let view = match method {
        "mt_balance_of" if args["token_id"] == NEAR => scenario["stable"].clone(),
        _ if !scenario[method].is_null() && params["account_id"] != "swap.near" => {
            scenario[method].clone()
        }
        "config" if params["account_id"] == "swap.near" => {
            json!({"version":5,"escrow":"escrow.near"})
        }
        "config" => {
            json!({"version":5,"swap":"swap.near","fee_recipient":"fees.near","execution":"0","fee_bps":300,"fuel":{"minimum":"3000000000000000000000000"}})
        }
        "credited" => {
            assert!(args["id"].as_str().unwrap().starts_with("v5:USDT:"));
            json!(true)
        }
        "fuel_status" => {
            json!({"liquid":"4000000000000000000000000","fuel":{"retry_after":0,"policy":{"minimum":"3000000000000000000000000"}}})
        }
        "liquid" => json!("4000000000000000000000000"),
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
                json!({"terms":terms,"route":{"account":"b".repeat(64),"input":body["vault_budget"]},"refund":refund,"phase":phase,"fill_deadline":9999999999u64,"ever_reference":row.get::<_,Option<String>>(2)})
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
        "5151000"
    );
    assert!(mirror["attempt"]["instructions"]["temp_wallet_id"].is_null());
    assert_eq!(mirror["terms"]["vault_contract"], "escrow.near");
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
        json!({"fixture_phase":"Pricing","fixture_tamper":false}),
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
    assert_eq!(matched["fee_policy"]["route_cost_units"], "1000");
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

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn resting_near_buyer_prepays_a_later_solana_seller() {
    let (mut service, task, owner, taker) = p2p_fixture().await;
    enable(&mut service);
    enable_solana(&mut service).await;
    let mut bid = funding_request(true, None);
    bid.offer.stablecoin_network = "near".into();
    bid.offer.stablecoin_asset_id = Some(NEAR.into());
    bid.offer.usdt_address = "buyer.near".into();
    let order = service.fund_offer(&taker, "resting", bid).await.unwrap();
    assert_eq!(order["terms"]["fee_policy"]["route_cost_units"], "25000");
    let id = deposit(&service, &order).await;
    let mut ask = funding_request(false, None);
    ask.offer.stablecoin_network = "solana".into();
    ask.offer.stablecoin_asset_id = Some(SOL.into());
    ask.offer.usdt_address = bs58::encode([4; 32]).into_string();
    let sale = service.fund_offer(&owner, "later", ask).await.unwrap();
    deposit(&service, &sale).await;
    let db = service.pool.get().await.unwrap();
    let body: Value = db
        .query_one(
            "SELECT body FROM otc_p2p_trades WHERE mirror_offer_id=$1",
            &[&id],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(body["vault_terms"]["network"], "near");
    assert_eq!(body["vault_terms"]["mirror"]["network"], "solana");
    assert_eq!(
        body["vault_terms"]["mirror"]["payee"],
        sale["terms"]["usdt_address"]
    );
    drop(db);
    super::cleanup(service, task).await;
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn short_qr_stablecoin_is_refunded_by_1click_without_publishing() {
    let (mut service, task, _, _) = p2p_fixture().await;
    enable(&mut service);
    let mut request = super::qr_request(true);
    request.offer.usdt_address = format!("0x{}", "7".repeat(40));
    let order = service
        .fund_offer("guest:buyer", "partial", request)
        .await
        .unwrap();
    let (_, id, _) = super::deposit_proof(&order);
    let db = service.pool.get().await.unwrap();
    for (progress, state) in [
        ("INCOMPLETE_DEPOSIT", "confirming"),
        ("REFUNDED", "refunded"),
    ] {
        db.execute(
            "UPDATE otc_offer_funding SET route=route||$1::jsonb",
            &[&json!({"fixture_status":progress})],
        )
        .await
        .unwrap();
        service.p2p_tick().await.unwrap();
        let view = crate::otc::repo::funding::view(&db, "guest:buyer", id)
            .await
            .unwrap();
        assert_eq!(view["state"], state);
        assert!(view["trade_id"].is_null());
    }
    drop(db);
    super::cleanup(service, task).await;
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn connected_near_payment_recovers_a_missing_wallet_reply() {
    let (mut service, task, _, taker) = p2p_fixture().await;
    enable(&mut service);
    let mut bid = funding_request(true, None);
    bid.offer.stablecoin_network = "near".into();
    bid.offer.stablecoin_asset_id = Some(NEAR.into());
    bid.offer.usdt_address = "buyer.near".into();
    let order = service.fund_offer(&taker, "closed-tab", bid).await.unwrap();
    let (attempt, _, _) = super::deposit_proof(&order);
    service.p2p_tick().await.unwrap();
    let db = service.pool.get().await.unwrap();
    let row = db
        .query_one(
            "SELECT reference,reference_discovered,state FROM otc_p2p_attempts WHERE id=$1",
            &[&attempt],
        )
        .await
        .unwrap();
    assert_eq!(
        row.get::<_, Option<String>>(0),
        Some(bs58::encode([7u8; 32]).into_string())
    );
    assert!(row.get::<_, bool>(1));
    // A provider hash still needs an independent, final NEAR receipt.
    assert_ne!(row.get::<_, String>(2), "verified");
    drop(db);
    super::cleanup(service, task).await;
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn only_earned_fees_trigger_a_refill_and_unpaid_instructions_are_free() {
    let scenario = Scenario::default();
    let (mut service, task, owner, taker) = super::fixture_with_vault(scenario.clone()).await;
    enable(&mut service);
    let policy = json!({"minimum":"3000000000000000000000000","target":"4000000000000000000000000","max_price":"3000000"});
    let mut state = json!({"config":{"version":5,"swap":"swap.near","fee_recipient":"fees.near","execution":"0","fee_bps":125,"fuel":policy},
        "fuel_status":{"liquid":"2000000000000000000000000","fuel":{"retry_after":0,"policy":policy,"usdt":"0","usdc":"0"}}});
    let apply = |state: &Value| *scenario.views.lock().unwrap() = state.clone();
    let commands = || scenario.commands.lock().unwrap().clone();
    apply(&state);
    service
        .fund_offer(&owner, "ask", funding_request(false, None))
        .await
        .unwrap();
    let mut request = funding_request(true, None);
    request.offer.usdt_amount = "5".into();
    let order = service.fund_offer(&taker, "bid", request).await.unwrap();
    assert_eq!(order["terms"]["fee_policy"]["fee_units"], "62500");
    assert_eq!(order["terms"]["fee_policy"]["rate"], "0.0125");
    service.vault_tick().await.unwrap();
    assert!(commands().is_empty());

    state["fuel_status"]["liquid"] = json!("1000000000000000000000000");
    state["fuel_status"]["fuel"]["usdt"] = json!("300000");
    apply(&state);
    assert!(service
        .fund_offer(&taker, "emergency", funding_request(true, None))
        .await
        .is_err());
    service.vault_tick().await.unwrap();
    assert_eq!(commands().len(), 1);
    assert_eq!(commands()[0]["op"], "refuel");
    assert_eq!(commands()[0]["payee"], "escrow.near");
    assert_eq!(commands()[0]["quote"]["fields"]["amountIn"], "249000");

    let route = "b".repeat(64);
    state["fuel_status"]["fuel"]["job"] = json!({"step":"Awaiting","symbol":"USDT","route":{"account":route,"input":"249000"},"amount":"100000000000000000000000"});
    state["stable"] = json!("0");
    state["mt_balance_of"] = json!("0");
    apply(&state);
    service.vault_tick().await.unwrap();
    assert_eq!(commands().len(), 1);
    state["mt_balance_of"] = json!("100000000000000000000000");
    apply(&state);
    service.vault_tick().await.unwrap();
    assert_eq!(commands()[1], json!({"op":"fuel_step","id":route}));
    let refunded = "a".repeat(64);
    state["fuel_status"]["fuel"]["job"]["route"]["account"] = json!(refunded);
    state["mt_balance_of"] = json!("0");
    state["stable"] = json!("249000");
    apply(&state);
    service.vault_tick().await.unwrap();
    assert_eq!(commands()[2], json!({"op":"recover_fuel","id":refunded}));
    super::cleanup(service, task).await;
}
