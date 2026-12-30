//! Local JSON-RPC and HTTP fixtures for deposits without connected wallets.
use super::{cleanup, deposit_proof, p2p_fixture, qr_request, rpc_test_service};
use crate::otc::{funding::FundingAddress, model::Leg, repo::funding};
use axum::{extract::Path, routing::post, Json, Router};
use chrono::Utc;
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicU8, Ordering},
    Arc,
};

async fn readers(app: Router) -> ([String; 2], tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    ([format!("{base}/a"), format!("{base}/b")], task)
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn qr_ethereum_worker_checks_the_refund_payer_and_waits_for_the_destination() {
    let (mut service, task, _, _) = p2p_fixture().await;
    super::vault::enable(&mut service);
    let session = service.guest_session().await.unwrap();
    let actor = session["actor"].as_str().unwrap();
    let mut bid = qr_request(true);
    assert!(service
        .fund_offer(actor, "missing-sender", qr_request(true))
        .await
        .is_err());
    bid.offer.usdt_address = format!("0x{}", "7".repeat(40));
    let order = service.fund_offer(actor, "bid", bid).await.unwrap();
    let (_, id, _) = deposit_proof(&order);
    let instructions = &order["attempt"]["instructions"];
    assert_eq!(
        instructions["leg"]["sender"],
        format!("0x{}", "7".repeat(40))
    );
    let payer = format!("0x{}", "7".repeat(40));
    let hash = format!("0x{}", "9".repeat(64));
    let to = instructions["leg"]["recipient"].as_str().unwrap();
    let topic =
        |address: &str| format!("0x{:0>64}", address.trim_start_matches("0x").to_lowercase());
    let amt = instructions["leg"]["transfer_amount"]
        .as_str()
        .unwrap()
        .parse::<u128>()
        .unwrap();
    let transfer = json!({
        "transactionHash":hash,"logIndex":"0x0","address":instructions["call"]["to"],
        "data":format!("0x{amt:064x}"),
        "topics":["0xddf252ad1be2c89b69c2b068fc378daa952ba7f163c4a11628f55a4df523b3ef",topic(&payer),topic(to)]
    });
    let payment = json!({"hash":hash,"from":payer,"to":instructions["call"]["to"],
        "input":instructions["call"]["data"],"nonce":"0x8"});
    let now = Utc::now().timestamp();
    let app = Router::new().route(
        "/:reader",
        post(move |Json(body): Json<Value>| {
            let result = match body["method"].as_str().unwrap() {
                "eth_getLogs" => {
                    assert_eq!(
                        body["params"][0]["topics"],
                        json!([
                            transfer["topics"][0],
                            transfer["topics"][1],
                            transfer["topics"][2]
                        ])
                    );
                    json!([transfer])
                }
                "eth_getTransactionByHash" => payment.clone(),
                "eth_chainId" => json!("0x1"),
                "eth_getTransactionReceipt" => json!({
                    "transactionHash":payment["hash"],"blockNumber":"0x4","blockHash":"block",
                    "status":"0x1","logs":[transfer]
                }),
                "eth_getBlockByNumber" => json!({"number":"0x4","hash":"block","timestamp":now}),
                _ => unreachable!(),
            };
            async move { Json(json!({"result":result})) }
        }),
    );
    let (endpoints, rpc) = readers(app).await;
    Arc::make_mut(&mut service.cfg).ethereum_rpc = endpoints.to_vec();
    let db = service.pool.get().await.unwrap();
    service.p2p_tick().await.unwrap();
    let seen = funding::view(&db, actor, id).await.unwrap();
    assert_eq!(seen["attempt"]["reference"], hash);
    assert_eq!(seen["state"], "confirming");
    assert_eq!(seen["terms"]["usdt_address"], payer);
    assert!(service
        .public_offers(None)
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .is_empty());
    let ever = format!("0:{}", "8".repeat(64));
    service
        .funding_address(
            actor,
            id,
            FundingAddress {
                signature: Some(super::qr_signature(&seen, &ever)),
                network: "everscale".into(),
                address: ever.clone(),
            },
        )
        .await
        .unwrap();
    service.p2p_tick().await.unwrap();
    let published = funding::view(&db, actor, id).await.unwrap();
    assert_eq!(published["state"], "open");
    let book = service.public_offers(None).await.unwrap();
    assert_eq!(book[0]["seller_ever"], ever);
    assert_eq!(book[0]["terms"]["usdt_address"], payer);
    assert_eq!(
        db.query(
            "SELECT * FROM otc_wallet_aml WHERE address IN ($1,$2)",
            &[&ever, &payer]
        )
        .await
        .unwrap()
        .len(),
        2
    );
    rpc.abort();
    drop(db);
    cleanup(service, task).await;
}

#[tokio::test]
async fn qr_solana_finds_the_payer_and_verifies_the_transfer_on_both_readers() {
    use spl_associated_token_account_interface::address::get_associated_token_address;
    let service = rpc_test_service();
    let mut leg = Leg {
        chain: "solana".into(),
        amount: "1000000".into(),
        transfer_amount: "1000000".into(),
        sender: "".into(),
        recipient: bs58::encode([4; 32]).into_string(),
    };
    let payer = bs58::encode([6; 32]).into_string();
    let mint = "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v";
    let ata = get_associated_token_address(&leg.recipient.parse().unwrap(), &mint.parse().unwrap())
        .to_string();
    let signature = bs58::encode([7; 64]).into_string();
    let sig = signature.clone();
    let transfer = json!({
        "program":"spl-token",
        "parsed":{"type":"transferChecked","info":{
            "authority":payer,"destination":ata,"mint":mint,"tokenAmount":{"amount":"1000000"}
        }}
    });
    let tx = json!({
        "slot":42, "blockTime":1_700_000_005,
        "meta":{"err":null,"postTokenBalances":[{"accountIndex":1,"mint":mint,"owner":leg.recipient}]},
        "transaction":{"signatures":[sig],"message":{"accountKeys":[payer,ata],"instructions":[transfer]}}
    });
    let chain_state = Arc::new(AtomicU8::new(0));
    let reader_state = chain_state.clone();
    let app = Router::new().route(
        "/:reader",
        post(move |Path(reader): Path<String>, Json(req): Json<Value>| {
            let state = reader_state.load(Ordering::Relaxed);
            let result = match req["method"].as_str().unwrap() {
                "getSignaturesForAddress" => {
                    assert_eq!(req["params"][0], ata);
                    assert_eq!(req["params"][1]["commitment"], "confirmed");
                    json!([{"signature":sig,"blockTime":1_700_000_005}])
                }
                "getTransaction" if state < 2 && req["params"][1]["commitment"] == "finalized" => {
                    Value::Null
                }
                "getTransaction" if state == 1 && reader == "b" => Value::Null,
                "getTransaction" => tx.clone(),
                "getSlot" => json!(43),
                _ => unreachable!(),
            };
            async move { Json(json!({"result":result})) }
        }),
    );
    let (endpoints, rpc) = readers(app).await;
    let instructions =
        json!({"qr_deposit":true,"call":{"mint":mint},"prepared_at":"2023-11-14T22:13:20Z"});
    let (reference, sender) = service
        .locate_solana(&leg, &instructions, &endpoints)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(sender, payer);
    assert_eq!(reference, signature);
    leg.sender = sender;
    let pending = service
        .solana_evidence(&reference, &leg, mint, &endpoints)
        .await
        .unwrap()
        .unwrap();
    assert!(pending.successful && !pending.finalized);
    chain_state.store(1, Ordering::Relaxed);
    assert!(service
        .solana_evidence(&reference, &leg, mint, &endpoints)
        .await
        .is_err());
    chain_state.store(2, Ordering::Relaxed);
    let evidence = service
        .solana_evidence(&reference, &leg, mint, &endpoints)
        .await
        .unwrap()
        .unwrap();
    assert!(evidence.finalized && evidence.successful && evidence.canonical);
    assert_eq!(evidence.leg.sender, payer);
    rpc.abort();
}

#[tokio::test]
async fn qr_ton_resolves_the_sender_transaction_hash_on_both_readers() {
    use axum::{
        extract::{Path, Query},
        routing::get,
    };
    use base64::Engine;
    use std::collections::HashMap;

    let owner = format!("0:{}", "b".repeat(64));
    let hash = "ab".repeat(32);
    let timestamp = Utc::now().timestamp() - 301;
    let tx = json!({
        "hash":hash, "account":{"address":owner}, "utime":timestamp, "success":true,
        "in_msg":{"hash":"cd".repeat(32),"msg_type":"ext_in_msg"}, "out_msgs":[{}]
    });
    let indexed = json!({
        "hash":base64::engine::general_purpose::STANDARD.encode([0xab;32]),
        "account":owner, "now":timestamp, "description":{"aborted":false},
        "in_msg":{"hash":"cd".repeat(32)}, "out_msgs":[{}]
    });
    let empty = || async { Json(json!({"transactions":[]})) };
    let app = Router::new()
        .route(
            "/v2/blockchain/transactions/:hash",
            get(move |Path(id): Path<String>| {
                let tx = tx.clone();
                async move {
                    assert_eq!(id.len(), 64);
                    Json(tx)
                }
            }),
        )
        .route(
            "/toncenter/api/v3/transactions",
            get(move |Query(query): Query<HashMap<String, String>>| {
                let tx = indexed.clone();
                async move {
                    let rows = if query.contains_key("hash") {
                        vec![tx]
                    } else {
                        vec![]
                    };
                    Json(json!({"transactions":rows}))
                }
            }),
        )
        .route("/v2/blockchain/accounts/:owner/transactions", get(empty))
        .route("/toncenter/api/v3/transactionsByMessage", get(empty));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let endpoints = [base.clone(), format!("{base}/toncenter")];
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let service = rpc_test_service();
    for (reference, account, expected) in [
        ("ff".repeat(32), owner.clone(), None),
        (hash.clone(), format!("0:{}", "e".repeat(64)), None),
        (hash, owner, Some(true)),
    ] {
        assert_eq!(
            service
                .ton_message_confirmed(&endpoints, &reference, &account, None, None)
                .await
                .unwrap(),
            expected
        );
    }
    task.abort();
}
