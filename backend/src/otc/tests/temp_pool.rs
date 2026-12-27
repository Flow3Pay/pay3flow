//! Real worker, key material and PostgreSQL. Only the chain readers are local fixtures.
use super::{cleanup, p2p_fixture, qr_observers::readers};
use crate::otc::{
    chain::ton::canonical_address,
    repo::temp_wallets as wallets,
    temp_wallet::{ton, Chain},
    Error,
};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use base64::Engine;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn pool_fills_gradually_and_concurrent_orders_skip_locked_addresses() {
    let (mut service, task, _, _) = p2p_fixture().await;
    Arc::make_mut(&mut service.cfg).temp_wallets = true;
    let mut db = service.pool.get().await.unwrap();
    let ready =
        "SELECT count(*) FROM otc_temp_wallets WHERE pool_state='ready' AND chain='ethereum'";
    for n in 1..=11i64 {
        service.temp_pool_tick().await.unwrap();
        assert_eq!(
            db.query_one(ready, &[]).await.unwrap().get::<_, i64>(0),
            n.min(10)
        );
    }
    let mut second = service.pool.get().await.unwrap();
    let tx = db.transaction().await.unwrap();
    let other = second.transaction().await.unwrap();
    let (first, _) = service
        .reserve_input(&tx, "usd", Chain::Ethereum, "USDT")
        .await
        .unwrap();
    let (next, _) = service
        .reserve_input(&other, "usd", Chain::Ethereum, "USDT")
        .await
        .unwrap();
    assert_ne!(first, next);
    other.rollback().await.unwrap();
    for _ in 0..4 {
        service
            .reserve_input(&tx, "usd", Chain::Ethereum, "USDT")
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    assert_eq!(db.query_one(ready, &[]).await.unwrap().get::<_, i64>(0), 5);
    for _ in 0..5 {
        service.temp_pool_tick().await.unwrap();
    }
    assert_eq!(db.query_one(ready, &[]).await.unwrap().get::<_, i64>(0), 10);
    assert_eq!(
        db.query_one(
            "SELECT count(*) FROM otc_temp_wallets WHERE pool_signed IS NOT NULL",
            &[]
        )
        .await
        .unwrap()
        .get::<_, i64>(0),
        0
    );
    drop((db, second));
    cleanup(service, task).await;
}

#[derive(Default)]
struct Ton {
    treasury: String,
    wallet: String,
    reference: String,
    balance: u64,
    active: bool,
    sent: Vec<Vec<u8>>,
}
type Ledger = Arc<Mutex<Ton>>;

async fn receipt(
    State(ledger): State<Ledger>,
    Path((_, hash)): Path<(String, String)>,
) -> Result<Json<Value>, StatusCode> {
    let ledger = ledger.lock().unwrap();
    let (from, to) = if ledger.active {
        (&ledger.wallet, &ledger.treasury)
    } else {
        (&ledger.treasury, &ledger.wallet)
    };
    let internal = "a".repeat(64);
    if hash == ledger.reference {
        Ok(Json(
            json!({"account":from,"utime":1,"success":true,"aborted":false,
            "in_msg":{"hash":hash},"out_msgs":[{"destination":to,"hash":internal}]}),
        ))
    } else if hash == internal {
        Ok(Json(
            json!({"account":to,"utime":1,"in_msg":{"hash":hash,"bounce":false,"bounced":false},
            "credit_phase":{"credit":if ledger.active {500_000_000} else {1_050_000_000}}}),
        ))
    } else {
        Err(StatusCode::NOT_FOUND)
    }
}

fn native_boc(boc: &[u8], amount: u64, recipient: &str, deploy: bool) {
    use tonlib_core::{
        message::{CommonMsgInfo, TonMessage, TransferMessage},
        tlb_types::{block::message::Message, tlb::TLB},
    };
    let msg = Message::from_boc(boc).unwrap();
    assert_eq!(msg.init.is_some(), deploy);
    let transfer = TransferMessage::parse(msg.body.value.reference(0).unwrap()).unwrap();
    let CommonMsgInfo::InternalMessage(info) = transfer.common_msg_info else {
        panic!("expected internal transfer")
    };
    assert!(!info.bounce);
    assert_eq!(info.value.to_string(), amount.to_string());
    assert_eq!(
        canonical_address(&info.dest.to_string()),
        canonical_address(recipient)
    );
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn ton_deploys_before_accepting_usdt_and_can_sign_a_cancelled_order_refund() {
    let (mut service, task, _, _) = p2p_fixture().await;
    let ledger = Ledger::default();
    let master = format!("0:{}", "b".repeat(64));
    let jetton = json!({"balances":[{"jetton":{"address":master},"wallet_address":{"address":format!("0:{}","c".repeat(64))},"balance":"1000000"}]});
    let app=Router::new()
        .route("/:reader/v2/accounts/:owner",get(|State(l):State<Ledger>,Path((_,owner)):Path<(String,String)>|async move{
            let l=l.lock().unwrap();
            Json(json!({"balance":if owner==l.treasury {5_000_000_000} else {l.balance}}))
        }))
        .route("/:reader/v2/blockchain/accounts/:owner/methods/seqno",get(|State(l):State<Ledger>,Path((_,owner)):Path<(String,String)>|async move{
            let l=l.lock().unwrap();
            Json(json!({"success":true,"decoded":{"seqno":if owner==l.treasury {10} else {u32::from(l.active)}}}))
        }))
        .route("/:reader/v2/blockchain/accounts/:owner/transactions",get(||async{Json(json!({"transactions":[]}))}))
        .route("/:reader/v2/blockchain/messages/:hash/transaction",get(receipt))
        .route("/:reader/v2/accounts/:owner/jettons",get(move||async move{Json(jetton)}))
        .route("/:reader/v2/blockchain/message",post(|State(l):State<Ledger>,Json(body):Json<Value>|async move{
            let boc=base64::engine::general_purpose::STANDARD.decode(body["boc"].as_str().unwrap()).unwrap();
            l.lock().unwrap().sent.push(boc);
            StatusCode::OK
        })).with_state(ledger.clone());
    let (endpoints, rpc) = readers(app).await;
    let cfg = Arc::make_mut(&mut service.cfg);
    cfg.temp_wallets = true;
    cfg.ethereum_rpc.clear();
    cfg.p2p_chain_rpcs.insert("ton".into(), endpoints.into());
    service.bootstrap_treasuries().await;
    let mut db = service.pool.get().await.unwrap();
    let treasury = wallets::treasury(&db, "ton")
        .await
        .unwrap()
        .unwrap()
        .address;
    ledger.lock().unwrap().treasury = treasury.clone();
    let query="SELECT address,pool_state,pool_reference,pool_signed,pool_error FROM otc_temp_wallets WHERE role='usd' ORDER BY created_at LIMIT 1";
    service.temp_pool_tick().await.unwrap();
    let row = db.query_one(query, &[]).await.unwrap();
    assert_eq!(
        row.get::<_, String>(1),
        "funding",
        "{:?}",
        row.get::<_, Option<String>>(4)
    );
    let address = row.get::<_, String>(0);
    let funding = row.get::<_, Vec<u8>>(3);
    native_boc(&funding, 1_050_000_000, &address, false);
    // An unindexed transaction must replay the original signature.
    service.temp_pool_tick().await.unwrap();
    {
        let mut l = ledger.lock().unwrap();
        assert_eq!(l.sent, vec![funding.clone(), funding]);
        l.reference = row.get(2);
        l.wallet = address.clone();
        l.balance = 1_050_000_000;
    }
    service.temp_pool_tick().await.unwrap();
    service.temp_pool_tick().await.unwrap();
    let row = db.query_one(query, &[]).await.unwrap();
    assert_eq!(
        row.get::<_, String>(1),
        "deploying",
        "{:?}",
        row.get::<_, Option<String>>(4)
    );
    let deploy = row.get::<_, Vec<u8>>(3);
    native_boc(&deploy, 500_000_000, &treasury, true);
    assert_eq!(ton::message_validity(&deploy).unwrap().1, 0);
    assert!(matches!(
        service.reserve_input(&db, "usd", Chain::Ton, &master).await,
        Err(Error::Conflict(_))
    ));
    {
        let mut l = ledger.lock().unwrap();
        l.reference = row.get(2);
        l.balance = 540_000_000;
        l.active = true;
    }
    service.temp_pool_tick().await.unwrap();
    let row = db.query_one(query, &[]).await.unwrap();
    assert_eq!(
        row.get::<_, String>(1),
        "ready",
        "{:?}",
        row.get::<_, Option<String>>(4)
    );
    let tx = db.transaction().await.unwrap();
    let (id, wallet) = service
        .reserve_input(&tx, "usd", Chain::Ton, &master)
        .await
        .unwrap();
    assert_eq!(wallet["address"], address);
    let trade = Uuid::new_v4();
    let payer = format!("0:{}", "d".repeat(64));
    let body = json!({"temp_wallet":{"token":master},"offer_refund":"usd","usdt_payer":payer,"fee_policy":{"gross_units":"1000000"}});
    tx.execute("INSERT INTO otc_public_offers(id,actor,seller_ever,body,idempotency_key,state) VALUES($1,'buyer','ever',$2,'bid','cancelled')",&[&trade,&body]).await.unwrap();
    tx.execute("INSERT INTO otc_p2p_trades(id,offer_id,owner_actor,taker_actor,body,state,idempotency_key,pay_by) VALUES($1,$1,'buyer','buyer',$2,'cancelled','cancel',now())",&[&trade,&body]).await.unwrap();
    wallets::attach_pool_slot(&tx, &id, &trade, "usd")
        .await
        .unwrap();
    wallets::insert_settlement(&tx, &trade, &id).await.unwrap();
    tx.commit().await.unwrap();
    service.temp_settlement_tick().await.unwrap();
    let refund=db.query_one("SELECT state,payout_signed_transaction,last_error FROM otc_temp_settlements WHERE trade_id=$1",&[&trade]).await.unwrap();
    assert_eq!(
        refund.get::<_, String>(0),
        "refund_submitted",
        "{:?}",
        refund.get::<_, Option<String>>(2)
    );
    let refund = refund.get::<_, Vec<u8>>(1);
    assert_eq!(ton::message_validity(&refund).unwrap().1, 1);
    let (recipient, units) = ton::jetton_transfer(&refund).unwrap();
    assert_eq!(
        canonical_address(&recipient).as_deref(),
        Some(payer.as_str())
    );
    assert_eq!(units, "1000000");
    assert!(ledger.lock().unwrap().sent.contains(&refund));
    assert!(wallets::gas_funding_state(&db, &trade, "usd")
        .await
        .unwrap()
        .is_none());
    drop(db);
    rpc.abort();
    cleanup(service, task).await;
}
