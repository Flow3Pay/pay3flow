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

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn token_specific_fees_cannot_block_another_mint_or_output_wallet() {
    use crate::otc::repo::temp_pool::next_chain;
    let (service, task, _, _) = p2p_fixture().await;
    let db = service.pool.get().await.unwrap();
    let networks = ["solana".to_owned()];
    db.batch_execute(
        "INSERT INTO otc_temp_wallets(id,role,chain,address,derivation_index,salt,key_ciphertext,pool_state,pool_token)
         SELECT gen_random_uuid(),'usd','solana',n::text,0,repeat('s',16)::bytea,repeat('c',16)::bytea,'leased','USDT'
         FROM generate_series(1,15) n",
    )
    .await
    .unwrap();
    assert_eq!(next_chain(&db, &networks).await.unwrap(), None);
    db.batch_execute(
        "UPDATE otc_temp_wallets SET pool_state='ready',pool_dust=500000
         WHERE chain='solana' AND pool_state='leased'",
    )
    .await
    .unwrap();
    for (mint, input) in [("USDC", true), ("USDT", false)] {
        assert!(wallets::lock_pool_slot(&db, "solana", mint, input)
            .await
            .unwrap()
            .is_none());
    }
    assert_eq!(
        next_chain(&db, &networks).await.unwrap().as_deref(),
        Some("solana")
    );
    db.batch_execute(
        "INSERT INTO otc_temp_wallets(id,role,chain,address,derivation_index,salt,key_ciphertext,pool_state)
         VALUES(gen_random_uuid(),'usd','solana','fresh',0,repeat('s',16)::bytea,repeat('c',16)::bytea,'ready')",
    )
    .await
    .unwrap();
    assert_eq!(next_chain(&db, &networks).await.unwrap(), None);
    for (mint, input) in [("USDC", true), ("USDT", false)] {
        let slot = wallets::lock_pool_slot(&db, "solana", mint, input)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(slot.address, "fresh");
    }
    drop(db);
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
            Json(json!({"balance":if owner==l.treasury {5_000_000_000} else {l.balance},
                "status":if owner==l.treasury || l.active {"active"} else {"uninit"}}))
        }))
        .route("/:reader/v2/blockchain/accounts/:owner/methods/seqno",get(|State(l):State<Ledger>,Path((_,owner)):Path<(String,String)>|async move{
            let l=l.lock().unwrap();
            if owner!=l.treasury && !l.active {return Err(StatusCode::BAD_REQUEST)}
            Ok(Json(json!({"success":true,"decoded":{"seqno":if owner==l.treasury {10} else {1}}})))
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
    let status = service.temp_custody_readiness().await;
    assert_eq!(status["networks"]["ton"]["ready"], false);
    assert_eq!(status["networks"]["ton"]["ready_wallets"], 0);
    // An unindexed transaction must replay the original signature with backoff.
    service.temp_pool_tick().await.unwrap();
    assert_eq!(ledger.lock().unwrap().sent.len(), 1);
    db.execute("UPDATE otc_temp_wallets SET pool_last_sent_at=now()-interval '31 seconds' WHERE pool_state='funding'",&[]).await.unwrap();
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
    let status = service.temp_custody_readiness().await;
    assert_eq!(status["networks"]["ton"]["ready"], true);
    assert_eq!(status["networks"]["ton"]["ready_wallets"], 1);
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
    let credit = "INSERT INTO otc_p2p_attempts(id,trade_id,kind,payer_actor,chain,instructions,idempotency_key,
        temp_wallet_id,state,evidence) VALUES($1,$2,'payment','buyer','ton','{}',$3,$4,'verified',$5)";
    let proof = json!({"identity":"same-deposit"});
    db.execute(credit, &[&Uuid::new_v4(), &trade, &"first", &id, &proof])
        .await
        .unwrap();
    let duplicate = db
        .execute(credit, &[&Uuid::new_v4(), &trade, &"second", &id, &proof])
        .await
        .unwrap_err();
    assert_eq!(
        duplicate.as_db_error().unwrap().constraint(),
        Some("otc_temp_wallet_receipts")
    );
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

#[derive(Default)]
struct Sol {
    treasury: String,
    funded: bool,
    tokens: u64,
    lagging: bool,
}

async fn sol_rpc(
    State(ledger): State<Arc<Mutex<Sol>>>,
    Path(reader): Path<String>,
    Json(body): Json<Value>,
) -> Json<Value> {
    let l = ledger.lock().unwrap();
    let result = match body["method"].as_str().unwrap() {
        "getMinimumBalanceForRentExemption" => json!(if body["params"][0] == 0 {
            1_000_000
        } else {
            3_000_000
        }),
        "getBalance" => {
            json!({"value":if body["params"][0]==l.treasury {100_000_000} else if l.funded {4_010_000} else {0}})
        }
        "getLatestBlockhash" => {
            json!({"value":{"blockhash":bs58::encode([1;32]).into_string(),"lastValidBlockHeight":100}})
        }
        "getSignatureStatuses" if l.lagging && reader == "b" => json!({"value":[null]}),
        "getSignatureStatuses" => json!({"value":[{"confirmationStatus":"finalized","err":null}]}),
        "getTokenAccountsByOwner" => {
            json!({"value":[{"account":{"data":{"parsed":{"info":{"tokenAmount":{"amount":l.tokens.to_string()}}}}}}]})
        }
        "getAccountInfo" => json!({"value":{"data":["","base64"]}}),
        "getFeeForMessage" => json!({"value":5000}),
        "sendTransaction" => json!("submitted"),
        _ => Value::Null,
    };
    Json(json!({"result":result,"id":1,"jsonrpc":"2.0"}))
}

fn sol_transaction(bytes: &[u8]) -> solana_transaction::Transaction {
    let (raw, expiry) = crate::otc::temp_wallet::solana::stored_transaction(bytes).unwrap();
    assert_eq!(expiry, Some(100));
    let tx: solana_transaction::Transaction = bincode::deserialize(raw).unwrap();
    tx.verify().unwrap();
    tx
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn solana_uses_live_rent_accumulates_fees_and_closes_only_after_sweep() {
    use crate::otc::temp_wallet::solana;
    let (mut service, task, _, _) = p2p_fixture().await;
    let ledger = Arc::new(Mutex::new(Sol::default()));
    let (rpcs, rpc) = readers(
        Router::new()
            .route("/:reader", post(sol_rpc))
            .with_state(ledger.clone()),
    )
    .await;
    let cfg = Arc::make_mut(&mut service.cfg);
    cfg.temp_wallets = true;
    cfg.ethereum_rpc.clear();
    cfg.p2p_chain_rpcs.insert("solana".into(), rpcs.into());
    service.bootstrap_treasuries().await;
    let mut db = service.pool.get().await.unwrap();
    let treasury = wallets::treasury(&db, "solana")
        .await
        .unwrap()
        .unwrap()
        .address;
    ledger.lock().unwrap().treasury = treasury.clone();
    service.temp_pool_tick().await.unwrap();
    let row = db
        .query_one(
            "SELECT id,address,pool_signed FROM otc_temp_wallets WHERE pool_state='funding'",
            &[],
        )
        .await
        .unwrap();
    let wallet: Uuid = row.get(0);
    let address: String = row.get(1);
    let tx = sol_transaction(&row.get::<_, Vec<u8>>(2));
    assert_eq!(
        tx.message.instructions[0].data[4..],
        4_010_000u64.to_le_bytes()
    );
    ledger.lock().unwrap().funded = true;
    ledger.lock().unwrap().lagging = true;
    service.temp_pool_tick().await.unwrap();
    assert_eq!(
        db.query_one(
            "SELECT pool_state FROM otc_temp_wallets WHERE id=$1",
            &[&wallet]
        )
        .await
        .unwrap()
        .get::<_, String>(0),
        "funding"
    );
    ledger.lock().unwrap().lagging = false;
    service.temp_pool_tick().await.unwrap();
    service.temp_pool_tick().await.unwrap();
    let mint = bs58::encode([9; 32]).into_string();
    for accumulated in [500_000, 1_000_000] {
        let tx = db.transaction().await.unwrap();
        if accumulated == 1_000_000 {
            assert!(wallets::lock_pool_slot(&tx, "solana", "another-mint", true)
                .await
                .unwrap()
                .is_none());
            assert!(wallets::lock_pool_slot(&tx, "solana", &mint, false)
                .await
                .unwrap()
                .is_none());
        }
        let (id, _) = service
            .reserve_input(&tx, "usd", Chain::Solana, &mint)
            .await
            .unwrap();
        assert_eq!(wallet, id);
        let trade = Uuid::new_v4();
        let body = json!({"temp_wallet":{"token":mint},"fee_policy":{"gross_units":"15500000","net_units":"15000000"}});
        tx.execute(
            "INSERT INTO otc_public_offers(id,actor,seller_ever,body,idempotency_key,state)
            VALUES($1,'seller','ever',$2,$3,'taken')",
            &[&trade, &body, &trade.to_string()],
        )
        .await
        .unwrap();
        tx.execute("INSERT INTO otc_p2p_trades(id,offer_id,owner_actor,taker_actor,body,state,idempotency_key,pay_by)
            VALUES($1,$1,'seller','buyer',$2,'delivery_pending',$3,now())",&[&trade,&body,&trade.to_string()]).await.unwrap();
        wallets::attach_pool_slot(&tx, &id, &trade, "usd")
            .await
            .unwrap();
        wallets::insert_settlement(&tx, &trade, &wallet)
            .await
            .unwrap();
        wallets::set_state(&tx, &trade, "payout_confirmed", None)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        ledger.lock().unwrap().tokens = accumulated;
        service.temp_settlement_tick().await.unwrap();
        let row=db.query_one("SELECT state,fee_signed_transaction,last_error FROM otc_temp_settlements WHERE trade_id=$1",&[&trade]).await.unwrap();
        if accumulated == 500_000 {
            assert_eq!(
                row.get::<_, String>(0),
                "settled",
                "{:?}",
                row.get::<_, Option<String>>(2)
            );
            // Simulate a detached pre-upgrade wallet. The migration recovers
            // the fee from the ledger, then the worker checks it on-chain.
            db.execute("UPDATE otc_temp_wallets SET pool_state=NULL,pool_dust=0,pool_token=NULL WHERE id=$1",&[&wallet]).await.unwrap();
            db.batch_execute(include_str!("../../../migrations/otc_temp_pool.sql"))
                .await
                .unwrap();
            service.temp_pool_tick().await.unwrap();
            continue;
        }
        assert_eq!(
            row.get::<_, String>(0),
            "fee_submitted",
            "{:?}",
            row.get::<_, Option<String>>(2)
        );
        let key = |s: &str| bs58::decode(s).into_vec().unwrap().try_into().unwrap();
        assert!(solana::matches_spl_transfer(
            &row.get::<_, Vec<u8>>(1),
            &key(&address),
            &key(&treasury),
            &[9; 32],
            1_000_000
        )
        .unwrap());
    }
    ledger.lock().unwrap().tokens = 0;
    service.temp_settlement_tick().await.unwrap();
    let row = db
        .query_one(
            "SELECT status,pool_state,pool_signed,pool_error FROM otc_temp_wallets WHERE id=$1",
            &[&wallet],
        )
        .await
        .unwrap();
    assert_eq!(row.get::<_, String>(0), "recycled");
    assert_eq!(
        row.get::<_, String>(1),
        "returning",
        "{:?}",
        row.get::<_, Option<String>>(3)
    );
    let tx = sol_transaction(&row.get::<_, Vec<u8>>(2));
    assert_eq!(
        tx.message.instructions[0].data[4..],
        4_005_000u64.to_le_bytes()
    );
    assert_eq!(tx.message.instructions[1].data, [9]); // SPL CloseAccount
    service.temp_pool_tick().await.unwrap();
    let closed = db
        .query_one(
            "SELECT status,pool_state FROM otc_temp_wallets WHERE id=$1",
            &[&wallet],
        )
        .await
        .unwrap();
    assert_eq!(closed.get::<_, String>(0), "deleted");
    assert_eq!(closed.get::<_, String>(1), "closed");
    service.temp_pool_tick().await.unwrap();
    let child = db
        .query_one(
            "SELECT address FROM otc_temp_wallets WHERE parent_wallet_id=$1 AND pool_state='ready'",
            &[&wallet],
        )
        .await
        .unwrap();
    assert_ne!(child.get::<_, String>(0), address);
    drop(db);
    rpc.abort();
    cleanup(service, task).await;
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn near_requires_implicit_account_and_full_access_before_reservation() {
    use near_api_types::{
        transaction::{Transaction, TransactionV0},
        Action, Signature,
    };

    // NEAR serializes V0 inline without the enum discriminant.
    fn decode(bytes: &[u8]) -> Transaction {
        let (tx, signature): (TransactionV0, Signature) = borsh::from_slice(bytes).unwrap();
        let tx = Transaction::V0(tx);
        assert!(signature.verify(tx.get_hash(), tx.public_key()));
        tx
    }
    use std::sync::atomic::{AtomicBool, Ordering};
    let (mut service, task, _, _) = p2p_fixture().await;
    let treasury = Arc::new(Mutex::new(String::new()));
    let active = Arc::new(AtomicBool::new(false));
    let funded = Arc::new(AtomicBool::new(false));
    let balance = funded.clone();
    let owner = treasury.clone();
    let access = active.clone();
    let app=Router::new().route("/:reader",post(move |Json(body):Json<Value>| {
        let main=body["params"]["account_id"]==*owner.lock().unwrap();
        let result=match body["method"].as_str().unwrap() {
            "query"=>match body["params"]["request_type"].as_str().unwrap(){
                "view_account"=>json!({"amount":if main {"1000000000000000000000000"} else if balance.load(Ordering::SeqCst) {"18200000000000000000000"} else {"0"}}),
                "view_access_key"=>json!({"nonce":10,"permission":if main || access.load(Ordering::SeqCst) {"FullAccess"} else {"FunctionCall"}}),
                "call_function"=>json!({"result":b"\"0\"".to_vec()}),
                _=>Value::Null,
            },
            "block"=>json!({"header":{"hash":bs58::encode([1;32]).into_string()}}),
            "broadcast_tx_commit"=>json!({"transaction":{"hash":"signed"}}),
            "tx"=>json!({"final_execution_status":"FINAL","status":{"SuccessValue":""}}),
            _=>Value::Null,
        };
        async move { Json(json!({"jsonrpc":"2.0","id":1,"result":result})) }
    }));
    let (rpcs, rpc) = readers(app).await;
    let cfg = Arc::make_mut(&mut service.cfg);
    cfg.temp_wallets = true;
    cfg.ethereum_rpc.clear();
    cfg.p2p_chain_rpcs.insert("near".into(), rpcs.into());
    service.bootstrap_treasuries().await;
    let db = service.pool.get().await.unwrap();
    let main = wallets::treasury(&db, "near")
        .await
        .unwrap()
        .unwrap()
        .address;
    *treasury.lock().unwrap() = main.clone();
    service.temp_pool_tick().await.unwrap();
    let row = db
        .query_one(
            "SELECT id,address,pool_signed FROM otc_temp_wallets WHERE pool_state='funding'",
            &[],
        )
        .await
        .unwrap();
    let id: Uuid = row.get(0);
    let address: String = row.get(1);
    funded.store(true, Ordering::SeqCst);
    let signed = decode(&row.get::<_, Vec<u8>>(2));
    assert_eq!(signed.receiver_id().as_str(), address);
    assert!(
        matches!(signed.actions(),[Action::Transfer(t)] if t.deposit.as_yoctonear()==18_200_000_000_000_000_000_000)
    );
    service.temp_pool_tick().await.unwrap();
    service.temp_pool_tick().await.unwrap();
    assert!(wallets::lock_pool_slot(&db, "near", "usdt.near", true)
        .await
        .unwrap()
        .is_none());
    active.store(true, Ordering::SeqCst);
    service.temp_pool_tick().await.unwrap();
    assert_eq!(
        wallets::lock_pool_slot(&db, "near", "usdt.near", true)
            .await
            .unwrap()
            .unwrap()
            .id,
        id
    );
    db.execute("UPDATE otc_temp_wallets SET pool_state='closing',status='recycled',pool_token='usdt.near' WHERE id=$1",&[&id]).await.unwrap();
    service.temp_pool_tick().await.unwrap();
    let row = db
        .query_one(
            "SELECT pool_signed FROM otc_temp_wallets WHERE pool_state='returning'",
            &[],
        )
        .await
        .unwrap();
    let signed = decode(&row.get::<_, Vec<u8>>(0));
    assert_eq!(signed.receiver_id().as_str(), address);
    assert!(
        matches!(signed.actions(),[Action::DeleteAccount(d)] if d.beneficiary_id.as_str()==main)
    );
    drop(db);
    rpc.abort();
    cleanup(service, task).await;
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn expiry_needs_a_final_poll_and_cannot_reopen_an_inactive_wallet() {
    use crate::otc::repo::{funding, p2p};
    let (mut service, task, _, taker) = p2p_fixture().await;
    let cfg = Arc::make_mut(&mut service.cfg);
    cfg.temp_wallets = true;
    cfg.temp_gas_reserve = "0.000000000000000001".into();
    let db = service.pool.get().await.unwrap();
    for seen in [true, false] {
        let key = seen.to_string();
        let order = service
            .fund_offer(&taker, &key, super::funding_request(true, None))
            .await
            .unwrap();
        let (attempt, id, _) = super::deposit_proof(&order);
        db.execute(
            "UPDATE otc_offer_funding SET expires_at=now()-interval '1 minute' WHERE id=$1",
            &[&id],
        )
        .await
        .unwrap();
        funding::expire(&db).await.unwrap();
        let lease = "SELECT pool_state FROM otc_temp_wallets WHERE funding_id=$1";
        assert_eq!(
            db.query_one(lease, &[&id])
                .await
                .unwrap()
                .get::<_, String>(0),
            "leased"
        );
        db.execute("UPDATE otc_p2p_attempts SET last_checked_at=now(),deposit_seen_at=CASE WHEN $2 THEN now() END WHERE id=$1",&[&attempt,&seen]).await.unwrap();
        funding::expire(&db).await.unwrap();
        assert_eq!(
            db.query_one(lease, &[&id])
                .await
                .unwrap()
                .get::<_, String>(0),
            if seen { "leased" } else { "closing" }
        );
        assert_eq!(
            p2p::submit_attempt(&db, &attempt, "new", None)
                .await
                .unwrap(),
            seen
        );
        if !seen {
            assert!(!p2p::set_attempt_reference(&db, &attempt, "old")
                .await
                .unwrap());
            let replay = service
                .fund_offer(&taker, &key, super::funding_request(true, None))
                .await
                .unwrap();
            assert_eq!(replay["state"], "expired");
            assert_eq!(replay["attempt"]["state"], "failed");
            // The fixture's eth_call returns three unexpected token units.
            // Never withdraw native gas from this address or offer it again.
            db.execute("UPDATE otc_temp_wallets SET updated_at=now()-interval '31 minutes' WHERE funding_id=$1",&[&id]).await.unwrap();
            service.temp_pool_tick().await.unwrap();
            assert_eq!(
                db.query_one(lease, &[&id])
                    .await
                    .unwrap()
                    .get::<_, String>(0),
                "blocked"
            );
        }
    }
    drop(db);
    cleanup(service, task).await;
}

#[tokio::test]
async fn evm_return_keeps_enough_for_the_maximum_gas_fee() {
    use crate::otc::{chain::EvmNet, temp_wallet::WalletMaterial};
    use alloy::{consensus::TxEnvelope, eips::eip2718::Decodable2718, primitives::U256};
    let service = super::rpc_test_service();
    let (endpoints, rpc) = readers(Router::new().route(
        "/:reader",
        post(|Json(body): Json<Value>| async move {
            let result = match body["method"].as_str().unwrap() {
                "eth_chainId" | "eth_maxPriorityFeePerGas" | "eth_getTransactionCount" => {
                    json!("0x1")
                }
                "eth_getBlockByNumber" => json!({"baseFeePerGas":"0x2"}),
                "eth_getBalance" => json!("0xf4240"),
                "eth_estimateGas" => json!("0x5208"),
                _ => unreachable!(),
            };
            Json(json!({"result":result,"id":1,"jsonrpc":"2.0"}))
        }),
    ))
    .await;
    let net = EvmNet {
        chain_id: 1,
        rpcs: endpoints.into(),
        usdt: String::new(),
    };
    let material = WalletMaterial::from_seed(Chain::Ethereum, &[7; 32], 0, false).unwrap();
    let treasury = material.derive_next().unwrap().address().unwrap();
    let raw = service
        .evm_sign_gas_return(&material, &net, &treasury)
        .await
        .unwrap()
        .unwrap();
    let envelope = TxEnvelope::decode_2718(&mut raw.as_slice()).unwrap();
    let tx = envelope.as_eip1559().unwrap().tx();
    assert_eq!(tx.value, U256::from(1_000_000u64 - 21_000 * 5));
    assert_eq!(tx.max_fee_per_gas, 5);
    assert_eq!(
        tx.to.to().unwrap().to_string().to_ascii_lowercase(),
        treasury
    );
    rpc.abort();
}

#[tokio::test]
async fn jetton_balance_cannot_fall_back_to_native_ton() {
    let service = super::rpc_test_service();
    let master = format!("0:{}", "a".repeat(64));
    let response =
        json!({"balances":[{"jetton":{"address":master},"wallet_address":{"address":"wallet"}}]});
    let (endpoints, rpc) = readers(
        Router::new()
            .route(
                "/:reader/v2/accounts/:owner/jettons",
                get(move || async move { Json(response) }),
            )
            .route(
                "/:reader/v2/accounts/:owner",
                get(|| async { Json(json!({"balance":"1234567"})) }),
            ),
    )
    .await;
    assert!(service
        .ton_token_balance(&endpoints, "owner", &master)
        .await
        .is_err());
    rpc.abort();
}
