//! Exercise the isolated observer through mock RPCs, including the actual
//! serialized NEAR transaction. No database or funded accounts are needed.
use super::*;
use axum::routing::get;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};

const ASSET: &str = "nep141:usdt.tether-token.near";

#[derive(Default)]
struct Fixture {
    sent: AtomicU64,
    ever_time: AtomicU64,
    delivered: AtomicBool,
}

async fn rpc(State(state): State<Arc<Fixture>>, Json(req): Json<Value>) -> Json<Value> {
    let sent = state.sent.load(SeqCst);
    let params = &req["params"];
    let result = match req["method"].as_str().unwrap() {
        "query" if params["request_type"] == "view_access_key" => json!({"nonce":sent}),
        "query" => {
            assert_eq!(params["account_id"], "vault.near");
            assert_eq!(params["method_name"], "order");
            let args: Value = serde_json::from_slice(
                &STANDARD
                    .decode(params["args_base64"].as_str().unwrap())
                    .unwrap(),
            )
            .unwrap();
            let order = match args["id"].as_str().unwrap() {
                "bid" => {
                    json!({"mirror":"ask","phase":(["Matched","Sent","Settled"][sent as usize]),
                    "matched_at":200,"withdrawal":"route.near","terms":{"buy":true,"asset":ASSET,
                    "payee":"buyer","net":"5000000","budget":"5000000","ever":"1000000000"}})
                }
                "ask" => json!({"mirror":"bid","terms":{"payee":"seller.near","asset":ASSET}}),
                _ => unreachable!(),
            };
            json!({"result":serde_json::to_vec(&order).unwrap()})
        }
        "block" => json!({"header":{"hash":bs58::encode([1;32]).into_string()}}),
        "send_tx" => {
            assert_eq!(params["wait_until"], "FINAL");
            let bytes = STANDARD
                .decode(params["signed_tx_base64"].as_str().unwrap())
                .unwrap();
            // NEAR's V0 wire format starts directly with the signer ID,
            // without the enum discriminant expected by derived deserializers.
            let (body, signature): (TransactionV0, near_api_types::Signature) =
                borsh::from_slice(&bytes).unwrap();
            let tx = Transaction::V0(body);
            assert!(signature.verify(tx.get_hash(), tx.public_key()));
            assert_eq!(tx.signer_id().as_str(), "observer.near");
            assert_eq!(tx.receiver_id().as_str(), "vault.near");
            assert_eq!(tx.nonce(), sent + 1);
            let [Action::FunctionCall(call)] = tx.actions() else {
                panic!("expected one function call")
            };
            assert_eq!(call.deposit.as_yoctonear(), 0);
            let args: Value = serde_json::from_slice(&call.args).unwrap();
            match sent {
                0 => {
                    assert_eq!(call.method_name, "dispatch");
                    assert_eq!(
                        args,
                        json!({"id":"bid","receiver":"route.near","refund":false})
                    );
                }
                1 => {
                    assert!(state.delivered.load(SeqCst));
                    assert_eq!(call.method_name, "delivered");
                    assert_eq!(args, json!({"id":"bid"}));
                }
                _ => panic!("duplicate payout"),
            }
            state.sent.fetch_add(1, SeqCst);
            json!({"final_execution_status":"FINAL","status":{"SuccessValue":""}})
        }
        _ => unreachable!(),
    };
    Json(json!({"result":result}))
}

async fn ever(State(state): State<Arc<Fixture>>, Json(req): Json<Value>) -> Json<Value> {
    let tx = match req["variables"]["id"].as_str().unwrap() {
        "payout" => json!({"now":state.ever_time.load(SeqCst),"status":3,"aborted":false,
            "compute":{"success":true},"action":{"success":true},"out_messages":[
            {"src":"ask","dst":"buyer","bounced":false,"id":"payment","value":"1000000000"}]}),
        "payment" => json!({"status":3,"account_addr":"buyer","balance_delta":"999999000"}),
        _ => unreachable!(),
    };
    Json(json!({"data":{"transactions":[tx]}}))
}

async fn quote(Json(req): Json<Value>) -> Json<Value> {
    assert_eq!(req["recipient"], "seller.near");
    assert_eq!(req["amount"], "5000000");
    assert_eq!(req["refundTo"], "vault.near");
    assert_eq!(req["depositType"], "INTENTS");
    assert_eq!(req["recipientType"], "DESTINATION_CHAIN");
    Json(
        json!({"quoteRequest":req,"quote":{"depositAddress":"route.near",
        "amountIn":"5000000","minAmountOut":"5000000"}}),
    )
}

async fn status(State(state): State<Arc<Fixture>>) -> Json<Value> {
    Json(
        json!({"status":if state.delivered.load(SeqCst) {"SUCCESS"} else {"PROCESSING"},
        "quoteResponse":{"quote":{"depositAddress":"route.near"},"quoteRequest":{
        "originAsset":ASSET,"destinationAsset":ASSET,"depositType":"INTENTS",
        "recipientType":"DESTINATION_CHAIN","recipient":"seller.near"}},
        "swapDetails":{"amountIn":"5000000","amountOut":"5000000"}}),
    )
}

#[tokio::test]
async fn sign_only_after_a_fresh_ever_receipt_and_charge_only_after_delivery() {
    let state = Arc::new(Fixture::default());
    let routes = Router::new()
        .route("/rpc/a", post(rpc))
        .route("/rpc/b", post(rpc))
        .route("/ever/a", post(ever))
        .route("/ever/b", post(ever))
        .route("/v0/quote", post(quote))
        .route("/v0/status", get(status))
        .with_state(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move { axum::serve(listener, routes).await.unwrap() });
    let mut service = crate::otc::tests::rpc_test_service()
        .with_near_intents(crate::route_engine::NearIntentsProvider::new(&base, None).unwrap());
    let endpoints = |path: &str| vec![format!("{base}/{path}/a"), format!("{base}/{path}/b")];
    Arc::make_mut(&mut service.cfg).everscale_graphql = endpoints("ever");
    let key = ed25519_dalek::SigningKey::from_bytes(&[7; 32]).to_keypair_bytes();
    let sponsor = Sponsor {
        service,
        account: "observer.near".parse().unwrap(),
        key: format!("ed25519:{}", bs58::encode(key).into_string())
            .parse()
            .unwrap(),
        vault: "vault.near".parse().unwrap(),
        endpoints: endpoints("rpc"),
        fee: "fees.near".into(),
        jwt: None,
        nonce: tokio::sync::Mutex::new(()),
    };
    let advance = || sponsor.settle("bid", Some("payout"), false);
    state.ever_time.store(199, SeqCst);
    assert!(
        matches!(advance().await, Err(Error::Invalid(reason)) if reason == "EVER payout not final")
    );
    assert_eq!(state.sent.load(SeqCst), 0);
    state.ever_time.store(201, SeqCst);
    advance().await.unwrap();
    assert!(matches!(advance().await, Err(Error::RouteUnavailable)));
    assert_eq!(state.sent.load(SeqCst), 1);
    state.delivered.store(true, SeqCst);
    advance().await.unwrap();
    advance().await.unwrap();
    assert_eq!(state.sent.load(SeqCst), 2);
    task.abort();
    let _ = task.await;
}
