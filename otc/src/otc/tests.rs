use super::{
    amount,
    booking::{QuoteRequest, RfqRequest},
    config::{Config, PROFILE},
    model::{Direction, Evidence, FeePolicy, Terms},
    protocol, Service,
};
use chrono::{Duration, Utc};
use serde_json::{json, Value};
use std::sync::Arc;
use uuid::Uuid;

mod qr_observers;
mod vault;

fn config() -> Config {
    Config { enabled:true, demo:true, origin:"https://app.example".into(), relay_origin:"https://relay.example".into(),matcher_actor:"https://relay.example/actors/matcher".into(),desk_actor:"https://relay.example/actors/desk".into(),desk_name:"Fixture desk".into(),ever_resource:"https://assets.example/native-ever-everscale-42".into(),usdt_resource:"https://assets.example/usdt-ethereum-1-dac17f958d2ee523a2206206994597c13d831ec7".into(),ever_wallet:format!("0:{}","a".repeat(64)),usdt_wallet:format!("0x{}","a".repeat(40)),ever_gas_reserve:"1".into(),eth_gas_reserve:"0.01".into(),min_usdt:"1".into(),max_usdt:"100000".into(),quote_seconds:120,payment_seconds:300,payout_seconds:600,staffed_utc_start:0,staffed_utc_end:24,support_owner:"support".into(),incident_owner:"engineer".into(),incident_backup:"backup".into(),refund_policy:"Return verified payment to the booked proved customer wallet after original payout is resolved.".into(),net_delivery_policy:"Verify exact balance increase; quoted receiving allowance covers recipient transaction cost.".into(),..Config::default() }
}

pub(super) fn rpc_test_service() -> Service {
    Service {
        secrets_key: Arc::from("fixture-key"),
        wallets: pay3flow_wallets::Service {
            pool: crate::db::build_pool_for_tests(),
            cfg: Arc::new(config()),
            secrets: crate::core::crypto::SecretBox::new("fixture-key"),
            jwt: crate::core::jwt::Jwt::new("fixture-jwt"),
            http: reqwest::Client::new(),
        },
        ton_pace: Arc::new(super::chain::ton::TonPacer::new(std::time::Duration::ZERO)),
        near_intents: None,
        telegram: None,
        chat_rate: Default::default(),
    }
}

fn fixture_intents(endpoint: &str) -> crate::route_engine::NearIntentsProvider {
    use crate::route_engine::{NearIntentsProvider, NearToken};

    let provider = NearIntentsProvider::new(endpoint, None).unwrap();
    let mut tokens: Vec<_> = [("USDT", super::config::USDT), ("USDC", super::config::USDC)]
        .into_iter()
        .map(|(symbol, contract)| NearToken {
            asset_id: format!("nep141:eth-{contract}.omft.near"),
            blockchain: "eth".into(),
            symbol: symbol.into(),
            decimals: Some(6),
            contract_address: Some(contract.into()),
        })
        .collect();
    tokens.push(NearToken {
        asset_id: "nep141:usdt.tether-token.near".into(),
        blockchain: "near".into(),
        symbol: "USDT".into(),
        decimals: Some(6),
        contract_address: Some("usdt.tether-token.near".into()),
    });
    provider.set_supported_tokens(tokens);
    provider
}

#[tokio::test]
async fn ton_treasury_uses_the_wallet_method_and_confirms_the_stored_boc() {
    use super::temp_wallet::{ton, Chain, WalletMaterial};
    use axum::{
        extract::Path,
        http::StatusCode,
        routing::{get, post},
        Json, Router,
    };
    use base64::Engine;
    use std::sync::atomic::{AtomicBool, Ordering};

    let material = WalletMaterial::from_raw(Chain::Ton, &[3; 32]).unwrap();
    let owner = material.address().unwrap();
    let recipient = format!("0:{}", "a".repeat(64));
    let internal_hash = "b".repeat(64);
    let signed = material
        .sign_ton_transfer(&ton::TonTransfer {
            to: recipient.clone(),
            amount: 500_000_000,
            jetton_wallet: None,
            seqno: 37,
            now: Utc::now().timestamp() as u32,
            comment: None,
        })
        .unwrap();
    let reference = ton::message_hash(&signed).unwrap();
    let body_hash = ton::message_body_hash(&signed).unwrap();
    let encoded = base64::engine::general_purpose::STANDARD.encode(&signed);
    let account = super::chain::ton::canonical_address(&owner).unwrap();
    let timestamp = Utc::now().timestamp() - 301;
    let outbound = json!({"destination": recipient, "hash": internal_hash});
    let inbound = json!({"hash": internal_hash, "bounce": false, "bounced": false});
    let tonapi_tx = json!({
        "account": {"address": account}, "utime": timestamp,
        "success": true, "aborted": false, "in_msg": {"hash": reference}, "out_msgs": [outbound],
    });
    let toncenter_tx = json!({
        "account": account, "now": timestamp, "description": {"aborted": false},
        "in_msg": {"message_content": {"hash": body_hash}}, "out_msgs": [outbound],
    });
    let tonapi_credit = json!({
        "account": {"address": recipient}, "utime": timestamp, "in_msg": inbound,
        "success": false, "aborted": true, "credit_phase": {"credit": 500_000_000},
    });
    let toncenter_credit = json!({
        "account": recipient, "now": timestamp, "in_msg": inbound,
        "description": {"aborted": true, "credit_ph": {"credit": "500000000"}},
    });
    let indexed = Arc::new(AtomicBool::new(false));
    let toncenter_indexed = indexed.clone();
    let tonapi_hash = internal_hash.clone();
    let expected_owner = account.clone();
    let app = Router::new()
        .route(
            "/v2/blockchain/accounts/:owner/methods/seqno",
            get(move |Path(address): Path<String>| {
                let owner = expected_owner.clone();
                async move {
                    assert_eq!(address, owner);
                    Json(json!({"success": true, "decoded": {"seqno": 37}}))
                }
            }),
        )
        .route(
            "/v2/blockchain/message",
            post(move |Json(body): Json<Value>| {
                let encoded = encoded.clone();
                async move {
                    assert_eq!(body["boc"], encoded);
                    StatusCode::OK
                }
            }),
        )
        .route(
            "/v2/blockchain/accounts/:owner/transactions",
            get(move || {
                let tx = tonapi_tx.clone();
                async move { Json(json!({"transactions": [tx]})) }
            }),
        )
        .route(
            "/v2/blockchain/messages/:hash/transaction",
            get(move |Path(hash): Path<String>| {
                let credit = tonapi_credit.clone();
                let matched = hash == tonapi_hash;
                async move { matched.then_some(Json(credit)).ok_or(StatusCode::NOT_FOUND) }
            }),
        )
        .route(
            "/toncenter/api/v3/runGetMethod",
            post(|Json(body): Json<Value>| async move {
                assert_eq!(body["method"], "seqno");
                Json(json!({"exit_code": 0, "stack": [{"type": "num", "value": "0x24"}]}))
            }),
        )
        .route(
            "/toncenter/api/v3/transactionsByMessage",
            get(
                move |axum::extract::Query(query): axum::extract::Query<
                    std::collections::HashMap<String, String>,
                >| {
                    let tx = toncenter_tx.clone();
                    let body_hash = body_hash.clone();
                    let credit = toncenter_credit.clone();
                    let indexed = toncenter_indexed.load(Ordering::Relaxed);
                    let internal_hash = internal_hash.clone();
                    async move {
                        assert_eq!(query["direction"], "in");
                        let transactions = if query
                            .get("body_hash")
                            .is_some_and(|hash| hash == &body_hash)
                        {
                            vec![tx]
                        } else if indexed && query.get("msg_hash") == Some(&internal_hash) {
                            vec![credit]
                        } else {
                            Vec::new()
                        };
                        Json(json!({"transactions": transactions}))
                    }
                },
            ),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let endpoints = [base.clone(), format!("{base}/toncenter")];
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let service = rpc_test_service();
    assert_eq!(service.ton_seqno(&endpoints, &account).await.unwrap(), 37);
    service.ton_send_boc(&endpoints, &signed).await.unwrap();
    for (available, confirmation) in [(false, None), (true, Some(true))] {
        indexed.store(available, Ordering::Relaxed);
        assert_eq!(
            service
                .ton_message_confirmed(
                    &endpoints,
                    &reference,
                    &account,
                    Some(&signed),
                    Some(&recipient)
                )
                .await
                .unwrap(),
            confirmation
        );
    }
    task.abort();
}

#[tokio::test]
async fn ton_reads_retry_throttling_and_authenticate_each_provider() {
    use axum::http::{header, HeaderMap, StatusCode};
    use axum::{extract::Path, routing::get, Json, Router};
    use std::sync::atomic::{AtomicUsize, Ordering};

    let tonapi_calls = Arc::new(AtomicUsize::new(0));
    let tonapi_count = tonapi_calls.clone();
    let app = Router::new()
        .route(
            "/v2/accounts/:owner",
            get(move |Path(owner): Path<String>, headers: HeaderMap| {
                let calls = tonapi_count.clone();
                async move {
                    assert_eq!(owner, "owner");
                    assert_eq!(
                        headers
                            .get(header::AUTHORIZATION)
                            .and_then(|value| value.to_str().ok()),
                        Some("Bearer tonapi-key")
                    );
                    if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                        return (
                            StatusCode::TOO_MANY_REQUESTS,
                            [(header::RETRY_AFTER, "0")],
                            Json(json!({"error": "rate limit: anonymous tier"})),
                        );
                    }
                    (
                        StatusCode::OK,
                        [(header::RETRY_AFTER, "0")],
                        Json(json!({"balance": "42"})),
                    )
                }
            }),
        )
        .route(
            "/toncenter/api/v3/accountStates",
            get(move |headers: HeaderMap| async move {
                assert_eq!(
                    headers
                        .get("x-api-key")
                        .and_then(|value| value.to_str().ok()),
                    Some("toncenter-key")
                );
                Json(json!({"accounts": [{"balance": "7"}]}))
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut service = rpc_test_service();
    {
        let cfg = Arc::make_mut(&mut service.cfg);
        cfg.ton_api_key = Some("tonapi-key".into());
        cfg.toncenter_api_key = Some("toncenter-key".into());
    }
    assert_eq!(
        service
            .ton_native_balance(&[base.clone()], "owner")
            .await
            .unwrap(),
        42
    );
    assert_eq!(tonapi_calls.load(Ordering::SeqCst), 2);
    assert_eq!(
        service
            .ton_native_balance(&[format!("{base}/toncenter")], "owner")
            .await
            .unwrap(),
        7
    );
    task.abort();
}

#[tokio::test]
async fn solana_balance_rejects_an_evm_owner_before_calling_rpc() {
    let error = rpc_test_service()
        .solana_token_balance(
            &[],
            &format!("0x{}", "a".repeat(40)),
            "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB",
        )
        .await
        .unwrap_err();
    assert_eq!(error.to_string(), "invalid SPL token owner");
}

#[tokio::test]
async fn solana_requires_two_finalized_heights_past_expiry_before_checking_history() {
    use axum::{extract::Path, routing::post, Json, Router};
    use std::sync::{Arc, Mutex};

    let calls = Arc::new(Mutex::new(Vec::new()));
    let received_calls = calls.clone();
    let app = Router::new().route(
        "/:height/:landed",
        post(
            move |Path((height, landed)): Path<(u64, bool)>, Json(request): Json<Value>| {
                let calls = received_calls.clone();
                async move {
                    let method = request["method"].as_str().unwrap();
                    calls.lock().unwrap().push((height, method.to_string()));
                    let result = match method {
                        "getBlockHeight" => {
                            assert_eq!(request["params"][0]["commitment"], "finalized");
                            json!(height)
                        }
                        "getSignatureStatuses" => {
                            assert_eq!(request["params"][0][0], "stored-signature");
                            assert_eq!(request["params"][1]["searchTransactionHistory"], true);
                            let status = if landed {
                                json!({"confirmationStatus": "finalized", "err": null})
                            } else {
                                Value::Null
                            };
                            json!({"value": [status]})
                        }
                        _ => panic!("unexpected Solana RPC method {method}"),
                    };
                    Json(json!({"result": result}))
                }
            },
        ),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let service = rpc_test_service();
    for (second, expired) in [
        ("100/false", false),
        ("101/true", false),
        ("102/false", true),
    ] {
        let endpoints = [format!("{base}/101/false"), format!("{base}/{second}")];
        assert_eq!(
            service
                .solana_transaction_expired(&endpoints, "stored-signature", 100)
                .await
                .unwrap(),
            expired
        );
    }
    let calls = calls.lock().unwrap();
    assert!(!calls
        .iter()
        .any(|(height, method)| *height == 100 && method == "getSignatureStatuses"));
    for pair in calls
        .windows(2)
        .filter(|pair| pair[1].1 == "getSignatureStatuses")
    {
        assert_eq!(pair[0], (pair[1].0, "getBlockHeight".into()));
    }
    task.abort();
}

#[tokio::test]
async fn evm_fee_estimates_tolerate_independent_rpc_heads() {
    use axum::{extract::Path, routing::post, Json, Router};
    let app = Router::new().route(
        "/:node",
        post(|Path(node): Path<usize>, Json(request): Json<Value>| async move {
            let value = match request["method"].as_str().unwrap() {
                "eth_getBlockByNumber" => json!({"number": format!("0x{node:x}"), "baseFeePerGas": format!("0x{:x}", node as u64 * 100_000_000_000)}),
                "eth_maxPriorityFeePerGas" => json!(format!("0x{:x}", node * 2)),
                "eth_estimateGas" => json!(format!("0x{:x}", node * 21_000)),
                "eth_chainId" | "eth_getTransactionCount" => json!("0x1"),
                _ => panic!("unexpected RPC call {request}"),
            };
            Json(json!({"jsonrpc": "2.0", "id": request["id"], "result": value}))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let service = rpc_test_service();
    let net = super::chain::EvmNet {
        rpcs: vec![format!("{base}/1"), format!("{base}/2")],
        chain_id: 1,
        usdt: service.cfg.usdt_wallet.clone(),
    };
    assert_eq!(service.evm_base_fee(&net).await.unwrap(), 200_000_000_000);
    assert_eq!(service.evm_max_priority_fee(&net).await.unwrap(), 4);
    assert_eq!(
        service
            .evm_estimate_gas(&net, &net.usdt, &net.usdt, &[], 0)
            .await
            .unwrap(),
        42_000
    );
    let material =
        super::temp_wallet::WalletMaterial::generate(super::temp_wallet::Chain::Ethereum).unwrap();
    let (signed, gas_cost) = service
        .evm_sign_temp_token_transfer(
            &material,
            &net,
            &net.usdt,
            &format!("0x{}", "f".repeat(40)),
            1_000_000,
        )
        .await
        .unwrap();
    assert!(!signed.is_empty());
    assert_eq!(gas_cost, 52_500 * 400_000_000_004);
    assert!(gas_cost > amount::units(&service.cfg.temp_gas_reserve, 18).unwrap());
    task.abort();
}

pub(super) fn terms(direction: Direction) -> Terms {
    let cfg = config();
    let now = Utc::now();
    let (input, output) = if direction == Direction::Buy {
        ("100", "200")
    } else {
        ("200", "100")
    };
    let input_units =
        amount::units(input, if direction == Direction::Buy { 6 } else { 9 }).unwrap();
    let output_units =
        amount::units(output, if direction == Direction::Buy { 9 } else { 6 }).unwrap();
    let mut terms = Terms {
        escrow: None,
        demo: true,
        direction,
        input: input.into(),
        output: output.into(),
        input_units: input_units.to_string(),
        output_units: output_units.to_string(),
        customer_actor: "https://relay.example/actors/customer".into(),
        desk_actor: cfg.desk_actor.clone(),
        customer_ever: format!("0:{}", "b".repeat(64)),
        customer_usdt: format!("0x{}", "b".repeat(40)),
        desk_ever: cfg.ever_wallet.clone(),
        desk_usdt: cfg.usdt_wallet.clone(),
        quote_by: now + Duration::minutes(2),
        pay_by: now + Duration::minutes(7),
        payout_by: now + Duration::minutes(17),
        network_costs: "Fixture gas separate".into(),
        ever_receiving_cost_units: "1000000".into(),
        refund_policy: cfg.refund_policy.clone(),
        fee_policy: FeePolicy {
            version: "desk-0.25pct-floor5-v1".into(),
            rate: "0.0025".into(),
            floor: "5".into(),
            basis_units: "100000000".into(),
            fee_units: "5000000".into(),
            precision: 6,
        },
        proposal: Value::Null,
    };
    terms.proposal = protocol::proposal(
        "https://relay.example/actors/desk/quotes/fixture",
        &terms,
        &cfg,
    );
    terms
}
#[test]
fn negotiation_rejects_changed_terms_and_identities() {
    for direction in [Direction::Buy, Direction::Sell] {
        let terms = terms(direction);
        let offer = protocol::offer("https://relay.example/actors/customer/offers/test", &terms);
        let accepted = protocol::acceptance(
            "https://relay.example/actors/desk/decisions/test",
            &offer,
            &terms,
        );
        protocol::validate_offer(&offer, &terms, Utc::now()).unwrap();
        protocol::validate_acceptance(&accepted, &offer, &terms).unwrap();
        for pointer in [
            "/result/stipulates/resourceQuantity/hasNumericalValue",
            "/result/stipulates/satisfies",
            "/result/stipulates/resourceQuantity/hasUnit",
            "/actor",
            "/object",
            "/result/id",
            "/result/stipulates/id",
            "/result/type",
        ] {
            let mut bad = accepted.clone();
            *bad.pointer_mut(pointer).unwrap() = json!("altered");
            assert!(
                protocol::validate_acceptance(&bad, &offer, &terms).is_err(),
                "{pointer}"
            );
        }
        let mut public = accepted;
        public["cc"] = json!(["https://www.w3.org/ns/activitystreams#Public"]);
        assert!(protocol::validate_acceptance(&public, &offer, &terms).is_err());
        assert!(
            protocol::validate_offer(&offer, &terms, terms.quote_by + Duration::seconds(1))
                .is_err()
        );
    }
}
#[test]
fn ethereum_receipt_requires_exact_token_sender_nonce_and_finality() {
    let leg = terms(Direction::Buy).leg("payment").unwrap();
    let hash = format!("0x{}", "c".repeat(64));
    let tx = json!({"hash":hash,"from":leg.sender,"to":super::config::USDT,"input":super::chain::ethereum::transfer_data(&leg).unwrap(),"nonce":"0x3"});
    let block = json!({"hash":"canonical","timestamp":"0x640","number":"0x64"});
    let receipt = json!({"status":"0x1","blockHash":"canonical","blockNumber":"0x64","transactionHash":hash,"logs":[{"address":super::config::USDT,"topics":["0xddf252ad1be2c89b69c2b068fc378daa952ba7f163c4a11628f55a4df523b3ef",format!("0x{:0>64}",leg.sender.trim_start_matches("0x")),format!("0x{:0>64}",leg.recipient.trim_start_matches("0x"))],"data":"0x5f5e100","logIndex":"0x0","removed":false}]});
    assert!(
        !super::chain::ethereum::receipt(
            &receipt,
            &tx,
            &block,
            99,
            &leg,
            Some(3),
            super::config::USDT
        )
        .unwrap()
        .unwrap()
        .finalized
    );
    assert!(
        super::chain::ethereum::receipt(
            &receipt,
            &tx,
            &block,
            100,
            &leg,
            Some(3),
            super::config::USDT
        )
        .unwrap()
        .unwrap()
        .finalized
    );
    for pointer in [
        "/status",
        "/blockHash",
        "/logs/0/address",
        "/logs/0/data",
        "/logs/0/topics/1",
        "/logs/0/topics/2",
    ] {
        let mut bad = receipt.clone();
        *bad.pointer_mut(pointer).unwrap() = json!("0x0");
        assert!(
            super::chain::ethereum::receipt(
                &bad,
                &tx,
                &block,
                100,
                &leg,
                Some(3),
                super::config::USDT
            )
            .is_err(),
            "{pointer}"
        );
    }
    // Nonce is no longer a hard requirement: a user may speed up or replace
    // the transfer with a different nonce while keeping the same sender,
    // recipient, token and amount, so a nonce mismatch alone must not reject
    // otherwise valid evidence.
    assert!(super::chain::ethereum::receipt(
        &receipt,
        &tx,
        &block,
        100,
        &leg,
        Some(4),
        super::config::USDT
    )
    .is_ok());
    let mut bad = receipt.clone();
    bad["logs"][0]["removed"] = json!(true);
    assert!(super::chain::ethereum::receipt(
        &bad,
        &tx,
        &block,
        100,
        &leg,
        Some(3),
        super::config::USDT
    )
    .is_err());
    let mut bad = receipt;
    let duplicated = bad["logs"][0].clone();
    bad["logs"].as_array_mut().unwrap().push(duplicated);
    assert!(super::chain::ethereum::receipt(
        &bad,
        &tx,
        &block,
        100,
        &leg,
        Some(3),
        super::config::USDT
    )
    .is_err());
}

#[test]
fn ethereum_receipt_matches_checksummed_wallets_against_lowercase_chain_data() {
    // Wallets are configured in EIP-55 mixed case, while RPC answers are
    // lower-case hex; a difference in case is not a different transfer.
    let mut leg = terms(Direction::Buy).leg("payment").unwrap();
    leg.sender = "0x1d249110d194c792104dCa35B9029db5f1b9652F".into();
    leg.recipient = "0xF5Fd8acFF17d6aa02015b28Bf22642bC23C4202b".into();
    leg.amount = "30000".into();
    leg.transfer_amount = "30000".into();
    let data = super::chain::ethereum::transfer_data(&leg).unwrap();
    assert_eq!(
        data,
        "0xa9059cbb000000000000000000000000f5fd8acff17d6aa02015b28bf22642bc23c4202b0000000000000000000000000000000000000000000000000000000000007530"
    );
    let hash = format!("0x{}", "c".repeat(64));
    let tx = json!({
        "hash":hash, "from":leg.sender.to_ascii_lowercase(), "to":super::config::USDT,
        "input":data.to_ascii_lowercase(), "nonce":"0x3"
    });
    let block = json!({"hash":"canonical","timestamp":"0x640","number":"0x64"});
    let receipt = json!({
        "status":"0x1", "blockHash":"canonical", "blockNumber":"0x64", "transactionHash":hash,
        "logs":[{
            "address":super::config::USDT,
            "topics":[
                "0xddf252ad1be2c89b69c2b068fc378daa952ba7f163c4a11628f55a4df523b3ef",
                format!("0x{:0>64}", leg.sender.trim_start_matches("0x").to_ascii_lowercase()),
                format!("0x{:0>64}", leg.recipient.trim_start_matches("0x").to_ascii_lowercase())
            ],
            "data":"0x7530", "logIndex":"0x0", "removed":false
        }]
    });
    let evidence = super::chain::ethereum::receipt(
        &receipt,
        &tx,
        &block,
        100,
        &leg,
        Some(3),
        super::config::USDT,
    )
    .unwrap()
    .unwrap();
    assert_eq!(evidence.leg, leg);
    assert!(evidence.canonical && evidence.successful);
}

#[test]
fn ethereum_receipt_binds_usdc_to_its_contract() {
    let leg = terms(Direction::Buy).leg("payment").unwrap();
    let hash = format!("0x{}", "c".repeat(64));
    let tx = json!({
        "hash":hash, "from":leg.sender, "to":super::config::USDC,
        "input":super::chain::ethereum::transfer_data(&leg).unwrap(), "nonce":"0x3"
    });
    let block = json!({"hash":"canonical","timestamp":"0x640","number":"0x64"});
    let receipt = json!({
        "status":"0x1", "blockHash":"canonical", "blockNumber":"0x64", "transactionHash":hash,
        "logs":[{
            "address":super::config::USDC,
            "topics":[
                "0xddf252ad1be2c89b69c2b068fc378daa952ba7f163c4a11628f55a4df523b3ef",
                format!("0x{:0>64}", leg.sender.trim_start_matches("0x")),
                format!("0x{:0>64}", leg.recipient.trim_start_matches("0x"))
            ],
            "data":"0x5f5e100", "logIndex":"0x0", "removed":false
        }]
    });
    assert!(
        super::chain::ethereum::receipt(
            &receipt,
            &tx,
            &block,
            100,
            &leg,
            Some(3),
            super::config::USDC,
        )
        .unwrap()
        .unwrap()
        .finalized
    );
    assert!(super::chain::ethereum::receipt(
        &receipt,
        &tx,
        &block,
        100,
        &leg,
        Some(3),
        super::config::USDT,
    )
    .is_err());
}

#[test]
fn ever_receipt_traces_net_delivery_and_bounce() {
    let leg = terms(Direction::Buy).leg("payout").unwrap();
    let transaction = json!({"id":"receiving-tx","now":1600,"status":3,"account_addr":leg.recipient,"aborted":false,"balance_delta":leg.amount,"total_fees":"1000000","in_message":{"id":"receiving-message","src":leg.sender,"dst":leg.recipient,"value":leg.transfer_amount,"bounced":false},"compute":{"success":true,"exit_code":0},"action":null,"bounce":null});
    assert!(
        super::chain::everscale::receipt(&transaction, &leg)
            .unwrap()
            .successful
    );
    let mut bounced = transaction.clone();
    bounced["in_message"]["bounced"] = json!(true);
    assert!(
        !super::chain::everscale::receipt(&bounced, &leg)
            .unwrap()
            .successful
    );
    for pointer in [
        "/balance_delta",
        "/in_message/src",
        "/in_message/dst",
        "/in_message/value",
        "/account_addr",
    ] {
        let mut bad = transaction.clone();
        *bad.pointer_mut(pointer).unwrap() = json!("0");
        assert!(
            super::chain::everscale::receipt(&bad, &leg).is_err(),
            "{pointer}"
        );
    }
}
#[test]
fn wallet_signature_cannot_be_reused_for_another_actor_or_nonce() {
    use k256::ecdsa::SigningKey;
    use sha3::{Digest, Keccak256};
    let key = SigningKey::from_bytes((&[7u8; 32]).into()).unwrap();
    let point = key.verifying_key().to_encoded_point(false);
    let hashed = Keccak256::digest(&point.as_bytes()[1..]);
    let address = format!("0x{}", super::wallet::hex(&hashed[12..]));
    let message = "Origin app, actor customer, nonce single-use";
    let prefixed = format!("\x19Ethereum Signed Message:\n{}{message}", message.len());
    let (signature, recovery) = key
        .sign_digest_recoverable(Keccak256::new_with_prefix(prefixed))
        .unwrap();
    let mut bytes = signature.to_bytes().to_vec();
    bytes.push(recovery.to_byte() + 27);
    let signature = super::wallet::hex(&bytes);
    super::wallet::verify_evm(message, &signature, &address).unwrap();
    assert!(super::wallet::verify_evm("other actor or nonce", &signature, &address).is_err());
}

pub(super) async fn fixture() -> (Service, tokio::task::JoinHandle<()>, String) {
    let url = std::env::var("OTC_TEST_DATABASE_URL")
        .expect("set OTC_TEST_DATABASE_URL to an isolated PostgreSQL database");
    let root = crate::db::build_pool(&url).await.unwrap();
    let schema = format!("otc_test_{}", Uuid::new_v4().simple());
    root.get()
        .await
        .unwrap()
        .batch_execute(&format!("CREATE SCHEMA {schema}"))
        .await
        .unwrap();
    let sep = if url.contains('?') { '&' } else { '?' };
    let pool = crate::db::build_pool(&format!("{url}{sep}options=-csearch_path%3D{schema}"))
        .await
        .unwrap();
    crate::db::apply_schema(&pool).await.unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let mut cfg = config();
    cfg.demo = false;
    cfg.relay_origin = base.clone();
    cfg.desk_actor = format!("{base}/actors/desk");
    cfg.matcher_actor = format!("{base}/actors/matcher");
    cfg.ethereum_rpc = vec![base.clone(), base.clone()];
    cfg.fee_recipients
        .insert("ethereum".into(), format!("0x{}", "f".repeat(40)));
    let proposals = json!({"orderedItems":[protocol::listing(&format!("{}/listings/buy",cfg.desk_actor),Direction::Buy,&cfg),protocol::listing(&format!("{}/listings/sell",cfg.desk_actor),Direction::Sell,&cfg)]});
    let app = axum::Router::new()
        .route(
            "/actors/desk/outbox",
            axum::routing::get(move || {
                let body = proposals.clone();
                async move {
                    (
                        [
                            ("x-relay-profile", PROFILE),
                            ("x-relay-signatures", "required"),
                        ],
                        axum::Json(body),
                    )
                }
            }),
        )
        .route(
            "/",
            axum::routing::post(|axum::Json(body): axum::Json<Value>| async move {
                axum::Json(json!({"jsonrpc":"2.0","id":body["id"],"result":if body["method"]=="eth_chainId" {"0x1"}else{"0x3"}}))
            }),
        );
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let service = Service {
        secrets_key: Arc::from("fixture-key"),
        wallets: pay3flow_wallets::Service {
            pool,
            cfg: Arc::new(cfg),
            secrets: crate::core::crypto::SecretBox::new("fixture-key"),
            jwt: crate::core::jwt::Jwt::new("fixture-jwt"),
            http: reqwest::Client::new(),
        },
        ton_pace: Arc::new(super::chain::ton::TonPacer::new(std::time::Duration::ZERO)),
        near_intents: Some(fixture_intents(&base)),
        telegram: None,
        chat_rate: std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
    };
    let client = service.pool.get().await.unwrap();
    client.batch_execute("UPDATE otc_controls SET paused=FALSE; UPDATE otc_observers SET paused=FALSE,last_scan=now(),checkpoint='{\"block\":\"0x1\",\"timestamp\":\"2026-10-10T00:00:00Z\"}'; INSERT INTO otc_inventory(chain,balance,gas_reserve,observed_at) VALUES('ethereum',1000000000,0,now()),('everscale',10000000000000,1000000000,now())").await.unwrap();
    for (actor, ever, usdt) in [
        (
            service.cfg.desk_actor.clone(),
            service.cfg.ever_wallet.clone(),
            service.cfg.usdt_wallet.clone(),
        ),
        (
            format!("{base}/actors/customer"),
            format!("0:{}", "b".repeat(64)),
            format!("0x{}", "b".repeat(40)),
        ),
        (
            format!("{base}/actors/customer2"),
            format!("0:{}", "d".repeat(64)),
            format!("0x{}", "d".repeat(40)),
        ),
    ] {
        for (chain, address) in [("everscale", ever), ("ethereum", usdt)] {
            client
                .execute(
                    "INSERT INTO otc_wallets VALUES($1,$2,$3,now())",
                    &[&actor, &chain, &address],
                )
                .await
                .unwrap();
        }
    }
    (service, task, format!("{base}/actors/customer"))
}
async fn negotiated(
    service: &Service,
    actor: &str,
    direction: Direction,
    input: &str,
    output: &str,
) -> Uuid {
    let slug = if direction == Direction::Buy {
        "buy"
    } else {
        "sell"
    };
    let rfq = service
        .rfq(
            actor,
            &Uuid::new_v4().to_string(),
            RfqRequest {
                direction,
                input: input.into(),
                listing_id: format!("{}/listings/{slug}", service.cfg.desk_actor),
            },
        )
        .await
        .unwrap();
    let rfq_id = Uuid::parse_str(rfq["id"].as_str().unwrap()).unwrap();
    let client = service.pool.get().await.unwrap();
    let body: Value = client
        .query_one("SELECT body FROM otc_rfq WHERE id=$1", &[&rfq_id])
        .await
        .unwrap()
        .get(0);
    service
        .ingest(&service.cfg.desk_actor, &body, 1)
        .await
        .unwrap();
    let quote = service
        .quote(
            &service.cfg.desk_actor,
            QuoteRequest {
                rfq_id,
                output: output.into(),
                network_costs: "Fixture sender gas + 0.001 EVER receiving allowance".into(),
                ever_receiving_cost: "0.001".into(),
            },
        )
        .await
        .unwrap();
    let id = Uuid::parse_str(quote["trade"]["id"].as_str().unwrap()).unwrap();
    let trade = service.owned_trade(actor, id).await.unwrap();
    service
        .ingest(actor, &trade.terms.proposal, 2)
        .await
        .unwrap();
    service.apply(actor, id).await.unwrap();
    let offer = service.owned_trade(actor, id).await.unwrap().offer.unwrap();
    service
        .ingest(&service.cfg.desk_actor, &offer, 3)
        .await
        .unwrap();
    id
}
fn evidence(trade: &super::model::Trade, kind: &str, identity: &str) -> Evidence {
    Evidence {
        chain: trade.terms.leg(kind).unwrap().chain.clone(),
        identity: identity.into(),
        leg: trade.terms.leg(kind).unwrap(),
        included_at: Utc::now(),
        canonical: true,
        finalized: true,
        successful: true,
        raw: json!({"simulation":true}),
    }
}
async fn accept(service: &Service, actor: &str, id: Uuid) {
    service
        .decide(&service.cfg.desk_actor, id, true)
        .await
        .unwrap();
    let decision = service
        .owned_trade(actor, id)
        .await
        .unwrap()
        .decision
        .unwrap();
    service.ingest(actor, &decision, 4).await.unwrap();
}
pub(super) async fn cleanup(service: Service, task: tokio::task::JoinHandle<()>) {
    task.abort();
    let schema: String = service
        .pool
        .get()
        .await
        .unwrap()
        .query_one("SELECT current_schema()", &[])
        .await
        .unwrap()
        .get(0);
    service
        .pool
        .get()
        .await
        .unwrap()
        .batch_execute(&format!("DROP SCHEMA {schema} CASCADE"))
        .await
        .unwrap();
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL; run cargo test otc::tests -- --include-ignored"]
async fn database_settlement_recovery_and_access() {
    let (service, task, actor) = fixture().await;
    for (direction, input, output) in [
        (Direction::Buy, "100", "200"),
        (Direction::Sell, "200", "100"),
    ] {
        let id = negotiated(&service, &actor, direction, input, output).await;
        assert!(service
            .prepare(&actor, id, "before-acceptance", "payment")
            .await
            .is_err());
        accept(&service, &actor, id).await;
        let trade = service.owned_trade(&actor, id).await.unwrap();
        assert_eq!(trade.state, "accepted");
        assert!(service.details("outsider", id).await.is_err());
        assert!(service.decide(&actor, id, true).await.is_err());
        let payment = evidence(&trade, "payment", &format!("payment-{id}"));
        service.credit(id, "payment", &payment).await.unwrap();
        service.credit(id, "payment", &payment).await.unwrap();
        assert_eq!(
            service.owned_trade(&actor, id).await.unwrap().state,
            "funded"
        );
        let payout = evidence(&trade, "payout", &format!("payout-{id}"));
        let (a, b) = tokio::join!(
            service.credit(id, "payout", &payout),
            service.credit(id, "payout", &payout)
        );
        a.unwrap();
        b.unwrap();
        assert_eq!(
            service.owned_trade(&actor, id).await.unwrap().state,
            "completed"
        );
        let row = service
            .pool
            .get()
            .await
            .unwrap()
            .query_one(
                "SELECT count(*),sum(amount)::text FROM otc_ledger WHERE trade_id=$1",
                &[&id],
            )
            .await
            .unwrap();
        assert_eq!(row.get::<_, i64>(0), 1);
        assert_eq!(row.get::<_, String>(1), "5000000");
        assert!(service
            .pool
            .get()
            .await
            .unwrap()
            .execute(
                "UPDATE otc_trades SET terms=jsonb_set(terms,'{output}','\"999\"') WHERE id=$1",
                &[&id]
            )
            .await
            .is_err());
    }
    let id = negotiated(&service, &actor, Direction::Buy, "100", "200").await;
    accept(&service, &actor, id).await;
    let mut live = service.clone();
    let mut cfg = (*live.cfg).clone();
    cfg.demo = false;
    live.cfg = Arc::new(cfg);
    let prepared = live
        .prepare(&actor, id, "persistent-handoff", "payment")
        .await
        .unwrap();
    assert_eq!(prepared["state"], "unknown");
    let restarted = live.clone();
    assert_eq!(
        restarted
            .prepare(&actor, id, "persistent-handoff", "payment")
            .await
            .unwrap()["id"],
        prepared["id"]
    );
    assert!(restarted
        .prepare(&actor, id, "another-send", "payment")
        .await
        .is_err());
    let trade = service.owned_trade(&actor, id).await.unwrap();
    let payment = evidence(&trade, "payment", &format!("payment-{id}"));
    service.credit(id, "payment", &payment).await.unwrap();
    // A lost desk payout response blocks a refund and a new payout.
    service.pool.get().await.unwrap().execute("INSERT INTO otc_attempts(id,trade_id,kind,chain,state,instructions,idempotency_key) VALUES($1,$2,'payout','everscale','unknown',$3,'lost-response')",&[&Uuid::new_v4(),&id,&json!({"leg":trade.terms.leg("payout").unwrap()})]).await.unwrap();
    assert!(live
        .prepare(&service.cfg.desk_actor, id, "duplicate-payout", "payout")
        .await
        .is_err());
    assert!(live
        .prepare(&service.cfg.desk_actor, id, "unsafe-refund", "refund")
        .await
        .is_err());
    let dashboard = service.dashboard(&service.cfg.desk_actor).await.unwrap();
    assert_eq!(dashboard["economics"]["accrued_usdt_units"], "10000000");
    assert_eq!(dashboard["economics"]["collected_usdt_units"], "0");
    assert_eq!(dashboard["open_funded_cases"].as_array().unwrap().len(), 1);
    service
        .incident(
            "lost-payout",
            "P1",
            Some(id),
            "payout",
            json!({"simulation":true}),
        )
        .await
        .unwrap();
    assert!(service
        .incident_action(
            &service.cfg.desk_actor,
            "lost-payout",
            super::operations::IncidentAction {
                action: "close".into(),
                evidence: json!({"service":"restored"}),
                customer_update: None
            }
        )
        .await
        .is_err());
    cleanup(service, task).await;
}
#[tokio::test]
#[ignore = "requires isolated PostgreSQL"]
async fn concurrent_reservation_and_unknown_booking_are_blocked() {
    let (service, task, actor) = fixture().await;
    let other = actor.replace("customer", "customer2");
    let a = negotiated(&service, &actor, Direction::Sell, "100", "800").await;
    assert!(service
        .rfq(
            &actor,
            "blocked",
            RfqRequest {
                direction: Direction::Buy,
                input: "100".into(),
                listing_id: format!("{}/listings/buy", service.cfg.desk_actor)
            }
        )
        .await
        .is_err());
    let b = negotiated(&service, &other, Direction::Sell, "100", "800").await;
    let (left, right) = tokio::join!(
        service.decide(&service.cfg.desk_actor, a, true),
        service.decide(&service.cfg.desk_actor, b, true)
    );
    assert_ne!(left.is_ok(), right.is_ok());
    let reserved: String = service
        .pool
        .get()
        .await
        .unwrap()
        .query_one("SELECT sum(amount)::text FROM otc_reservations", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(reserved, "800000000");
    cleanup(service, task).await;
}
#[tokio::test]
#[ignore = "requires isolated PostgreSQL"]
async fn late_payment_verified_refund_and_incident_disposition() {
    let (service, task, actor) = fixture().await;
    let id = negotiated(&service, &actor, Direction::Sell, "200", "100").await;
    accept(&service, &actor, id).await;
    let trade = service.owned_trade(&actor, id).await.unwrap();
    let mut late = evidence(&trade, "payment", "late-payment");
    late.included_at = trade.terms.pay_by + Duration::seconds(1);
    service.credit(id, "payment", &late).await.unwrap();
    assert_eq!(
        service.owned_trade(&actor, id).await.unwrap().state,
        "review"
    );
    let key = format!("late-payment:{id}");
    service
        .incident_action(
            &service.cfg.desk_actor,
            &key,
            super::operations::IncidentAction {
                action: "service_restored".into(),
                evidence: json!({"regression_test":"late payment remains review"}),
                customer_update: Some(
                    "Your payment is in review; the desk is arranging the verified refund.".into(),
                ),
            },
        )
        .await
        .unwrap();
    assert!(service
        .incident_action(
            &service.cfg.desk_actor,
            &key,
            super::operations::IncidentAction {
                action: "close".into(),
                evidence: json!({"health":"restored"}),
                customer_update: None
            }
        )
        .await
        .is_err());
    let refund = evidence(&trade, "refund", "refund-proof");
    service.credit(id, "refund", &refund).await.unwrap();
    service.credit(id, "refund", &refund).await.unwrap();
    let count: i64 = service
        .pool
        .get()
        .await
        .unwrap()
        .query_one("SELECT count(*) FROM otc_ledger WHERE trade_id=$1", &[&id])
        .await
        .unwrap()
        .get(0);
    assert_eq!(count, 0);
    for action in ["acknowledge", "update", "financially_resolved", "close"] {
        service.incident_action(&service.cfg.desk_actor,&key,super::operations::IncidentAction{action:action.into(),evidence:json!({"refund":"refund-proof","root_cause":"fixture late payment","preventive_test":"late_payment_verified_refund_and_incident_disposition","follow_up_owner":"desk","follow_up_date":"2026-10-12"}),customer_update:None}).await.unwrap();
    }
    assert_eq!(
        service.owned_trade(&actor, id).await.unwrap().state,
        "refunded"
    );
    cleanup(service, task).await;
}
#[tokio::test]
#[ignore = "requires isolated PostgreSQL"]
async fn monitoring_zero_traffic_stale_data_and_fee_accounting() {
    let (service, task, actor) = fixture().await;
    let dashboard = service.dashboard(&service.cfg.desk_actor).await.unwrap();
    assert!(dashboard["quote_coverage"]["rate"].is_null());
    assert!(dashboard["on_time_payout"]["rate"].is_null());
    assert!(dashboard["reporting"]["quote_response_p95_seconds"].is_null());
    assert_eq!(
        dashboard["reporting"]["agreed_usdt_leg_notional_units"],
        "0"
    );
    let metrics = service.metrics(&service.cfg.desk_actor).await.unwrap();
    assert!(metrics.contains("pay3flow_otc_quote_response_seconds_count"));
    assert!(metrics.contains("pay3flow_otc_custody_gas_funding"));
    assert!(metrics.contains("pay3flow_otc_custody_stalled_settlements"));
    assert!(metrics.contains(
        "pay3flow_otc_custody_stalled_settlements{environment=\"live\",desk=\"onboarded\"} 0"
    ));
    assert!(!metrics.contains(&actor));
    assert!(!metrics.contains("0xaaaa"));
    assert!(service.metrics(&actor).await.is_err());
    let id = negotiated(&service, &actor, Direction::Buy, "100", "200").await;
    accept(&service, &actor, id).await;
    let trade = service.owned_trade(&actor, id).await.unwrap();
    service
        .credit(id, "payment", &evidence(&trade, "payment", "paid"))
        .await
        .unwrap();
    service
        .credit(id, "payout", &evidence(&trade, "payout", "delivered"))
        .await
        .unwrap();
    let request = || super::accounting::EntryRequest {
        trade_id: id,
        kind: "fee_collected".into(),
        amount: "5".into(),
        reference: "fixture-invoice-bank-receipt".into(),
        idempotency_key: "collect-once".into(),
    };
    let first = service
        .accounting_entry(&service.cfg.desk_actor, request())
        .await
        .unwrap();
    assert_eq!(
        first,
        service
            .accounting_entry(&service.cfg.desk_actor, request())
            .await
            .unwrap()
    );
    let mut duplicate = request();
    duplicate.idempotency_key = "second-charge".into();
    assert!(service
        .accounting_entry(&service.cfg.desk_actor, duplicate)
        .await
        .is_err());
    let dashboard = service.dashboard(&service.cfg.desk_actor).await.unwrap();
    assert_eq!(dashboard["economics"]["collected_usdt_units"], "5000000");
    assert_eq!(dashboard["economics"]["unpaid_usdt_units"], "0");
    service
        .pool
        .get()
        .await
        .unwrap()
        .batch_execute("UPDATE otc_observers SET last_scan=NULL,paused=TRUE")
        .await
        .unwrap();
    assert!(service.ready().await.is_err());
    service.alert_tick().await.unwrap();
    let severity: String = service
        .pool
        .get()
        .await
        .unwrap()
        .query_one(
            "SELECT severity FROM otc_incidents WHERE incident_key='observer:ethereum'",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(severity, "P2");
    assert!(service
        .session(
            &crate::core::jwt::Jwt::new("legacy")
                .sign("demo-email")
                .unwrap()
        )
        .await
        .is_err());
    cleanup(service, task).await;
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL"]
async fn wallet_custody_preferences_are_defaulted_and_owner_scoped() {
    let (service, task, actor) = fixture().await;
    let network = "ethereum";
    let address = format!("0x{}", "ab".repeat(20));
    service
        .pool
        .get()
        .await
        .unwrap()
        .execute(
            "INSERT INTO otc_login_wallets(chain,address,actor) VALUES($1,$2,$3)",
            &[&network, &address, &actor],
        )
        .await
        .unwrap();

    let preference = service
        .wallet_custody(
            &actor,
            super::custody::WalletCustodyKey {
                network: "eth".into(),
                address: address.to_ascii_uppercase().replacen("0X", "0x", 1),
            },
        )
        .await
        .unwrap();
    assert_eq!(preference["network"], "ethereum");
    assert_eq!(preference["address"], address);
    assert_eq!(preference["custodial"], false);
    assert!(preference["created_at"].is_null());

    assert!(service
        .wallet_custody(
            "another-actor",
            super::custody::WalletCustodyKey {
                network: network.into(),
                address: address.clone(),
            },
        )
        .await
        .is_err());

    let saved = service
        .set_wallet_custody(
            &actor,
            super::custody::SetWalletCustodyRequest {
                network: network.into(),
                address: address.clone(),
                custodial: true,
            },
        )
        .await
        .unwrap();
    assert_eq!(saved["custodial"], true);
    assert!(!saved["created_at"].is_null());
    assert!(!saved["updated_at"].is_null());

    let disabled = service
        .set_wallet_custody(
            &actor,
            super::custody::SetWalletCustodyRequest {
                network: network.into(),
                address: address.clone(),
                custodial: false,
            },
        )
        .await
        .unwrap();
    assert_eq!(disabled["custodial"], false);
    assert_eq!(disabled["created_at"], saved["created_at"]);

    let client = service.pool.get().await.unwrap();
    // Acceptance reads the frozen preference by (network, address); a missing
    // row means direct delivery, so this must track the stored value.
    assert!(
        !super::repo::custody::custodial_for(&client, network, &address)
            .await
            .unwrap()
    );
    service
        .set_wallet_custody(
            &actor,
            super::custody::SetWalletCustodyRequest {
                network: network.into(),
                address: address.clone(),
                custodial: true,
            },
        )
        .await
        .unwrap();
    assert!(
        super::repo::custody::custodial_for(&client, network, &address)
            .await
            .unwrap()
    );
    assert!(!super::repo::custody::custodial_for(
        &client,
        network,
        &format!("0x{}", "cd".repeat(20))
    )
    .await
    .unwrap());

    cleanup(service, task).await;
}
#[tokio::test]
#[ignore = "requires isolated PostgreSQL"]
async fn alerts_and_demo_signing_gate() {
    let (service, task, actor) = fixture().await;
    let mut cfg = (*service.cfg).clone();
    cfg.alert_webhook = Some(service.cfg.relay_origin.clone());
    let mut alerts = service.clone();
    alerts.cfg = Arc::new(cfg);
    alerts
        .incident(
            "fixture-alert",
            "P0",
            None,
            "integrity",
            json!({"simulation":true}),
        )
        .await
        .unwrap();
    alerts.notify_incidents().await.unwrap();
    let client = alerts.pool.get().await.unwrap();
    let row = client
        .query_one(
            "SELECT notifications FROM otc_incidents WHERE incident_key='fixture-alert'",
            &[],
        )
        .await
        .unwrap();
    assert_eq!(row.get::<_, i32>(0), 1);
    assert!(alerts.ready().await.is_err());
    client
        .batch_execute("UPDATE otc_controls SET paused=FALSE,signing_paused=FALSE")
        .await
        .unwrap();
    let mut cfg = (*service.cfg).clone();
    cfg.demo = true;
    let mut demo = service.clone();
    demo.cfg = Arc::new(cfg);
    let id = negotiated(&demo, &actor, Direction::Buy, "100", "200").await;
    accept(&demo, &actor, id).await;
    assert!(service
        .prepare(&actor, id, "demo-must-stay-demo", "payment")
        .await
        .is_err());
    cleanup(service, task).await;
}
#[test]
fn pinned_peer_fixtures_preserve_direction_mapping() {
    let fixtures: Value =
        serde_json::from_str(include_str!("../../tests/fixtures/otc/negotiation.json")).unwrap();
    for fixture in fixtures.as_array().unwrap() {
        let direction = if fixture["direction"] == "buy" {
            Direction::Buy
        } else {
            Direction::Sell
        };
        let mut terms = terms(direction);
        terms.proposal = fixture["proposal"].clone();
        terms.customer_actor = "https://customer.example/actors/customer".into();
        terms.desk_actor = "https://desk.example/actors/desk".into();
        assert_eq!(terms.proposal["@context"], protocol::context());
        assert_eq!(terms.proposal["unitBased"], false);
        assert_eq!(
            terms.proposal["publishes"]["resourceQuantity"]["hasNumericalValue"],
            terms.output
        );
        assert_eq!(
            terms.proposal["reciprocal"]["resourceQuantity"]["hasNumericalValue"],
            terms.input
        );
        let cfg = config();
        assert_eq!(
            terms.proposal["publishes"]["resourceConformsTo"],
            if direction == Direction::Buy {
                cfg.ever_resource
            } else {
                cfg.usdt_resource
            }
        );
        protocol::validate_offer(&fixture["offer"], &terms, Utc::now()).unwrap();
        protocol::validate_acceptance(&fixture["acceptance"], &fixture["offer"], &terms).unwrap();
    }
}
#[tokio::test]
#[ignore = "requires isolated PostgreSQL"]
async fn invalidated_receipt_reconciles_without_duplicate_fee() {
    let (service, task, actor) = fixture().await;
    let id = negotiated(&service, &actor, Direction::Buy, "100", "200").await;
    accept(&service, &actor, id).await;
    let trade = service.owned_trade(&actor, id).await.unwrap();
    let payment = evidence(&trade, "payment", "original-payment");
    let payout = evidence(&trade, "payout", "original-payout");
    service.credit(id, "payment", &payment).await.unwrap();
    service.credit(id, "payout", &payout).await.unwrap();
    let client = service.pool.get().await.unwrap();
    client
        .execute(
            "UPDATE otc_evidence SET valid=FALSE WHERE trade_id=$1 AND kind='payment'",
            &[&id],
        )
        .await
        .unwrap();
    client
        .execute("UPDATE otc_trades SET state='review' WHERE id=$1", &[&id])
        .await
        .unwrap();
    service.credit(id, "payment", &payment).await.unwrap();
    assert_eq!(
        service.owned_trade(&actor, id).await.unwrap().state,
        "completed"
    );
    let fees: i64 = client
        .query_one(
            "SELECT count(*) FROM otc_ledger WHERE trade_id=$1 AND kind='fee_accrued'",
            &[&id],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(fees, 1);
    let metrics = service.metrics(&service.cfg.desk_actor).await.unwrap();
    assert!(metrics.contains("event=\"completed\",direction=\"buy\"} 1\n"));
    assert_eq!(
        service.dashboard(&service.cfg.desk_actor).await.unwrap()["funnel"]["completed"],
        1
    );
    cleanup(service, task).await;
}
#[tokio::test]
#[ignore = "requires isolated PostgreSQL"]
async fn short_payment_can_only_refund_the_verified_actual_amount() {
    let (service, task, actor) = fixture().await;
    let id = negotiated(&service, &actor, Direction::Buy, "200", "400").await;
    accept(&service, &actor, id).await;
    let trade = service.owned_trade(&actor, id).await.unwrap();
    let mut partial = evidence(&trade, "payment", "short-payment");
    partial.leg.amount = "100000000".into();
    partial.leg.transfer_amount = "100000000".into();
    let attempt = Uuid::new_v4();
    service.pool.get().await.unwrap().execute("INSERT INTO otc_attempts(id,trade_id,kind,chain,state,instructions,idempotency_key) VALUES($1,$2,'payment','ethereum','submitted',$3,'partial-fixture')",&[&attempt,&id,&json!({"leg":trade.terms.leg("payment").unwrap()})]).await.unwrap();
    assert!(service.credit(id, "payment", &partial).await.is_err());
    service.review_payment(id, attempt, &partial).await.unwrap();
    assert_eq!(
        service.owned_trade(&actor, id).await.unwrap().state,
        "review"
    );
    assert!(service
        .prepare(&service.cfg.desk_actor, id, "no-short-fill", "payout")
        .await
        .is_err());
    let dashboard = service.dashboard(&service.cfg.desk_actor).await.unwrap();
    assert_eq!(
        dashboard["reporting"]["outstanding_obligations_by_asset"][0]["units"],
        "100000000"
    );
    assert_eq!(
        dashboard["reporting"]["agreed_usdt_leg_notional_units"],
        "200000000"
    );
    let prepared = service
        .prepare(&service.cfg.desk_actor, id, "actual-refund", "refund")
        .await
        .unwrap();
    assert_eq!(prepared["instructions"]["leg"]["amount"], "100000000");
    let mut refund = evidence(&trade, "refund", "actual-refund");
    refund.leg = serde_json::from_value(prepared["instructions"]["leg"].clone()).unwrap();
    service.credit(id, "refund", &refund).await.unwrap();
    assert_eq!(
        service.owned_trade(&actor, id).await.unwrap().state,
        "refunded"
    );
    let count: i64 = service
        .pool
        .get()
        .await
        .unwrap()
        .query_one("SELECT count(*) FROM otc_ledger WHERE trade_id=$1", &[&id])
        .await
        .unwrap()
        .get(0);
    assert_eq!(count, 0);
    assert_eq!(
        service.owned_trade(&actor, id).await.unwrap().terms.input,
        "200"
    );
    cleanup(service, task).await;
}

/// Isolated service for direct peer-to-peer settlement. The Ethereum RPC answers
/// twice as two independent readers, so quorum reads behave as they do in production.
async fn p2p_fixture() -> (Service, tokio::task::JoinHandle<()>, String, String) {
    fixture_with_vault(Default::default()).await
}

async fn fixture_with_vault(
    scenario: vault::Scenario,
) -> (Service, tokio::task::JoinHandle<()>, String, String) {
    let url = std::env::var("OTC_TEST_DATABASE_URL")
        .expect("set OTC_TEST_DATABASE_URL to an isolated PostgreSQL database");
    let root = crate::db::build_pool(&url).await.unwrap();
    let schema = format!("otc_p2p_test_{}", Uuid::new_v4().simple());
    root.get()
        .await
        .unwrap()
        .batch_execute(&format!("CREATE SCHEMA {schema}"))
        .await
        .unwrap();
    let sep = if url.contains('?') { '&' } else { '?' };
    let pool = crate::db::build_pool(&format!("{url}{sep}options=-csearch_path%3D{schema}"))
        .await
        .unwrap();
    crate::db::apply_schema(&pool).await.unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let mut cfg = config();
    cfg.demo = false;
    cfg.relay_origin = base.clone();
    cfg.desk_actor = format!("{base}/actors/desk");
    cfg.matcher_actor = format!("{base}/actors/matcher");
    cfg.ethereum_rpc = vec![base.clone(), base.clone()];
    cfg.public_offers_enabled = true;
    cfg.p2p_enabled = true;
    cfg.everwallet_code_hashes = vec![super::everwallet::CODE_HASH.to_string()];
    cfg.fee_recipients
        .insert("ethereum".into(), format!("0x{}", "f".repeat(40)));
    let app = vault::routes(pool.clone(), scenario).route(
        "/",
        axum::routing::post(|axum::Json(body): axum::Json<Value>| async move {
            axum::Json(json!({
                "jsonrpc": "2.0",
                "id": body["id"],
                "result": match body["method"].as_str() {
                    Some("eth_getLogs") => json!([]),
                    Some("eth_chainId") => json!("0x1"),
                    Some("eth_getBlockByNumber") => json!({"number": "0x3"}),
                    _ => json!("0x3"),
                }
            }))
        }),
    );
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let service = Service {
        secrets_key: Arc::from("fixture-key"),
        wallets: pay3flow_wallets::Service {
            pool,
            cfg: Arc::new(cfg),
            secrets: crate::core::crypto::SecretBox::new("fixture-key"),
            jwt: crate::core::jwt::Jwt::new("fixture-jwt"),
            http: reqwest::Client::new(),
        },
        ton_pace: Arc::new(super::chain::ton::TonPacer::new(std::time::Duration::ZERO)),
        near_intents: Some(fixture_intents(&base)),
        telegram: None,
        chat_rate: std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
    };
    let owner = format!("{base}/actors/customer");
    let taker = format!("{base}/actors/customer2");
    let client = service.pool.get().await.unwrap();
    client
        .execute("UPDATE otc_controls SET paused=FALSE", &[])
        .await
        .unwrap();
    for (actor, ever, usdt) in [
        (
            owner.clone(),
            format!("0:{}", "b".repeat(64)),
            format!("0x{}", "b".repeat(40)),
        ),
        (
            taker.clone(),
            format!("0:{}", "d".repeat(64)),
            format!("0x{}", "d".repeat(40)),
        ),
    ] {
        for (chain, address) in [("everscale", ever), ("ethereum", usdt)] {
            client
                .execute(
                    "INSERT INTO otc_wallets VALUES($1,$2,$3,now())",
                    &[&actor, &chain, &address],
                )
                .await
                .unwrap();
        }
    }
    (service, task, owner, taker)
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn solana_proof_commits_avatar_and_preserves_identity_across_restart() {
    use super::wallet::{hex, ChallengeRequest, ProofRequest, WalletProofData};
    use base64::{engine::general_purpose::STANDARD, Engine};
    use ed25519_dalek::{Signer, SigningKey};

    let (service, task, actor, _) = p2p_fixture().await;
    let client = service.pool.get().await.unwrap();
    let session = Uuid::new_v4();
    super::repo::login::insert_plain_session(
        &client,
        &session,
        &actor,
        "fixture",
        &(Utc::now() + Duration::minutes(5)),
    )
    .await
    .unwrap();
    let key = SigningKey::from_bytes(&[7; 32]);
    let public = key.verifying_key().to_bytes();
    let address = bs58::encode(public).into_string();
    let challenge = service
        .challenge(
            session,
            &actor,
            ChallengeRequest {
                chain: "solana".into(),
                address: address.clone(),
            },
        )
        .await
        .unwrap();
    let message = challenge["message"].as_str().unwrap().as_bytes();
    let proof = ProofRequest {
        challenge_id: challenge["id"].as_str().unwrap().parse().unwrap(),
        signature: hex(&key.sign(message).to_bytes()),
        public_key: Some(hex(&public)),
        proof: Some(WalletProofData::Solana {
            signed_message: STANDARD.encode(message),
        }),
    };
    let result = service.prove(session, &actor, proof).await.unwrap();
    assert_eq!(
        result,
        json!({"chain":"solana","address":address,"verified":true})
    );
    assert_eq!(
        super::repo::avatar::avatar_for(&client, "solana", &address)
            .await
            .unwrap(),
        Some(super::avatar::identicon(&address))
    );
    let custom = super::avatar::identicon("custom");
    service.set_avatar(&actor, &custom).await.unwrap();
    let avatars = super::repo::avatar::actor_avatars(&client, &actor)
        .await
        .unwrap();
    assert_eq!(
        avatars.get(&("solana".into(), address.clone())),
        Some(&custom)
    );
    assert!(
        super::repo::avatar::avatar_for(&client, "solana", &address.to_ascii_lowercase())
            .await
            .unwrap()
            .is_none()
    );

    crate::db::apply_schema(&service.pool).await.unwrap();
    let rows = client
        .query(
            "SELECT address FROM otc_login_wallets WHERE actor=$1 AND chain='solana'",
            &[&actor],
        )
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].get::<_, String>(0), address);
    drop(client);
    cleanup(service, task).await;
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn balances_only_query_solana_with_a_verified_solana_owner() {
    use crate::route_engine::NearToken;
    use axum::{routing::post, Json, Router};

    let (mut service, task, actor, _) = p2p_fixture().await;
    let mint = "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB";
    service
        .near_intents
        .as_ref()
        .unwrap()
        .set_supported_tokens(vec![NearToken {
            asset_id: "nep141:sol-usdt.omft.near".into(),
            blockchain: "solana".into(),
            symbol: "USDT".into(),
            decimals: Some(6),
            contract_address: Some(mint.into()),
        }]);
    let (sender, mut calls) = tokio::sync::mpsc::unbounded_channel();
    let app = Router::new().route(
        "/",
        post(move |Json(body): Json<Value>| {
            sender.send(body).unwrap();
            async {
                let account =
                    json!({"data":{"parsed":{"info":{"tokenAmount":{"amount":"1500000"}}}}});
                Json(json!({"result":{"value":[{"account":account}]}}))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let rpc = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    Arc::make_mut(&mut service.cfg)
        .p2p_chain_rpcs
        .insert("solana".into(), vec![endpoint.clone(), endpoint]);

    let before = service.balances(&actor).await;
    assert_eq!(before["balances"][1]["state"], "unverified");
    assert!(calls.try_recv().is_err());

    let client = service.pool.get().await.unwrap();
    let owner = bs58::encode([1; 32]).into_string();
    super::repo::login::verify_wallet(&client, &actor, "solana", &owner)
        .await
        .unwrap();
    let after = service.balances(&actor).await;
    assert_eq!(after["balances"][1]["amount"], "1.5");
    let request = calls.try_recv().unwrap();
    assert_eq!(request["method"], "getTokenAccountsByOwner");
    assert_eq!(request["params"][0], owner);
    assert_eq!(request["params"][1]["mint"], mint);
    client
        .execute(
            "UPDATE otc_wallets SET verified_at=now()-interval '1 year' WHERE actor=$1 AND chain='solana'",
            &[&actor],
        )
        .await
        .unwrap();
    let expired = service.balances(&actor).await;
    assert_eq!(expired["balances"][1]["state"], "unverified");
    assert!(expired["balances"][1]["amount"].is_null());
    assert!(calls.try_recv().is_err());
    drop(client);
    rpc.abort();
    cleanup(service, task).await;
}

fn draft(direction: Direction, usdt_address: &str) -> super::public_offers::PublicOfferDraft {
    super::public_offers::PublicOfferDraft {
        direction,
        stablecoin: super::public_offers::Stablecoin::Usdt,
        ever_amount: "250".into(),
        usdt_amount: "30".into(),
        usdt_address: usdt_address.into(),
        stablecoin_network: "ethereum".into(),
        stablecoin_asset_id: None,
        payment_walletconnect: false,
    }
}

fn acceptance() -> super::p2p::AcceptOfferRequest {
    super::p2p::AcceptOfferRequest::default()
}

async fn published_offer(service: &Service, owner: &str, direction: Direction) -> Uuid {
    let offer = service
        .post_public_offer(
            owner,
            &Uuid::new_v4().to_string(),
            draft(direction, &format!("0x{}", "b".repeat(40))),
        )
        .await
        .unwrap();
    Uuid::parse_str(offer["id"].as_str().unwrap()).unwrap()
}

async fn deal_id(deal: &Value) -> Uuid {
    Uuid::parse_str(deal["id"].as_str().unwrap()).unwrap()
}

async fn offer_state(service: &Service, owner: &str) -> String {
    service.public_offers(Some(owner)).await.unwrap()[0]["state"]
        .as_str()
        .unwrap()
        .to_string()
}

async fn trade_state(service: &Service, id: Uuid) -> String {
    service
        .pool
        .get()
        .await
        .unwrap()
        .query_one("SELECT state FROM otc_p2p_trades WHERE id=$1", &[&id])
        .await
        .unwrap()
        .get::<_, String>(0)
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn solana_receipt_can_only_verify_one_otc_attempt() {
    let (service, task, owner, taker) = p2p_fixture().await;
    let first = service
        .accept_offer(
            &taker,
            published_offer(&service, &owner, Direction::Sell).await,
            "first",
            acceptance(),
        )
        .await
        .unwrap();
    let second = service
        .accept_offer(
            &taker,
            published_offer(&service, &owner, Direction::Sell).await,
            "second",
            acceptance(),
        )
        .await
        .unwrap();
    let a = Uuid::new_v4();
    let b = Uuid::new_v4();
    let client = service.pool.get().await.unwrap();
    let instructions = json!({
        "leg":{"sender":"source","recipient":"recipient","transfer_amount":"1000000"},
        "call":{"mint":"mint"},
    });
    for (attempt, trade) in [(a, deal_id(&first).await), (b, deal_id(&second).await)] {
        client
            .execute(
                "INSERT INTO otc_p2p_attempts(id,trade_id,kind,payer_actor,chain,instructions,idempotency_key)
                 VALUES($1,$2,'payment',$3,'solana',$4,'prepare')",
                &[&attempt, &trade, &taker, &instructions],
            )
            .await
            .unwrap();
    }
    let other = service.pool.get().await.unwrap();
    assert!(
        super::repo::p2p::has_competing_attempt(&other, &a, "solana", &instructions)
            .await
            .unwrap()
    );
    let evidence = json!({
        "identity":bs58::encode([7; 64]).into_string(),
        "raw":{"transfer":{"sender":"source","destination":"first-destination","mint":"mint","amount":"1000000"}}
    });
    let signature = evidence["identity"].as_str().unwrap();
    assert!(matches!(
        service.p2p_solana_expiry(&owner, a, signature, 100).await,
        Err(super::error::Error::NotFound)
    ));
    assert!(matches!(
        service
            .p2p_solana_expiry(&taker, Uuid::new_v4(), signature, 100)
            .await,
        Err(super::error::Error::NotFound)
    ));
    assert!(
        super::repo::p2p::payer_has_solana_attempt(&client, &a, &taker)
            .await
            .unwrap()
    );
    assert!(matches!(
        service
            .p2p_reserve_solana_broadcast(&owner, a, signature, 100)
            .await,
        Err(super::error::Error::NotFound)
    ));
    let another_signature = bs58::encode([8; 64]).into_string();
    let (a_reserved, b_reserved) = tokio::join!(
        super::repo::p2p::reserve_solana_broadcast(&client, &a, signature, 100, None),
        super::repo::p2p::reserve_solana_broadcast(&other, &a, &another_signature, 100, None),
    );
    assert_ne!(a_reserved.unwrap(), b_reserved.unwrap());
    let reserved = super::repo::p2p::solana_broadcast_reservation(&client, &a)
        .await
        .unwrap();
    assert_eq!(reserved.1, Some(100));
    assert!(service
        .p2p_reserve_solana_broadcast(&taker, a, reserved.0.as_deref().unwrap(), 100)
        .await
        .unwrap());
    for attempt in [a, b] {
        assert!(
            super::repo::p2p::submit_attempt(&client, &attempt, signature, None)
                .await
                .unwrap()
        );
    }
    assert!(
        !super::repo::p2p::set_attempt_reference(&other, &a, "stale-discovery")
            .await
            .unwrap()
    );
    assert!(
        !super::repo::p2p::submit_attempt(&other, &a, "stale-submit", None)
            .await
            .unwrap()
    );
    let (first, second) = tokio::join!(
        super::repo::p2p::verify_attempt(&client, &a, &evidence),
        super::repo::p2p::verify_attempt(&other, &b, &evidence),
    );
    let (uncredited, winner, duplicate) = if first.is_ok() {
        (b, first, second)
    } else {
        (a, second, first)
    };
    let (Ok(()), Err(super::error::Error::Database(error))) = (winner, duplicate) else {
        panic!("a duplicate receipt must leave exactly one attempt verified");
    };
    assert_eq!(
        error.as_db_error().unwrap().constraint(),
        Some("otc_solana_evidence_once")
    );
    let mut other_transfer = evidence;
    other_transfer["raw"]["transfer"]["destination"] = json!("second-destination");
    super::repo::p2p::verify_attempt(&client, &uncredited, &other_transfer)
        .await
        .unwrap();
    drop((client, other));
    cleanup(service, task).await;
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL; run cargo test otc::tests -- --include-ignored"]
async fn ever_receipt_migration_preserves_history_and_rejects_reuse() {
    let (service, task, owner, taker) = p2p_fixture().await;
    let deal = service
        .accept_offer(
            &taker,
            published_offer(&service, &owner, Direction::Sell).await,
            "accept",
            acceptance(),
        )
        .await
        .unwrap();
    let client = service.pool.get().await.unwrap();
    let migration = include_str!("../../../core/migrations/otc_p2p_unique_evidence.sql");
    client
        .batch_execute("DROP INDEX otc_ever_evidence_once")
        .await
        .unwrap();
    let trade = deal_id(&deal).await;
    let evidence = json!({"identity":"one-message"});
    let insert = "INSERT INTO otc_p2p_attempts(id,trade_id,kind,payer_actor,chain,instructions,idempotency_key,state,evidence)
                  VALUES($1,$2,'payout',$3,'everscale','{}',$4,'verified',$5)";
    for key in ["historical-a", "historical-b"] {
        client
            .execute(insert, &[&Uuid::new_v4(), &trade, &owner, &key, &evidence])
            .await
            .unwrap();
    }
    for _ in 0..2 {
        client.batch_execute(migration).await.unwrap();
    }
    let counts = client
        .query_one(
            "SELECT count(*), count(*) FILTER (WHERE ever_receipt_historical_duplicate)
         FROM otc_p2p_attempts WHERE trade_id=$1 AND state='verified' AND evidence=$2",
            &[&trade, &evidence],
        )
        .await
        .unwrap();
    assert_eq!((counts.get::<_, i64>(0), counts.get::<_, i64>(1)), (2, 1));
    let duplicate = client
        .execute(
            insert,
            &[&Uuid::new_v4(), &trade, &owner, &"new-attempt", &evidence],
        )
        .await
        .unwrap_err();
    assert_eq!(
        duplicate.as_db_error().unwrap().constraint(),
        Some("otc_ever_evidence_once")
    );
    drop(client);
    cleanup(service, task).await;
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL; run cargo test otc::tests -- --include-ignored"]
async fn p2p_accept_binds_cross_legs_and_replays_the_key() {
    let (service, task, owner, taker) = p2p_fixture().await;
    let offer_id = published_offer(&service, &owner, Direction::Sell).await;
    let deal = service
        .accept_offer(&taker, offer_id, "accept", acceptance())
        .await
        .unwrap();
    assert_eq!(deal["state"], json!("payment_pending"));
    assert_eq!(deal["role"], json!("taker"));
    assert_eq!(deal["counterparty"], json!(owner));
    assert_eq!(
        deal["terms"]["usdt_payer"],
        json!(format!("0x{}", "d".repeat(40)))
    );
    assert_eq!(
        deal["terms"]["ever_payer"],
        json!(format!("0:{}", "b".repeat(64)))
    );
    assert_eq!(
        deal["terms"]["ever_payee"],
        json!(format!("0:{}", "d".repeat(64)))
    );
    assert_eq!(offer_state(&service, &owner).await, "taken");
    // Replaying the acceptance key returns the same deal instead of a second one.
    let replay = service
        .accept_offer(&taker, offer_id, "accept", acceptance())
        .await
        .unwrap();
    assert_eq!(replay["id"], deal["id"]);
    // A fresh key cannot take an offer that is already reserved.
    let error = service
        .accept_offer(&taker, offer_id, "second", acceptance())
        .await
        .expect_err("reserved offer must refuse a second acceptance");
    assert!(
        matches!(&error, super::error::Error::Conflict(message) if message.contains("no longer open")),
        "{error:?}"
    );
    // Publishing a new offer and accepting it as yourself is refused.
    let own = published_offer(&service, &owner, Direction::Sell).await;
    let error = service
        .accept_offer(&owner, own, "self", acceptance())
        .await
        .expect_err("an actor cannot accept their own offer");
    assert!(
        matches!(&error, super::error::Error::Conflict(message) if message.contains("your own offer")),
        "{error:?}"
    );
    cleanup(service, task).await;
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL; run cargo test otc::tests -- --include-ignored"]
async fn p2p_sell_offer_accepts_an_ever_destination_without_a_verified_wallet() {
    let (service, task, owner, taker) = p2p_fixture().await;
    service
        .pool
        .get()
        .await
        .unwrap()
        .execute(
            "DELETE FROM otc_wallets WHERE actor=$1 AND chain='everscale'",
            &[&taker],
        )
        .await
        .unwrap();
    // A malformed destination is refused before a deal is created.
    let mut malformed = acceptance();
    malformed.taker_ever = Some("0:not-a-hash".into());
    let error = service
        .accept_offer(
            &taker,
            published_offer(&service, &owner, Direction::Sell).await,
            "malformed",
            malformed,
        )
        .await
        .expect_err("a malformed EVER destination must be refused");
    assert!(
        matches!(error, super::error::Error::Invalid(_)),
        "{error:?}"
    );
    // Without an EVER wallet or a destination the acceptance still fails.
    let offer_id = published_offer(&service, &owner, Direction::Sell).await;
    let error = service
        .accept_offer(&taker, offer_id, "missing", acceptance())
        .await
        .expect_err("a sell acceptance needs an EVER destination");
    assert!(
        matches!(
            error,
            super::error::Error::VerificationRequired("everscale")
        ),
        "{error:?}"
    );
    // The taker only receives EVER, so a typed address is enough.
    let mut destination = acceptance();
    destination.taker_ever = Some(format!("0:{}", "e".repeat(64)));
    let deal = service
        .accept_offer(&taker, offer_id, "accept", destination)
        .await
        .unwrap();
    assert_eq!(
        deal["terms"]["ever_payee"],
        json!(format!("0:{}", "e".repeat(64)))
    );
    // The stablecoin leg keeps coming from the verified EVM wallet.
    assert_eq!(
        deal["terms"]["usdt_payer"],
        json!(format!("0x{}", "d".repeat(40)))
    );
    cleanup(service, task).await;
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL; run cargo test otc::tests -- --include-ignored"]
async fn p2p_buy_offer_flips_which_side_pays_usdt() {
    let (service, task, owner, taker) = p2p_fixture().await;
    service
        .pool
        .get()
        .await
        .unwrap()
        .execute(
            "DELETE FROM otc_wallets WHERE actor=$1 AND chain='ethereum'",
            &[&taker],
        )
        .await
        .unwrap();
    let offer_id = published_offer(&service, &owner, Direction::Buy).await;
    // The taker of a buy offer names where they receive the stablecoin.
    let mut destination = acceptance();
    destination.stablecoin_network = Some("near".into());
    destination.stablecoin_asset_id = Some("nep141:usdt.tether-token.near".into());
    destination.stablecoin_address = Some("taker.near".into());
    let deal = service
        .accept_offer(&taker, offer_id, "accept", destination)
        .await
        .unwrap();
    let id = deal_id(&deal).await;
    // The offer owner pays USDT from the address in the offer and receives EVER
    // in their own wallet, so the taker becomes the EVER payer.
    assert_eq!(
        deal["terms"]["usdt_payer"],
        json!(format!("0x{}", "b".repeat(40)))
    );
    assert_eq!(deal["terms"]["usdt_payee"], json!("taker.near"));
    assert_eq!(deal["terms"]["stablecoin_network"], json!("near"));
    assert_eq!(
        deal["terms"]["stablecoin_asset_id"],
        json!("nep141:usdt.tether-token.near")
    );
    assert_eq!(deal["terms"]["payer_network"], json!("ethereum"));
    assert_eq!(
        deal["terms"]["payer_asset_id"],
        json!(format!("nep141:eth-{}.omft.near", super::config::USDT))
    );
    assert_eq!(
        deal["terms"]["ever_payer"],
        json!(format!("0:{}", "d".repeat(64)))
    );
    assert_eq!(
        deal["terms"]["ever_payee"],
        json!(format!("0:{}", "b".repeat(64)))
    );
    // The taker is not the booked USDT payer, and cannot deliver EVER before
    // the payment leg is verified.
    let error = service
        .p2p_prepare(&taker, id, "pay", "payment")
        .await
        .expect_err("only the booked payer may sign the payment leg");
    assert!(
        matches!(error, super::error::Error::Unauthorized),
        "{error:?}"
    );
    let error = service
        .p2p_prepare(&taker, id, "deliver", "payout")
        .await
        .expect_err("the EVER leg is not payable yet");
    assert!(
        matches!(error, super::error::Error::Conflict(_)),
        "{error:?}"
    );
    // The owner pays from Ethereum while the taker receives on NEAR. Attach
    // the reserved source wallet as the custody allocator does in production.
    let escrow = format!("0x{}", "f".repeat(40));
    let mut terms = deal["terms"].clone();
    terms["temp_wallet"] = json!({
        "chain": "ethereum",
        "address": escrow,
        "token": super::config::USDT,
    });
    service
        .pool
        .get()
        .await
        .unwrap()
        .execute(
            "UPDATE otc_p2p_trades SET body=$2 WHERE id=$1",
            &[&id, &terms],
        )
        .await
        .unwrap();
    let payment = service
        .p2p_prepare(&owner, id, "pay", "payment")
        .await
        .unwrap();
    let instructions = &payment["attempt"]["instructions"];
    assert_eq!(instructions["leg"]["sender"], deal["terms"]["usdt_payer"]);
    assert_eq!(instructions["leg"]["recipient"], json!(escrow));
    assert_eq!(instructions["call"]["chain_id"], json!(1));
    assert_eq!(instructions["call"]["to"], json!(super::config::USDT));
    // An explicit NEAR destination needs a NEAR address. Older clients that
    // omit the destination still use the taker's verified Ethereum wallet.
    let another = published_offer(&service, &owner, Direction::Buy).await;
    let missing_address = super::p2p::AcceptOfferRequest {
        stablecoin_network: Some("near".into()),
        stablecoin_asset_id: Some("nep141:usdt.tether-token.near".into()),
        ..acceptance()
    };
    let error = service
        .accept_offer(&taker, another, "missing-near-address", missing_address)
        .await
        .expect_err("a NEAR destination needs a NEAR receiving address");
    assert!(
        matches!(&error, super::error::Error::Invalid(message) if message.contains("receiving")),
        "{error:?}"
    );
    assert!(matches!(
        service
            .accept_offer(&taker, another, "default-destination", acceptance())
            .await,
        Err(super::error::Error::VerificationRequired("ethereum"))
    ));
    let taker_eth = format!("0x{}", "d".repeat(40));
    service
        .pool
        .get()
        .await
        .unwrap()
        .execute(
            "INSERT INTO otc_wallets VALUES($1,'ethereum',$2,now())",
            &[&taker, &taker_eth],
        )
        .await
        .unwrap();
    let defaulted = service
        .accept_offer(&taker, another, "default-destination", acceptance())
        .await
        .unwrap();
    assert_eq!(defaulted["terms"]["stablecoin_network"], json!("ethereum"));
    assert_eq!(
        defaulted["terms"]["usdt_payee"],
        json!(format!("0x{}", "d".repeat(40)))
    );
    cleanup(service, task).await;
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL; run cargo test otc::tests -- --include-ignored"]
async fn p2p_buy_offer_can_settle_on_its_booked_near_network_without_an_ethereum_route() {
    let (mut service, task, owner, taker) = p2p_fixture().await;
    let cfg = Arc::make_mut(&mut service.cfg);
    cfg.fee_recipients.insert("near".into(), "fees.near".into());
    cfg.p2p_chain_rpcs.insert(
        "near".into(),
        vec!["http://127.0.0.1:1".into(), "http://127.0.0.1:2".into()],
    );
    let provider = service.near_intents.as_ref().unwrap();
    let near_tokens = provider
        .supported_tokens()
        .await
        .into_iter()
        .filter(|token| token.blockchain == "near")
        .collect();
    provider.set_supported_tokens(near_tokens);
    let asset_id = "nep141:usdt.tether-token.near";
    let offer = service
        .post_public_offer(
            &owner,
            "offer",
            super::public_offers::PublicOfferDraft {
                stablecoin_network: "near".into(),
                stablecoin_asset_id: Some(asset_id.into()),
                ..draft(Direction::Buy, "owner.near")
            },
        )
        .await
        .unwrap();
    let deal = service
        .accept_offer(
            &taker,
            deal_id(&offer).await,
            "accept",
            super::p2p::AcceptOfferRequest {
                stablecoin_network: Some("near".into()),
                stablecoin_asset_id: Some(asset_id.into()),
                stablecoin_address: Some("taker.near".into()),
                ..acceptance()
            },
        )
        .await
        .unwrap();
    assert_eq!(deal["terms"]["payer_network"], "near");
    assert_eq!(deal["terms"]["payer_asset_id"], asset_id);
    assert_eq!(deal["terms"]["usdt_payer"], "owner.near");
    assert_eq!(deal["terms"]["stablecoin_network"], "near");
    assert_eq!(deal["terms"]["usdt_payee"], "taker.near");
    assert_eq!(deal["terms"]["intents_delivery"], Value::Null);
    cleanup(service, task).await;
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL; run cargo test otc::tests -- --include-ignored"]
async fn p2p_prepare_builds_the_payment_handoff_and_blocks_duplicates() {
    let (service, task, owner, taker) = p2p_fixture().await;
    let offer_id = published_offer(&service, &owner, Direction::Sell).await;
    let deal = service
        .accept_offer(&taker, offer_id, "accept", acceptance())
        .await
        .unwrap();
    let id = deal_id(&deal).await;
    let prepared = service
        .p2p_prepare(&taker, id, "pay-1", "payment")
        .await
        .unwrap();
    let instructions = &prepared["attempt"]["instructions"];
    assert_eq!(prepared["attempt"]["state"], json!("prepared"));
    assert_eq!(instructions["leg"]["transfer_amount"], json!("30000000"));
    assert_eq!(instructions["leg"]["chain"], json!("ethereum"));
    assert_eq!(instructions["call"]["chain_id"], json!(1));
    assert_eq!(instructions["call"]["nonce"], json!("0x3"));
    assert_eq!(instructions["call"]["to"], json!(service.cfg.usdt_contract));
    assert_eq!(instructions["checkpoint"], json!({"block": "0x3"}));
    assert!(instructions["submit_path"]
        .as_str()
        .unwrap()
        .starts_with("/p2p/attempts/"));
    // Replaying the key returns the identical handoff, never a second one.
    let replay = service
        .p2p_prepare(&taker, id, "pay-1", "payment")
        .await
        .unwrap();
    assert_eq!(replay["attempt"]["id"], prepared["attempt"]["id"]);
    assert_eq!(&replay["attempt"]["instructions"], instructions);
    // A new key cannot open a second live attempt for the same leg.
    let error = service
        .p2p_prepare(&taker, id, "pay-2", "payment")
        .await
        .expect_err("one unresolved attempt per leg");
    assert!(
        matches!(error, super::error::Error::Conflict(_)),
        "{error:?}"
    );
    // Deals and attempts are visible only to the two parties.
    let stranger = service.cfg.matcher_actor.clone();
    assert!(matches!(
        service.p2p_deal(&stranger, id).await,
        Err(super::error::Error::NotFound)
    ));
    let visible = service.p2p_trades(&taker).await.unwrap();
    assert_eq!(visible["deals"][0]["attempts"].as_array().unwrap().len(), 1);
    cleanup(service, task).await;
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL; run cargo test otc::tests -- --include-ignored"]
async fn a_sell_order_binds_the_connected_wallet_before_preparing_a_custody_deposit() {
    let (mut service, task, owner, taker) = p2p_fixture().await;
    service
        .pool
        .get()
        .await
        .unwrap()
        .execute(
            "DELETE FROM otc_wallets WHERE actor=$1 AND chain='ethereum'",
            &[&taker],
        )
        .await
        .unwrap();
    for (network, sender, escrow, token, another_wallet) in [
        (
            "near",
            "payer.near".to_string(),
            "custody.near".to_string(),
            "usdt.tether-token.near".to_string(),
            "another.near".to_string(),
        ),
        (
            "solana",
            bs58::encode([1; 32]).into_string(),
            bs58::encode([2; 32]).into_string(),
            bs58::encode([3; 32]).into_string(),
            bs58::encode([4; 32]).into_string(),
        ),
        (
            "ton",
            format!("0:{}", "1".repeat(64)),
            format!("0:{}", "2".repeat(64)),
            format!("0:{}", "3".repeat(64)),
            format!("0:{}", "4".repeat(64)),
        ),
    ] {
        Arc::make_mut(&mut service.cfg).p2p_chain_rpcs.insert(
            network.into(),
            vec!["http://127.0.0.1:1".into(), "http://127.0.0.1:2".into()],
        );
        let offer_id = published_offer(&service, &owner, Direction::Sell).await;
        let destination = super::p2p::AcceptOfferRequest {
            payment_source: Some(format!("USDT@{network}")),
            payment_source_asset_id: Some(format!("nep141:{token}")),
            ..acceptance()
        };
        let deal = service
            .accept_offer(&taker, offer_id, network, destination)
            .await
            .unwrap();
        assert_eq!(deal["terms"]["usdt_payer"], Value::Null);
        assert_eq!(deal["terms"]["payer_network"], json!(network));
        let id = deal_id(&deal).await;
        let mut terms = deal["terms"].clone();
        terms["temp_wallet"] = json!({"chain": network, "address": escrow, "token": token});
        service
            .pool
            .get()
            .await
            .unwrap()
            .execute(
                "UPDATE otc_p2p_trades SET body=$2 WHERE id=$1",
                &[&id, &terms],
            )
            .await
            .unwrap();

        let payment = |address: &str| super::p2p::DealPrepareRequest {
            source_address: Some(address.to_string()),
            .."payment".into()
        };
        assert!(matches!(
            service
                .p2p_prepare(&owner, id, "pay", payment(&sender))
                .await,
            Err(super::error::Error::Unauthorized)
        ));
        assert!(service
            .p2p_prepare(&taker, id, "pay", "payment")
            .await
            .is_err());
        let quote = super::p2p::DealPrepareRequest {
            source_address: Some(sender.clone()),
            source_asset: Some(format!("USDT@{network}")),
            .."near-intents".into()
        };
        assert!(matches!(
            service.p2p_prepare(&taker, id, "quote", quote).await,
            Err(super::error::Error::Conflict(message)) if message.contains("booked temporary wallet")
        ));
        let prepared = service
            .p2p_prepare(&taker, id, "pay", payment(&sender))
            .await
            .unwrap();
        let leg = &prepared["attempt"]["instructions"]["leg"];
        assert_eq!(leg["chain"], json!(network));
        assert_eq!(leg["sender"], json!(sender));
        assert_eq!(leg["recipient"], json!(escrow));
        assert_eq!(prepared["terms"]["usdt_payer"], json!(sender));
        assert_eq!(
            service
                .p2p_prepare(&taker, id, "pay", payment(&sender))
                .await
                .unwrap()["attempt"],
            prepared["attempt"],
        );
        assert!(matches!(
            service.p2p_prepare(&taker, id, "another-key", payment(&another_wallet)).await,
            Err(super::error::Error::Conflict(message)) if message.contains("differs from the booked payer")
        ));
    }
    cleanup(service, task).await;
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL; run cargo test otc::tests -- --include-ignored"]
async fn p2p_late_delivery_can_still_prepare_after_the_nominal_deadline() {
    let (service, task, owner, taker) = p2p_fixture().await;
    let offer_id = published_offer(&service, &owner, Direction::Sell).await;
    let deal = service
        .accept_offer(&taker, offer_id, "accept", acceptance())
        .await
        .unwrap();
    let id = deal_id(&deal).await;
    let evidence = Evidence {
        chain: "ethereum".into(),
        identity: format!("0x{}", "e".repeat(64)),
        leg: super::model::Leg {
            chain: "ethereum".into(),
            amount: "30000000".into(),
            transfer_amount: "30000000".into(),
            sender: format!("0x{}", "1".repeat(40)),
            recipient: format!("0x{}", "2".repeat(40)),
        },
        included_at: Utc::now(),
        canonical: true,
        finalized: true,
        successful: true,
        raw: json!({}),
    };
    service
        .credit_p2p(Uuid::new_v4(), id, "payment", &evidence)
        .await
        .unwrap();
    assert_eq!(trade_state(&service, id).await, "delivery_pending");
    let blocked = service
        .p2p_prepare(&owner, id, "deliver-before-fee", "payout")
        .await
        .expect_err("EVER payout must wait for verified fee collection");
    assert!(
        matches!(&blocked, super::error::Error::Conflict(message) if message.contains("service fee")),
        "{blocked:?}"
    );
    // Simulate a trader returning after the advertised EVER delivery window.
    let client = service.pool.get().await.unwrap();
    client
        .execute(
            "UPDATE otc_p2p_trades SET payout_by=now()-interval '1 hour' WHERE id=$1",
            &[&id],
        )
        .await
        .unwrap();
    client
        .execute(
            "UPDATE otc_p2p_fees SET state='collected',collected_at=now() WHERE trade_id=$1",
            &[&id],
        )
        .await
        .unwrap();
    let prepared = service
        .p2p_prepare(&owner, id, "deliver-late", "payout")
        .await
        .unwrap();
    assert_eq!(prepared["attempt"]["state"], json!("prepared"));
    assert_eq!(
        prepared["attempt"]["instructions"]["leg"]["chain"],
        json!("everscale")
    );
    cleanup(service, task).await;
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL; run cargo test otc::tests -- --include-ignored"]
async fn p2p_confirm_records_both_sides_once() {
    let (service, task, owner, taker) = p2p_fixture().await;
    let offer_id = published_offer(&service, &owner, Direction::Sell).await;
    let deal = service
        .accept_offer(&taker, offer_id, "accept", acceptance())
        .await
        .unwrap();
    let id = deal_id(&deal).await;

    let taker_view = service.p2p_confirm(&taker, id).await.unwrap();
    assert_eq!(taker_view["my_confirmed"], json!(true));
    assert_eq!(taker_view["counterparty_confirmed"], json!(false));
    assert_eq!(taker_view["my_leg"], json!("payment"));
    assert_eq!(taker_view["counterparty_leg"], json!("payout"));

    let owner_view = service.p2p_confirm(&owner, id).await.unwrap();
    assert_eq!(owner_view["my_confirmed"], json!(true));
    assert_eq!(owner_view["counterparty_confirmed"], json!(true));
    assert_eq!(owner_view["my_leg"], json!("payout"));
    assert_eq!(owner_view["counterparty_leg"], json!("payment"));

    let replay = service.p2p_confirm(&taker, id).await.unwrap();
    assert_eq!(replay["my_confirmed"], json!(true));
    assert_eq!(replay["counterparty_confirmed"], json!(true));

    let stranger = service.cfg.matcher_actor.clone();
    assert!(matches!(
        service.p2p_confirm(&stranger, id).await,
        Err(super::error::Error::NotFound)
    ));
    cleanup(service, task).await;
}

async fn peer_evm_mock() -> (String, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        let app = axum::Router::new().route(
            "/",
            axum::routing::post(|axum::Json(body): axum::Json<Value>| async move {
                axum::Json(json!({
                    "jsonrpc": "2.0",
                    "id": body["id"],
                    "result": match body["method"].as_str() {
                        Some("eth_chainId") => json!("0xaa36a7"),
                        Some("eth_getBlockByNumber") => json!({"number": "0x10"}),
                        _ => json!("0x10"),
                    }
                }))
            }),
        );
        axum::serve(listener, app).await.unwrap()
    });
    (base, task)
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL; run cargo test otc::tests -- --include-ignored"]
async fn p2p_cancel_and_payment_expiry_return_the_offer_to_the_book() {
    let (service, task, owner, taker) = p2p_fixture().await;
    let offer_id = published_offer(&service, &owner, Direction::Sell).await;
    let deal = service
        .accept_offer(&taker, offer_id, "accept", acceptance())
        .await
        .unwrap();
    let first = deal_id(&deal).await;
    let cancelled = service.p2p_cancel(&taker, first).await.unwrap();
    assert_eq!(cancelled["state"], json!("cancelled"));
    assert_eq!(offer_state(&service, &owner).await, "open");
    // Once the payment handoff exists the deal can no longer be cancelled.
    let again = service
        .accept_offer(&taker, offer_id, "accept-2", acceptance())
        .await
        .unwrap();
    let second = deal_id(&again).await;
    service
        .p2p_prepare(&taker, second, "pay", "payment")
        .await
        .unwrap();
    let error = service
        .p2p_cancel(&taker, second)
        .await
        .expect_err("a prepared payment freezes cancellation");
    assert!(
        matches!(error, super::error::Error::Conflict(_)),
        "{error:?}"
    );
    // An unpaid deal expires and the reserved offer becomes available again.
    service
        .pool
        .get()
        .await
        .unwrap()
        .execute(
            "UPDATE otc_p2p_trades SET pay_by=now()-interval '1 second' WHERE id=$1",
            &[&second],
        )
        .await
        .unwrap();
    service.p2p_tick().await.unwrap();
    assert_eq!(trade_state(&service, second).await, "expired");
    assert_eq!(trade_state(&service, first).await, "cancelled");
    assert_eq!(offer_state(&service, &owner).await, "open");
    cleanup(service, task).await;
}
#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL; run cargo test otc::tests -- --include-ignored"]
async fn p2p_payment_verification_accrues_the_service_fee_once() {
    let (service, task, owner, taker) = p2p_fixture().await;
    let mut offer_draft = draft(Direction::Sell, &format!("0x{}", "b".repeat(40)));
    offer_draft.stablecoin = super::public_offers::Stablecoin::Usdc;
    let offer = service
        .post_public_offer(&owner, &Uuid::new_v4().to_string(), offer_draft)
        .await
        .unwrap();
    let offer_id = Uuid::parse_str(offer["id"].as_str().unwrap()).unwrap();
    let deal = service
        .accept_offer(&taker, offer_id, "accept", acceptance())
        .await
        .unwrap();
    let id = deal_id(&deal).await;
    // The deal freezes the policy, so a later offer edit cannot change it.
    assert_eq!(deal["fee_policy"]["version"], json!("p2p-3pct-usdt-v2"));
    assert_eq!(deal["fee_policy"]["rate"], json!("0.03"));
    assert_eq!(deal["fee_policy"]["basis_units"], json!("30000000"));
    assert_eq!(deal["fee_policy"]["service_fee_units"], json!("900000"));
    assert_eq!(deal["fee_policy"]["connection_fee_units"], json!("0"));
    assert_eq!(deal["fee_policy"]["fee_units"], json!("900000"));
    assert_eq!(deal["fee_policy"]["net_units"], json!("30000000"));
    assert_eq!(deal["fee_policy"]["gross_units"], json!("30900000"));
    assert_eq!(deal["fee_accrued"], json!(false));
    assert_eq!(deal["fee_policy"]["asset"], json!("USDT"));
    assert_eq!(deal["fee_policy"]["payer"], json!("stablecoin_sender"));
    assert_eq!(deal["fee_policy"]["withheld"], json!(true));
    assert_eq!(deal["terms"]["fee_payer_actor"], json!(taker));
    assert_eq!(deal["terms"]["stablecoin"], json!("USDC"));
    assert_eq!(deal["terms"]["usdt_contract"], json!(super::config::USDC));
    let evidence = |chain: &str| Evidence {
        chain: chain.into(),
        identity: format!("0x{}", "e".repeat(64)),
        leg: super::model::Leg {
            chain: chain.into(),
            amount: "1".into(),
            transfer_amount: "1".into(),
            sender: format!("0:{}", "1".repeat(64)),
            recipient: format!("0:{}", "2".repeat(64)),
        },
        included_at: Utc::now(),
        canonical: true,
        finalized: true,
        successful: true,
        raw: json!({}),
    };
    service
        .credit_p2p(Uuid::new_v4(), id, "payment", &evidence("ethereum"))
        .await
        .unwrap();
    assert_eq!(trade_state(&service, id).await, "delivery_pending");
    let delivery = service.p2p_deal(&taker, id).await.unwrap();
    assert_eq!(delivery["deal"]["fee_accrued"], json!(true));
    let fee_client = service.pool.get().await.unwrap();
    let accrued_before_payout: i64 = fee_client
        .query_one(
            "SELECT count(*) FROM otc_p2p_fees WHERE trade_id=$1 AND state='accrued'",
            &[&id],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(accrued_before_payout, 1);
    service
        .credit_p2p(Uuid::new_v4(), id, "payout", &evidence("everscale"))
        .await
        .unwrap();
    assert_eq!(trade_state(&service, id).await, "completed");
    let client = service.pool.get().await.unwrap();
    let row = client
        .query_one(
            "SELECT basis_units::text,fee_units::text,net_units::text,rate::text,version,state,asset,basis_asset,payer_actor FROM otc_p2p_fees WHERE trade_id=$1",
            &[&id],
        )
        .await
        .unwrap();
    assert_eq!(row.get::<_, String>(0), "30000000");
    assert_eq!(row.get::<_, String>(1), "900000");
    assert_eq!(row.get::<_, String>(2), "30000000");
    assert_eq!(row.get::<_, String>(3), "0.03");
    assert_eq!(row.get::<_, String>(4), "p2p-3pct-usdt-v2");
    assert_eq!(row.get::<_, String>(5), "accrued");
    assert_eq!(row.get::<_, String>(6), "USDT");
    assert_eq!(row.get::<_, String>(7), "USDC");
    assert_eq!(row.get::<_, String>(8), taker);
    // Replaying the completing leg is idempotent and never doubles the fee.
    service
        .credit_p2p(Uuid::new_v4(), id, "payout", &evidence("everscale"))
        .await
        .unwrap();
    let count: i64 = client
        .query_one(
            "SELECT count(*) FROM otc_p2p_fees WHERE trade_id=$1",
            &[&id],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(count, 1);
    let visible = service.p2p_deal(&taker, id).await.unwrap();
    assert_eq!(visible["deal"]["fee_accrued"], json!(true));
    assert_eq!(visible["deal"]["fee_policy"], deal["fee_policy"]);
    cleanup(service, task).await;
}
#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL; run cargo test otc::tests -- --include-ignored"]
async fn p2p_publication_rejects_a_testnet_even_when_the_desk_keeps_mainnet() {
    let (service, task, owner, taker) = p2p_fixture().await;
    let testnet_usdt = format!("0x{}", "2c".repeat(20));
    let mut cfg = (*service.cfg).clone();
    cfg.p2p_ethereum_chain_id = Some(5);
    cfg.p2p_usdt_contract = Some(testnet_usdt.clone());
    let mut peer = service;
    peer.cfg = Arc::new(cfg);
    // The desk contour keeps its own network while peers trade elsewhere.
    assert_eq!(peer.cfg.ethereum_chain_id, 1);
    assert_eq!(peer.cfg.usdt_contract, super::config::USDT);
    assert_eq!(peer.cfg.p2p_chain(), 5);
    assert!(!peer.public_offers_available());
    assert!(matches!(
        peer.post_public_offer(
            &owner,
            "testnet-offer",
            draft(Direction::Sell, &format!("0x{}", "b".repeat(40))),
        )
        .await,
        Err(super::error::Error::Disabled)
    ));
    assert!(peer
        .public_offers(None)
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .is_empty());
    let _ = taker;
    cleanup(peer, task).await;
}
#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL; run cargo test otc::tests -- --include-ignored"]
async fn stalled_custody_and_failed_gas_funding_page_the_operator() {
    let (mut service, task, _) = fixture().await;
    let client = service.pool.get().await.unwrap();
    let offer = Uuid::new_v4();
    let trade = Uuid::new_v4();
    let wallet = Uuid::new_v4();
    client
        .batch_execute(&format!(
            "INSERT INTO otc_public_offers(id,actor,seller_ever,body,idempotency_key,state)
             VALUES('{offer}','seller','0:{}','{{}}','custody-offer','taken');
             INSERT INTO otc_p2p_trades(id,offer_id,owner_actor,taker_actor,body,state,idempotency_key,pay_by)
             VALUES('{trade}','{offer}','seller','buyer','{{}}','delivery_pending','custody-trade',now()+interval '1 hour');
             INSERT INTO otc_temp_wallets(id,trade_id,role,chain,address,derivation_index,salt,key_ciphertext)
             VALUES('{wallet}','{trade}','usd','ethereum','0x{}',0,decode(repeat('00',16),'hex'),decode(repeat('01',32),'hex'));
             INSERT INTO otc_temp_settlements(trade_id,wallet_id,state) VALUES('{trade}','{wallet}','stalled');
             INSERT INTO otc_temp_gas(trade_id,role,address,state,attempts)
             VALUES('{trade}','usd','0x{}','failed',10);",
            "a".repeat(64),
            "b".repeat(40),
            "b".repeat(40)
        ))
        .await
        .unwrap();
    service.alert_tick().await.unwrap();
    for key in [
        format!("custody:{trade}"),
        format!("custody-gas:{trade}:usd"),
    ] {
        let incident = client
            .query_one(
                "SELECT severity,trade_id,evidence FROM otc_incidents WHERE incident_key=$1",
                &[&key],
            )
            .await
            .unwrap();
        assert_eq!(incident.get::<_, String>(0), "P1", "{key}");
        assert_eq!(incident.get::<_, Option<Uuid>>(1), None);
        assert_eq!(incident.get::<_, Value>(2)["p2p_trade_id"], json!(trade));
    }
    // A restart after a successful send can clear only the matching envelope.
    // The next operation may need a fresh shortfall after spending that gas.
    use super::repo::temp_wallets as wallets;
    let address = format!("0x{}", "b".repeat(40));
    let sender = format!("0x{}", "d".repeat(40));
    client
        .execute("DELETE FROM otc_temp_gas WHERE trade_id=$1", &[&trade])
        .await
        .unwrap();
    assert!(wallets::claim_gas(&client, &trade, "usd", &address)
        .await
        .unwrap());
    assert!(wallets::set_gas_signed(
        &client,
        &trade,
        "usd",
        "first",
        &[1, 2, 3],
        "ethereum",
        &sender,
    )
    .await
    .unwrap());
    assert!(wallets::pending_treasury_send(&client, "ethereum")
        .await
        .unwrap());
    assert!(!wallets::claim_gas(&client, &trade, "usd", &address)
        .await
        .unwrap());
    wallets::complete_gas(&client, &trade, "usd", "different")
        .await
        .unwrap();
    let stored = wallets::gas_to_reconcile(&client)
        .await
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(stored.trade_id, trade);
    assert_eq!(stored.chain.as_deref(), Some("ethereum"));
    assert_eq!(stored.sender.as_deref(), Some(sender.as_str()));
    assert_eq!(stored.reference.as_deref(), Some("first"));
    assert_eq!(stored.signed.as_deref(), Some(&[1, 2, 3][..]));
    client
        .execute(
            "UPDATE otc_temp_gas SET submitted_at=now()-interval '31 minutes' WHERE trade_id=$1",
            &[&trade],
        )
        .await
        .unwrap();
    assert!(
        wallets::gas_to_reconcile(&client)
            .await
            .unwrap()
            .pop()
            .unwrap()
            .overdue
    );
    assert_eq!(
        super::repo::workers::failed_gas_funding(&client)
            .await
            .unwrap()
            .len(),
        1
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    Arc::make_mut(&mut service.cfg).p2p_ethereum_rpc =
        vec![format!("{endpoint}/first"), format!("{endpoint}/second")];
    let rpc = tokio::spawn(async move {
        let app = axum::Router::new().route(
            "/:node",
            axum::routing::post(|axum::Json(body): axum::Json<Value>| async move {
                let result = match body["method"].as_str().unwrap() {
                    "eth_getTransactionReceipt" => {
                        assert_eq!(body["params"], json!(["first"]));
                        json!({
                            "transactionHash": "first", "blockHash": "block",
                            "blockNumber": "0x10", "status": "0x1",
                        })
                    }
                    "eth_getBlockByNumber" => {
                        assert_eq!(body["params"], json!(["finalized", false]));
                        json!({"number": "0x11"})
                    }
                    _ => panic!("unexpected RPC call {body}"),
                };
                axum::Json(json!({"jsonrpc": "2.0", "id": body["id"], "result": result}))
            }),
        );
        axum::serve(listener, app).await.unwrap();
    });
    service.reconcile_submitted_gas().await.unwrap();
    rpc.abort();
    assert_eq!(
        wallets::gas_funding_state(&client, &trade, "usd")
            .await
            .unwrap()
            .as_deref(),
        Some("pending")
    );
    assert!(wallets::gas_to_reconcile(&client).await.unwrap().is_empty());
    assert!(!wallets::pending_treasury_send(&client, "ethereum")
        .await
        .unwrap());
    assert!(wallets::claim_gas(&client, &trade, "usd", &address)
        .await
        .unwrap());
    assert!(wallets::set_gas_signed(
        &client,
        &trade,
        "usd",
        "second",
        &[4, 5],
        "ethereum",
        &sender,
    )
    .await
    .unwrap());

    // Intents deposits keep their original memo, quote and signature through
    // output retries. The durable delivery step can complete independently.
    wallets::set_state(&client, &trade, "payout_claim", None)
        .await
        .unwrap();
    wallets::set_intents_quote(
        &client,
        &trade,
        "deposit",
        "address",
        Some("memo"),
        "quote",
        "23",
        "20",
        &[7],
    )
    .await
    .unwrap();
    assert!(wallets::claim_intents_payout(&client, &trade)
        .await
        .unwrap());
    wallets::set_intents_payout_reference(&client, &trade, "output", &[8])
        .await
        .unwrap();
    wallets::reset_intents_payout(&client, &trade, "output", "expired")
        .await
        .unwrap();
    let row = wallets::due_settlements(&client)
        .await
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(row.reference.as_deref(), Some("deposit"));
    assert_eq!(row.deposit_reference.as_deref(), Some("deposit"));
    assert_eq!(row.deposit_memo.as_deref(), Some("memo"));
    assert_eq!(row.payout_signed_transaction.as_deref(), Some(&[7][..]));
    assert_eq!(row.output_signed_transaction, None);
    wallets::mark_payout_confirmed(&client, &row).await.unwrap();
    super::repo::p2p::finish_trade(&client, &trade)
        .await
        .unwrap();
    assert_eq!(trade_state(&service, trade).await, "completed");
    let offer_state: String = client
        .query_one("SELECT state FROM otc_public_offers WHERE id=$1", &[&offer])
        .await
        .unwrap()
        .get(0);
    assert_eq!(offer_state, "settled");

    // Resolving the deal stops the page while the terminal rows stay for audit.
    client
        .execute(
            "UPDATE otc_temp_settlements SET state='stalled' WHERE trade_id=$1",
            &[&trade],
        )
        .await
        .unwrap();
    assert!(super::repo::workers::stalled_settlements(&client)
        .await
        .unwrap()
        .is_empty());
    assert!(super::repo::workers::failed_gas_funding(&client)
        .await
        .unwrap()
        .is_empty());
    drop(client);
    cleanup(service, task).await;
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn solana_usdt_to_ton_checks_delivery_before_accept_and_retries_before_signing() {
    use super::repo::temp_wallets as wallets;
    use axum::{
        http::StatusCode,
        routing::{get, post},
        Json, Router,
    };
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    const SOL: &str = "nep141:sol-c800a4bd850783ccb82c2b2c7e84175443606352.omft.near";
    const TON: &str =
        "nep245:v2_1.omni.hot.tg:1117_3tsdfyziyc7EJbP2aULWSKU4toBaAcN4FdTgfm5W1mC4ouR";
    const PAYEE: &str = "EQCDM_QGggZ3qMa_f3lRPk4_qLDnLTqdi6OkMAV2NB9r5TG3";
    let (mut service, task, owner, taker) = p2p_fixture().await;
    let available = Arc::new(AtomicBool::new(false));
    let quoting = available.clone();
    let (sent, mut quotes) = tokio::sync::mpsc::unbounded_channel();
    let broadcast = Arc::new(AtomicBool::new(false));
    let submitted = broadcast.clone();
    let stage = Arc::new(AtomicUsize::new(0));
    let quote_stage = stage.clone();
    let status_stage = stage.clone();
    let (notify, mut notifications) = tokio::sync::mpsc::unbounded_channel();
    let app = Router::new()
        .route(
            "/",
            post(move |Json(body): Json<Value>| {
                let result = match body["method"].as_str().unwrap() {
                    "getSignatureStatuses" => json!({"value":[{"confirmationStatus":"finalized","err":null}]}),
                    "getBalance" => json!({"value": 500_000_000}),
                    "getMinimumBalanceForRentExemption" => json!(2_039_280),
                    "getTokenAccountsByOwner" => {
                        let amount = if submitted.load(Ordering::SeqCst) { "30000" } else { "1146123" };
                        let account = json!({"data":{"parsed":{"info":{"tokenAmount":{"amount":amount}}}}});
                        json!({"value":[{"account":account}]})
                    }
                    "getLatestBlockhash" => json!({"value":{
                        "blockhash":bs58::encode([1;32]).into_string(), "lastValidBlockHeight":100
                    }}),
                    "sendTransaction" => {
                        submitted.store(true, Ordering::SeqCst);
                        json!("submitted")
                    }
                    _ => Value::Null,
                };
                async move { Json(json!({"jsonrpc":"2.0","id":body["id"],"result":result})) }
            }),
        )
        .route(
            "/v0/quote",
            post(move |Json(body): Json<Value>| {
                let phase = quote_stage.load(Ordering::SeqCst);
                let ready = quoting.load(Ordering::SeqCst);
                let dry = body["dry"] == true;
                sent.send(body).unwrap();
                async move {
                    if !ready {
                        return (
                            StatusCode::BAD_REQUEST,
                            Json(json!({"message":"Quoting for this pair is not available"})),
                        );
                    }
                    if phase == 1 {
                        return (StatusCode::TOO_MANY_REQUESTS, Json(json!({})));
                    }
                    let mut quote = json!({"quoteId":"sol-ton", "amountIn":"1116123", "amountOut":"1000000"});
                    if !dry {
                        quote["depositMemo"] = json!("00123");
                        quote["deposit_address"] = json!(bs58::encode([2;32]).into_string());
                    }
                    if phase == 2 {
                        quote["amountIn"] = json!("2000000");
                    }
                    (StatusCode::CREATED, Json(json!({"quote":quote})))
                }
            }),
        )
        .route(
            "/v0/status",
            get(move |axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String,String>>| {
                assert_eq!(params["depositMemo"], "00123");
                let phase = status_stage.load(Ordering::SeqCst);
                async move {
                    match phase {
                        3 => (StatusCode::OK, Json(json!({"status":"PENDING_DEPOSIT"}))),
                        4 => (StatusCode::OK, Json(json!({"status":"PROCESSING"}))),
                        5 => (StatusCode::SERVICE_UNAVAILABLE, Json(json!({}))),
                        _ => (StatusCode::OK, Json(json!({"status":"SUCCESS","swapDetails":{"recipient":PAYEE,"amountOutFormatted":"1"}}))),
                    }
                }
            }),
        )
        .route("/v0/deposit/submit", post(move |Json(body): Json<Value>| {
            notify.send(body).unwrap();
            async { StatusCode::CREATED }
        })
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let rpc = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let provider = crate::route_engine::NearIntentsProvider::new(&endpoint, None).unwrap();
    provider.set_supported_tokens(
        serde_json::from_value(json!([
            {"assetId":SOL, "blockchain":"sol", "symbol":"USDT", "decimals":6,
             "contractAddress":"Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB"},
            {"assetId":TON, "blockchain":"ton", "symbol":"USDT", "decimals":6,
             "contractAddress":"EQCxE6mUtQJKFnGfaROTKOt1lZbDiiX1kCixRv7Nw2Id_sDs"}
        ]))
        .unwrap(),
    );
    service.near_intents = Some(provider);
    let cfg = Arc::make_mut(&mut service.cfg);
    cfg.temp_wallets = true;
    cfg.fee_recipients.insert("ton".into(), PAYEE.into());
    cfg.p2p_chain_rpcs
        .insert("solana".into(), vec![endpoint.clone(), endpoint]);

    let mut offer = draft(Direction::Sell, PAYEE);
    offer.stablecoin_network = "ton".into();
    offer.stablecoin_asset_id = Some(TON.into());
    offer.usdt_amount = "1".into();
    let offer = service
        .post_public_offer(&owner, "sol-ton", offer)
        .await
        .unwrap();
    let id = Uuid::parse_str(offer["id"].as_str().unwrap()).unwrap();
    let source = || super::p2p::AcceptOfferRequest {
        payment_source: Some("USDT@solana".into()),
        payment_source_asset_id: Some(SOL.into()),
        ..acceptance()
    };
    // A drain host can only resume an old order. Recreate the historic
    // database state through the pre-migration booking code below.
    assert!(matches!(
        service.accept_offer(&taker, id, "accept", source()).await,
        Err(super::Error::Conflict(_))
    ));
    let mut db = service.pool.get().await.unwrap();
    let error = service
        .create_legacy_trade(
            db.transaction().await.unwrap(),
            &taker,
            id,
            "accept",
            source(),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(error, super::error::Error::IntentsPairUnavailable),
        "{error:?}"
    );
    assert_eq!(quotes.try_recv().unwrap()["dry"], true);
    assert_eq!(offer_state(&service, &owner).await, "open");

    available.store(true, Ordering::SeqCst);
    let deal = service
        .create_legacy_trade(
            db.transaction().await.unwrap(),
            &taker,
            id,
            "accept",
            source(),
        )
        .await
        .unwrap();
    let trade = deal_id(&deal).await;
    // A 0.116123 route costs more than the service fee. The payer covers
    // both in one deposit, even with no previous balance in the wallet.
    assert_eq!(deal["fee_policy"]["net_units"], "1000000");
    assert_eq!(deal["fee_policy"]["fee_units"], "30000");
    assert_eq!(deal["fee_policy"]["route_cost_units"], "116123");
    assert_eq!(deal["fee_policy"]["gross_units"], "1146123");
    let preview = quotes.try_recv().unwrap();
    assert_eq!(preview["dry"], true);
    assert_eq!(preview["originAsset"], SOL);
    assert_eq!(preview["destinationAsset"], TON);
    assert_eq!(preview["recipient"], PAYEE);
    assert_eq!(preview["amount"], "1000000");
    assert_eq!(preview["swapType"], "EXACT_OUTPUT");

    stage.store(2, Ordering::SeqCst);
    let replay = service
        .accept_offer(&taker, id, "accept", source())
        .await
        .unwrap();
    assert_eq!(replay["fee_policy"], deal["fee_policy"]);
    assert!(quotes.try_recv().is_err());
    let payment = super::p2p::DealPrepareRequest {
        source_address: Some(bs58::encode([3; 32]).into_string()),
        .."payment".into()
    };
    let prepared = service
        .p2p_prepare(&taker, trade, "pay", payment)
        .await
        .unwrap();
    let instructions = &prepared["attempt"]["instructions"];
    assert_eq!(instructions["leg"]["amount"], "1146123");
    assert_eq!(instructions["call"]["amount"], "1146123");
    assert_eq!(instructions["call"]["to"], preview["refundTo"]);

    // Only the platform charge accrues, even though the deposit also
    // covers the cross-network transfer.
    let payment = Evidence {
        chain: "solana".into(),
        identity: bs58::encode([4; 64]).into_string(),
        leg: serde_json::from_value(instructions["leg"].clone()).unwrap(),
        included_at: Utc::now(),
        canonical: true,
        finalized: true,
        successful: true,
        raw: json!({}),
    };
    let attempt = Uuid::parse_str(prepared["attempt"]["id"].as_str().unwrap()).unwrap();
    service
        .credit_p2p(attempt, trade, "payment", &payment)
        .await
        .unwrap();
    let client = service.pool.get().await.unwrap();
    let fee = client
        .query_one(
            "SELECT fee_units::text FROM otc_p2p_fees WHERE trade_id=$1",
            &[&trade],
        )
        .await
        .unwrap();
    assert_eq!(fee.get::<_, String>(0), "30000");

    // Payment has arrived, but the pair closed again while the worker was offline.
    client
        .execute(
            "UPDATE otc_temp_settlements SET state='payout_claim',ever_state='paid',attempts=2,quote_attempts=9
             WHERE trade_id=$1", &[&trade],
        )
        .await
        .unwrap();
    let advance =
        "UPDATE otc_temp_settlements SET updated_at=now()-interval '3 minutes' WHERE trade_id=$1";
    client.execute(advance, &[&trade]).await.unwrap();
    available.store(false, Ordering::SeqCst);
    service.temp_settlement_tick().await.unwrap();
    assert_eq!(
        wallets::settlement_state(&client, &trade)
            .await
            .unwrap()
            .as_deref(),
        Some("awaiting_payment")
    );
    assert!(quotes.try_recv().is_err());
    client.execute(advance, &[&trade]).await.unwrap();
    service.temp_settlement_tick().await.unwrap();
    let refused = quotes.try_recv().unwrap();
    assert_eq!(refused["dry"], false);
    assert_eq!(refused["refundTo"], preview["refundTo"]);
    assert!(wallets::due_settlements(&client).await.unwrap().is_empty());
    assert!(!wallets::claim_awaiting(&client, &trade).await.unwrap());
    assert_eq!(
        super::repo::workers::stalled_settlements(&client)
            .await
            .unwrap(),
        vec![(trade, "intents_pair_unavailable".into())]
    );
    client.execute(advance, &[&trade]).await.unwrap();
    let pending = wallets::due_settlements(&client)
        .await
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(pending.state, "awaiting_payment");
    assert_eq!(pending.attempts, 2);
    assert!(pending.payout_signed_transaction.is_none());
    assert!(!broadcast.load(Ordering::SeqCst));

    available.store(true, Ordering::SeqCst);
    for phase in [1, 2] {
        stage.store(phase, Ordering::SeqCst);
        service.temp_settlement_tick().await.unwrap();
        assert_eq!(quotes.try_recv().unwrap()["dry"], false);
        assert!(wallets::due_settlements(&client).await.unwrap().is_empty());
        assert!(!broadcast.load(Ordering::SeqCst));
        client.execute(advance, &[&trade]).await.unwrap();
        let row = wallets::due_settlements(&client)
            .await
            .unwrap()
            .pop()
            .unwrap();
        assert_eq!(row.attempts, 2);
        assert_eq!(row.state, "awaiting_payment");
        let expected = if phase == 1 {
            "intents_quote_retry"
        } else {
            "intents_quote_over_budget"
        };
        assert_eq!(
            wallets::settlement_phase(&client, &trade)
                .await
                .unwrap()
                .map(|(phase, _)| phase)
                .as_deref(),
            Some(expected)
        );
    }
    stage.store(0, Ordering::SeqCst);
    service.temp_settlement_tick().await.unwrap();
    let fresh = quotes.try_recv().unwrap();
    assert_eq!(fresh["dry"], false);
    for field in [
        "originAsset",
        "destinationAsset",
        "recipient",
        "refundTo",
        "amount",
        "swapType",
    ] {
        assert_eq!(fresh[field], preview[field]);
    }
    // A delayed refusal must never release the signed deposit for a second send.
    wallets::defer_intents_quote(
        &client,
        &trade,
        &super::error::Error::IntentsPairUnavailable,
    )
    .await
    .unwrap();
    let stored = wallets::due_settlements(&client)
        .await
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(stored.state, "intents_submitted");
    assert_eq!(stored.source_units.as_deref(), Some("1116123"));
    assert!(stored.payout_signed_transaction.is_some());
    assert!(broadcast.load(Ordering::SeqCst));
    assert_eq!(stored.deposit_memo.as_deref(), Some("00123"));
    for phase in [3, 4, 5] {
        stage.store(phase, Ordering::SeqCst);
        service.temp_settlement_tick().await.unwrap();
        let current = wallets::due_settlements(&client)
            .await
            .unwrap()
            .pop()
            .unwrap();
        assert_eq!(current.state, "intents_submitted");
        assert_eq!(current.deposit_reference, stored.deposit_reference);
        assert_eq!(
            current.payout_signed_transaction,
            stored.payout_signed_transaction
        );
    }
    let notice = notifications.try_recv().unwrap();
    assert_eq!(notice["txHash"], json!(stored.deposit_reference));
    assert_eq!(notice["depositMemo"], "00123");
    assert!(notifications.try_recv().is_err());
    stage.store(6, Ordering::SeqCst);
    service.temp_settlement_tick().await.unwrap();
    assert_eq!(
        wallets::settlement_state(&client, &trade)
            .await
            .unwrap()
            .as_deref(),
        Some("payout_confirmed")
    );
    service.temp_settlement_tick().await.unwrap();
    assert_eq!(trade_state(&service, trade).await, "completed");
    assert!(quotes.try_recv().is_err());

    // TON is only served during recovery. Neither drain mode nor a new
    // Intents installation may accept a fresh TON deposit.
    let mut ask = funding_request(false, None);
    ask.offer.stablecoin_network = "ton".into();
    ask.offer.stablecoin_asset_id = Some(TON.into());
    ask.offer.usdt_address = PAYEE.into();
    assert!(matches!(
        service.fund_offer(&owner, "fund-sale", ask).await,
        Err(super::Error::Disabled)
    ));
    drop(db);
    drop(client);
    rpc.abort();
    cleanup(service, task).await;
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn ever_forwarding_recovers_without_paying_twice_or_releasing_usd_early() {
    use super::repo::{temp_wallets as wallets, workers};
    use axum::{extract::Path, routing::post, Json, Router};
    use std::sync::atomic::{AtomicUsize, Ordering};

    let (mut service, task, owner, taker) = p2p_fixture().await;
    vault::enable(&mut service);
    let sale = service
        .fund_offer(&owner, "ask", funding_request(false, None))
        .await
        .unwrap();
    deposit(&service, &sale).await;
    let purchase = service
        .fund_offer(&taker, "bid", funding_request(true, None))
        .await
        .unwrap();
    let id = deposit(&service, &purchase).await;
    let db = service.pool.get().await.unwrap();
    let view = super::repo::funding::view(&db, &taker, id).await.unwrap();
    let trade: Uuid = serde_json::from_value(view["trade_id"].clone()).unwrap();
    drop(db);
    let client = service.pool.get().await.unwrap();
    let wallet = client.query_one(
        "SELECT w.address,t.body FROM otc_temp_wallets w JOIN otc_p2p_trades t ON w.trade_id=t.id WHERE w.trade_id=$1 AND w.role='ever'",
        &[&trade]).await.unwrap();
    let address: String = wallet.get(0);
    let body: Value = wallet.get(1);
    let stage = Arc::new(AtomicUsize::new(0));
    let rpc_stage = stage.clone();
    let (sent, mut messages) = tokio::sync::mpsc::unbounded_channel();
    let app = Router::new().route("/:endpoint", post(move |Path(endpoint): Path<String>, Json(request): Json<Value>| {
        let phase = rpc_stage.load(Ordering::SeqCst);
        let query = request["query"].as_str().unwrap();
        let reply = if query.contains("postRequests") {
            sent.send(request["variables"]["requests"][0].clone()).unwrap();
            if endpoint == "a" { json!({"errors":[{"message":"unavailable"}]}) }
            else { json!({"data":{"postRequests":["ok"]}}) }
        } else if query.contains("accounts") {
            let balance = if phase == 0 {0u64} else {251_000_000_000};
            json!({"data":{"accounts":[{"balance":balance,"acc_type":if phase==2 {1} else {0}}]}})
        } else if phase < 3 {
            json!({"data":{"transactions":[]}})
        } else if query.contains("out_messages") {
            let mut messages = json!([]);
            if phase > 3 {
                messages = json!([{"id":"internal","src":address,"dst":body["ever_payee"],"value":body["ever_units"],"bounced":false}]);
            }
            json!({"data":{"transactions":[{"status":3,"aborted":false,"compute":{"success":true},"action":{"success":true},"out_messages":messages}]}})
        } else {
            assert_eq!(request["variables"]["id"], "internal");
            json!({"data":{"transactions":[{"status":if phase == 4 {1} else {3},"balance_delta":"249999999999","account_addr":body["ever_payee"]}]}})
        };
        async move { Json(reply) }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let rpc = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    Arc::make_mut(&mut service.cfg).everscale_graphql =
        vec![format!("{base}/a"), format!("{base}/b")];
    let advance =
        "UPDATE otc_temp_settlements SET updated_at=now()-interval '3 minutes' WHERE trade_id=$1";
    service.vault_tick().await.unwrap();
    service.ever_settlement_tick().await.unwrap();
    assert_eq!(
        workers::stalled_settlements(&client).await.unwrap(),
        vec![(trade, "ever_underfunded".into())]
    );
    let detail = &service.p2p_deal(&owner, trade).await.unwrap()["deal"];
    assert_eq!(detail["settlement_phase"], "ever_underfunded");
    assert_eq!(detail["ever_delivered"], false);
    assert!(detail.get("ever_error").is_none());
    assert_eq!(
        service.p2p_trades(&taker).await.unwrap()["deals"][0]["settlement_phase"],
        "ever_underfunded"
    );
    assert!(messages.try_recv().is_err());
    assert!(wallets::due_ever_payouts(&client).await.unwrap().is_empty());
    stage.store(1, Ordering::SeqCst);
    client.execute(advance, &[&trade]).await.unwrap();
    service.ever_settlement_tick().await.unwrap();
    assert_eq!(
        service.p2p_deal(&owner, trade).await.unwrap()["deal"]["settlement_phase"],
        "ever_submitted"
    );
    let original = messages.try_recv().unwrap();
    assert_eq!(original, messages.try_recv().unwrap());
    client.execute(advance, &[&trade]).await.unwrap();
    service.ever_settlement_tick().await.unwrap();
    for _ in 0..2 {
        let retry = messages.try_recv().unwrap();
        assert_eq!(retry["body"], original["body"]);
        assert_eq!(retry["id"], original["id"]);
    }
    let expire = "UPDATE otc_temp_settlements SET ever_signed_at=now()-interval '15 minutes',updated_at=now()-interval '3 minutes',ever_attempts=12 WHERE trade_id=$1 RETURNING ever_reference";
    let previous: String = client.query_one(expire, &[&trade]).await.unwrap().get(0);
    // Expired on an undeployed, funded wallet. The replacement is stored
    // before failover and a stale worker cannot overwrite it.
    service.ever_settlement_tick().await.unwrap();
    let fresh = messages.try_recv().unwrap();
    assert_ne!(fresh["id"], original["id"]);
    assert_eq!(messages.try_recv().unwrap(), fresh);
    let current: String = client.query_one(expire, &[&trade]).await.unwrap().get(0);
    assert_ne!(current, previous);
    assert!(
        !wallets::resign_ever(&client, &trade, &previous, "stale", b"stale")
            .await
            .unwrap()
    );
    assert_eq!(
        workers::stalled_settlements(&client).await.unwrap(),
        vec![(trade, "ever_delayed".into())]
    );
    // The next missing transaction contradicts an active account. Wait for
    // the actual send and recipient credit without another signature.
    for phase in 2..=5 {
        stage.store(phase, Ordering::SeqCst);
        client.execute(advance, &[&trade]).await.unwrap();
        assert!(wallets::due_settlements(&client).await.unwrap().is_empty());
        service.ever_settlement_tick().await.unwrap();
        assert!(messages.try_recv().is_err());
    }
    assert!(wallets::due_settlements(&client).await.unwrap().is_empty());
    for expected in ["delivery_pending", "completed", "completed"] {
        service.vault_tick().await.unwrap();
        assert_eq!(trade_state(&service, trade).await, expected);
        assert!(messages.try_recv().is_err());
    }
    drop(client);
    rpc.abort();
    cleanup(service, task).await;
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn p2p_poll_rotates_past_bad_rows_and_keeps_funded_intents_open() {
    use axum::{routing::get, Json, Router};
    use std::sync::atomic::{AtomicUsize, Ordering};
    let (mut service, task, owner, taker) = p2p_fixture().await;
    let offer = published_offer(&service, &owner, Direction::Sell).await;
    let deal = service
        .accept_offer(&taker, offer, "accept", acceptance())
        .await
        .unwrap();
    let trade = deal_id(&deal).await;
    let client = service.pool.get().await.unwrap();
    client.batch_execute(&format!(
        "INSERT INTO otc_p2p_attempts(id,trade_id,kind,payer_actor,chain,instructions,idempotency_key,created_at)
         SELECT gen_random_uuid(),'{trade}','payment','buyer','ethereum','{{}}',n::text,now()-interval '1 minute'
         FROM generate_series(1,50) n;
         UPDATE otc_p2p_trades SET pay_by=now()-interval '1 second' WHERE id='{trade}';"
    )).await.unwrap();
    let attempt = Uuid::new_v4();
    let instructions = json!({"minimum_output":"1","deposit_address":"deposit","deposit_memo":"007",
        "recipient":"0xabc","destination_asset":"USDT@ethereum","quote_id":"q",
        "leg":{"sender":"payer","recipient":"payee","chain":"ethereum","amount":"1000000","transfer_amount":"1000000"}});
    super::repo::p2p::insert_attempt(
        &client,
        &attempt,
        &trade,
        "payment",
        &taker,
        "near-intents",
        &instructions,
        "valid",
        None,
    )
    .await
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let stage = Arc::new(AtomicUsize::new(0));
    let rpc_stage = stage.clone();
    let app = Router::new().route(
        "/v0/status",
        get(move || {
            let phase = rpc_stage.load(Ordering::SeqCst);
            async move {
                if phase == 0 {
                    return Json(json!({"status":"PROCESSING"}));
                }
                let recipient = if phase == 1 { "0xdef" } else { "0xABC" };
                Json(
                    json!({"status":"SUCCESS","swapDetails":{"amountOut":"1000000"},
                    "quoteResponse":{"quoteRequest":{"recipient":recipient}}}),
                )
            }
        }),
    );
    let rpc = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    service.near_intents = Some(fixture_intents(&base));
    service.p2p_tick().await.unwrap();
    assert_eq!(trade_state(&service, trade).await, "payment_pending");
    assert_eq!(
        super::repo::p2p::attempt_state(&client, &attempt)
            .await
            .unwrap()
            .as_deref(),
        Some("prepared")
    );
    service.p2p_tick().await.unwrap();
    assert_eq!(
        super::repo::p2p::attempt_state(&client, &attempt)
            .await
            .unwrap()
            .as_deref(),
        Some("confirming")
    );
    client
        .execute(
            "DELETE FROM otc_p2p_attempts WHERE trade_id=$1 AND id<>$2",
            &[&trade, &attempt],
        )
        .await
        .unwrap();
    // A later inconclusive status cannot discard evidence or reopen the offer.
    super::repo::p2p::confirm_polled_attempt(&client, &attempt, &json!({}), None)
        .await
        .unwrap();
    assert_eq!(
        service.p2p_deal(&taker, trade).await.unwrap()["deal"]["settlement_phase"],
        "intents_processing"
    );
    super::repo::p2p::confirm_polled_attempt(
        &client,
        &attempt,
        &json!({}),
        Some("INCOMPLETE_DEPOSIT"),
    )
    .await
    .unwrap();
    assert_eq!(
        service.p2p_deal(&taker, trade).await.unwrap()["deal"]["settlement_phase"],
        "intents_review"
    );
    assert_eq!(
        super::repo::workers::stalled_settlements(&client)
            .await
            .unwrap(),
        vec![(trade, "intents_review".into())]
    );
    assert!(!super::repo::p2p::expire_trade(&client, &trade)
        .await
        .unwrap());
    assert_eq!(offer_state(&service, &owner).await, "taken");
    stage.store(1, Ordering::SeqCst);
    service.p2p_tick().await.unwrap();
    assert_eq!(trade_state(&service, trade).await, "payment_pending");
    assert_eq!(
        service.p2p_deal(&taker, trade).await.unwrap()["deal"]["settlement_phase"],
        "intents_review"
    );
    stage.store(2, Ordering::SeqCst);
    service.p2p_tick().await.unwrap();
    assert_eq!(trade_state(&service, trade).await, "delivery_pending");
    drop(client);
    rpc.abort();
    cleanup(service, task).await;
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn p2p_recovers_a_lost_wallet_reply_despite_an_rpc_outage_at_expiry() {
    use axum::{routing::post, Json, Router};
    use std::sync::atomic::{AtomicUsize, Ordering};

    let (mut service, task, owner, taker) = p2p_fixture().await;
    let offer = published_offer(&service, &owner, Direction::Sell).await;
    let deal = service
        .accept_offer(&taker, offer, "accept", acceptance())
        .await
        .unwrap();
    let trade = deal_id(&deal).await;
    let prepared = service
        .p2p_prepare(&taker, trade, "pay", "payment")
        .await
        .unwrap();
    let instructions = &prepared["attempt"]["instructions"];
    let hash = format!("0x{}", "9".repeat(64));
    let topic = |key: &str| {
        format!(
            "0x{:0>64}",
            instructions["leg"][key]
                .as_str()
                .unwrap()
                .trim_start_matches("0x")
        )
    };
    let transfer = json!({
        "transactionHash":hash,"logIndex":"0x0","address":instructions["call"]["to"],
        "data":instructions["leg"]["amount"],
        "topics":["0xddf252ad1be2c89b69c2b068fc378daa952ba7f163c4a11628f55a4df523b3ef",topic("sender"),topic("recipient")]
    });
    let payment = json!({"hash":hash,"from":instructions["call"]["from"],"to":instructions["call"]["to"],
        "input":instructions["call"]["data"],"nonce":instructions["call"]["nonce"]});
    let stage = Arc::new(AtomicUsize::new(0));
    let rpc_stage = stage.clone();
    let app = Router::new().route(
        "/",
        post(move |Json(body): Json<Value>| {
            let phase = rpc_stage.load(Ordering::SeqCst);
            let result = match body["method"].as_str().unwrap() {
                "eth_getLogs" if phase > 0 => Some(json!([transfer])),
                "eth_getTransactionByHash" => Some(payment.clone()),
                "eth_chainId" => Some(json!("0x1")),
                "eth_getTransactionReceipt" if phase > 1 => Some(json!({
                    "transactionHash":payment["hash"],"blockNumber":"0x4","blockHash":"block",
                    "status":"0x1","logs":[transfer]
                })),
                "eth_getBlockByNumber" => {
                    Some(json!({"number":"0x4","hash":"block","timestamp":1_700_000_000}))
                }
                _ => None,
            };
            async move {
                Json(match result {
                    Some(value) => json!({"result":value}),
                    None => json!({"error":{"message":"reader unavailable"}}),
                })
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let rpc = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    Arc::make_mut(&mut service.cfg).ethereum_rpc = vec![base.clone(), base];
    let client = service.pool.get().await.unwrap();
    client
        .execute(
            "UPDATE otc_p2p_trades SET pay_by=now()-interval '1 second' WHERE id=$1",
            &[&trade],
        )
        .await
        .unwrap();
    client
        .execute(
            "UPDATE otc_p2p_attempts SET created_at=now()-interval '31 minutes' WHERE trade_id=$1",
            &[&trade],
        )
        .await
        .unwrap();
    for phase in 0..=1 {
        stage.store(phase, Ordering::SeqCst);
        service.p2p_tick().await.unwrap();
        assert_eq!(trade_state(&service, trade).await, "payment_pending");
        assert_eq!(offer_state(&service, &owner).await, "taken");
    }
    assert_eq!(
        service.p2p_deal(&owner, trade).await.unwrap()["attempts"][0]["reference"],
        hash
    );
    assert_eq!(
        service.p2p_deal(&owner, trade).await.unwrap()["deal"]["settlement_phase"],
        "settlement_review"
    );
    assert_eq!(
        super::repo::workers::stalled_settlements(&client)
            .await
            .unwrap(),
        vec![(trade, "observer_delayed".into())]
    );
    stage.store(2, Ordering::SeqCst);
    service.p2p_tick().await.unwrap();
    assert_eq!(trade_state(&service, trade).await, "delivery_pending");
    drop(client);
    rpc.abort();
    cleanup(service, task).await;
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn guest_order_sessions_are_isolated_revocable_and_never_verify_wallets() {
    let (mut service, task, _, _) = p2p_fixture().await;
    vault::enable(&mut service);
    let guest = service.guest_session().await.unwrap();
    let token = guest["token"].as_str().unwrap();
    assert_eq!(guest["wallets"], json!([]));
    assert_eq!(guest["guest"], true);
    assert_ne!(
        guest["actor"],
        service.guest_session().await.unwrap()["actor"]
    );
    let (id, actor) = service.order_session(token).await.unwrap();
    assert_eq!(actor, guest["actor"]);
    assert!(service.session(token).await.is_err());
    let db = service.pool.get().await.unwrap();
    super::repo::login::revoke_session(&db, &id).await.unwrap();
    assert!(service.order_session(token).await.is_err());
    task.abort();
}

fn funding_request(buy: bool, target_id: Option<Uuid>) -> super::funding::FundingRequest {
    let (direction, address) = if buy {
        (Direction::Buy, "d")
    } else {
        (Direction::Sell, "b")
    };
    super::funding::FundingRequest {
        destination_key: None,
        qr: None,
        target_id,
        offer: draft(direction, &format!("0x{}", address.repeat(40))),
    }
}

fn deposit_proof(order: &Value) -> (Uuid, Uuid, Evidence) {
    let leg: super::model::Leg =
        serde_json::from_value(order["attempt"]["instructions"]["leg"].clone()).unwrap();
    (
        serde_json::from_value(order["attempt"]["id"].clone()).unwrap(),
        serde_json::from_value(order["id"].clone()).unwrap(),
        Evidence {
            chain: leg.chain.clone(),
            identity: leg.recipient.replace(':', ""),
            leg,
            included_at: Utc::now(),
            canonical: true,
            finalized: true,
            successful: true,
            raw: json!({}),
        },
    )
}

async fn deposit(service: &Service, order: &Value) -> Uuid {
    let (attempt, id, proof) = deposit_proof(order);
    service
        .credit_funding(attempt, id, &proof, None)
        .await
        .unwrap();
    id
}

fn qr_signature(order: &Value, address: &str) -> String {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use ed25519_dalek::Signer;
    let id = order["id"].as_str().unwrap();
    let deposit = order["attempt"]["instructions"]["leg"]["recipient"]
        .as_str()
        .unwrap();
    let message = format!("pay3flow/otc/v3\n{id}\n{deposit}\n{address}");
    STANDARD.encode(
        ed25519_dalek::SigningKey::from_bytes(&[7; 32])
            .sign(message.as_bytes())
            .to_bytes(),
    )
}

fn qr_request(buy: bool) -> super::funding::FundingRequest {
    let mut request = funding_request(buy, None);
    use base64::{engine::general_purpose::STANDARD, Engine};
    request.destination_key = Some(
        STANDARD.encode(
            ed25519_dalek::SigningKey::from_bytes(&[7; 32])
                .verifying_key()
                .to_bytes(),
        ),
    );
    request.qr = Some(super::funding::QrFunding {
        deposit: true,
        ever_address: String::new(),
    });
    request.offer.usdt_address.clear();
    request
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn only_the_proven_deposit_sender_recovers_a_guests_published_order() {
    let (mut service, task, sender, receiver) = p2p_fixture().await;
    vault::enable(&mut service);
    let db = service.pool.get().await.unwrap();
    let ever = format!("0:{}", "b".repeat(64));
    let stable = format!("0x{}", "d".repeat(40));
    let guest = "guest:lost-tab";
    let mut request = qr_request(false);
    request.offer.usdt_address = stable.clone();
    let order = service.fund_offer(guest, "sale", request).await.unwrap();
    let (attempt, id, mut proof) = deposit_proof(&order);
    proof.leg.sender = ever.clone();
    super::login::attach_wallet(&db, &receiver, "ethereum", &stable)
        .await
        .unwrap();
    service
        .credit_funding(attempt, id, &proof, Some(&"a".repeat(64)))
        .await
        .unwrap();
    // A payout address and an unrelated account cannot recover a guest order.
    for actor in [&receiver, &sender] {
        assert_eq!(service.public_offers(Some(actor)).await.unwrap(), json!([]));
        assert!(super::repo::funding::view(&db, actor, id).await.is_err());
        assert!(service.cancel_public_offer(actor, id).await.is_err());
    }
    super::login::attach_wallet(&db, &sender, "everscale", &ever)
        .await
        .unwrap();
    let mut other = qr_request(false);
    other.offer.usdt_address = stable;
    let other = service.fund_offer(guest, "other", other).await.unwrap();
    let (attempt, other_id, mut proof) = deposit_proof(&other);
    proof.leg.sender = format!("0:{}", "c".repeat(64));
    service
        .credit_funding(attempt, other_id, &proof, Some(&"b".repeat(64)))
        .await
        .unwrap();
    let mine = service.public_offers(Some(&sender)).await.unwrap();
    assert_eq!(mine.as_array().unwrap().len(), 1);
    assert_eq!(mine[0]["id"], order["id"]);
    assert!(service
        .cancel_public_offer(&sender, other_id)
        .await
        .is_err());
    service.cancel_public_offer(&sender, id).await.unwrap();
    assert!(service.cancel_public_offer(guest, id).await.is_err());
    assert_eq!(
        super::repo::funding::view(&db, &sender, id).await.unwrap()["state"],
        "refunding"
    );
    assert_eq!(
        service.public_offers(Some(&sender)).await.unwrap()[0]["state"],
        "cancelled"
    );
    task.abort();
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn qr_deposit_requires_finality_an_immutable_destination_and_both_aml_scores() {
    use super::funding::FundingAddress;
    let (mut service, task, owner, _) = p2p_fixture().await;
    vault::enable(&mut service);
    let db = service.pool.get().await.unwrap();
    let actor = "guest:external";
    assert!(service
        .fund_offer(actor, "legacy", funding_request(false, None))
        .await
        .is_err());
    let sell = service
        .fund_offer(actor, "sale", qr_request(false))
        .await
        .unwrap();
    assert_eq!(sell["destination_pending"], true);
    assert_eq!(sell["attempt"]["instructions"]["qr_deposit"], true);
    let (attempt, id, mut proof) = deposit_proof(&sell);
    let hash = "a".repeat(64);
    assert!(service.p2p_submit(actor, attempt, &hash).await.is_err());
    let ever = format!("0:{}", "a".repeat(64));
    let stable = format!("0x{}", "e".repeat(40));
    proof.leg.sender = ever.clone();
    proof.leg.amount = "1".into();
    assert!(service
        .credit_funding(attempt, id, &proof, Some(&hash))
        .await
        .is_err());
    assert_eq!(
        service
            .fund_offer(actor, "sale", qr_request(false))
            .await
            .unwrap(),
        sell
    );
    proof.leg.amount = sell["attempt"]["instructions"]["leg"]["amount"]
        .as_str()
        .unwrap()
        .into();
    service
        .credit_funding(attempt, id, &proof, Some(&hash))
        .await
        .unwrap();
    assert_eq!(service.public_offers(None).await.unwrap(), json!([]));
    let address = |network: &str, address: &str| FundingAddress {
        signature: Some(qr_signature(&sell, address)),
        network: network.into(),
        address: address.into(),
    };
    for (account, network, value) in [
        (&owner[..], "ethereum", &stable[..]),
        (actor, "base", &stable),
        (actor, "ethereum", &ever),
        (actor, "everscale", &ever),
        (
            actor,
            "ethereum",
            "0x0000000000000000000000000000000000000000",
        ),
    ] {
        assert!(service
            .funding_address(account, id, address(network, value))
            .await
            .is_err());
    }
    let saved = service
        .funding_address(actor, id, address("ethereum", &stable))
        .await
        .unwrap();
    assert_eq!(saved["state"], "confirming");
    assert_eq!(saved["destination_pending"], false);
    assert_eq!(saved["attempt"]["instructions"]["leg"]["sender"], ever);
    assert!(service
        .funding_address(
            actor,
            id,
            address("ethereum", &format!("0x{}", "c".repeat(40)))
        )
        .await
        .is_err());
    service
        .credit_funding(attempt, id, &proof, None)
        .await
        .unwrap();
    let book = service.public_offers(None).await.unwrap();
    assert_eq!(book[0]["seller_ever"], ever);
    assert_eq!(book[0]["terms"]["usdt_address"], stable);
    assert!(book[0]["terms"].get("qr").is_none());
    assert_eq!(book[0]["ever_aml_score"], 0);
    assert_eq!(book[0]["stablecoin_aml_score"], 0);
    assert_eq!(
        db.query(
            "SELECT * FROM otc_wallet_aml WHERE address IN ($1,$2)",
            &[&stable, &ever]
        )
        .await
        .unwrap()
        .len(),
        2
    );
    assert!(service.wallet(actor, "everscale").await.is_err());

    let mut buy = qr_request(true);
    buy.offer.usdt_address = format!("0x{}", "9".repeat(40));
    buy.target_id = Some(id);
    let buyer = "guest:buyer";
    let order = service.fund_offer(buyer, "bid", buy).await.unwrap();
    let (attempt, id, mut payment) = deposit_proof(&order);
    let destination = format!("0:{}", "f".repeat(64));
    service
        .funding_address(
            buyer,
            id,
            FundingAddress {
                signature: Some(qr_signature(&order, &destination)),
                ..address("everscale", &destination)
            },
        )
        .await
        .unwrap();
    payment.leg.sender = format!("0x{}", "9".repeat(40));
    service
        .credit_funding(attempt, id, &payment, Some(&format!("0x{hash}")))
        .await
        .unwrap();
    let trade: Value = db
        .query_one(
            "SELECT body FROM otc_p2p_trades WHERE mirror_offer_id=$1",
            &[&id],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(trade["ever_payee"], destination);
    assert_eq!(trade["usdt_payee"], stable);
    assert_eq!(trade["usdt_payer"], payment.leg.sender);
    assert_eq!(trade["ever_payer"], ever);
    // The matched bid is recoverable through the stablecoin sender only.
    super::login::attach_wallet(&db, &owner, "ethereum", &payment.leg.sender)
        .await
        .unwrap();
    let recovered = service.public_offers(Some(&owner)).await.unwrap();
    assert_eq!(recovered.as_array().unwrap().len(), 1);
    assert_eq!(recovered[0]["id"], order["id"]);
    assert_eq!(recovered[0]["state"], "taken");
    assert!(service.cancel_public_offer(&owner, id).await.is_err());
    task.abort();
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn qr_expiry_without_a_destination_refunds_the_observed_sender() {
    let (mut service, task, _, _) = p2p_fixture().await;
    vault::enable(&mut service);
    let db = service.pool.get().await.unwrap();
    let order = service
        .fund_offer("guest:test", "expiry", qr_request(false))
        .await
        .unwrap();
    let (attempt, id, mut proof) = deposit_proof(&order);
    proof.leg.sender = format!("0:{}", "a".repeat(64));
    db.execute(
        "UPDATE otc_offer_funding SET expires_at=now() WHERE id=$1",
        &[&id],
    )
    .await
    .unwrap();
    service
        .credit_funding(attempt, id, &proof, Some(&"a".repeat(64)))
        .await
        .unwrap();
    let refund: Value = db
        .query_one("SELECT body FROM otc_p2p_trades WHERE offer_id=$1", &[&id])
        .await
        .unwrap()
        .get(0);
    assert_eq!(refund["ever_payee"], proof.leg.sender);
    assert_eq!(refund["offer_refund"], "ever");
    assert_eq!(service.public_offers(None).await.unwrap(), json!([]));
    task.abort();
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn background_publication_and_selected_mirror_are_atomic() {
    use super::repo::{funding, p2p, temp_wallets};
    let (mut service, task, owner, taker) = p2p_fixture().await;
    vault::enable(&mut service);
    let db = service.pool.get().await.unwrap();
    let sell = service
        .fund_offer(&owner, "first", funding_request(false, None))
        .await
        .unwrap();
    let (attempt, first, mut proof) = deposit_proof(&sell);
    assert_eq!(sell["state"], "prepared");
    assert_eq!(
        sell,
        service
            .fund_offer(&owner, "first", funding_request(false, None))
            .await
            .unwrap()
    );
    assert!(funding::view(&db, &taker, first).await.is_err());
    assert!(matches!(
        service
            .post_public_offer(&owner, "first", funding_request(false, None).offer)
            .await,
        Err(super::Error::Conflict(_))
    ));
    assert_eq!(sell["attempt"]["instructions"]["call"]["bounce"], false);
    let hash = "1".repeat(64);
    assert!(service.p2p_submit(&taker, attempt, &hash).await.is_err());
    service.p2p_submit(&owner, attempt, &hash).await.unwrap();
    let (_, poll) = p2p::attempts_to_poll(&db).await.unwrap();
    assert_eq!(poll.len(), 1);
    assert_eq!(poll[0].1, first);
    proof.finalized = false;
    assert!(service
        .credit_funding(attempt, first, &proof, None)
        .await
        .is_err());
    assert!(db
        .query("SELECT id FROM otc_public_offers", &[])
        .await
        .unwrap()
        .is_empty());
    deposit(&service, &sell).await;
    deposit(&service, &sell).await;
    assert_eq!(
        funding::view(&db, &owner, first).await.unwrap()["state"],
        "open"
    );
    assert!(service
        .accept_offer(&taker, first, "live", acceptance())
        .await
        .is_err());
    let second = deposit(
        &service,
        &service
            .fund_offer(&owner, "second", funding_request(false, None))
            .await
            .unwrap(),
    )
    .await;
    let mut wrong = funding_request(true, Some(second));
    wrong.offer.ever_amount = "249".into();
    assert!(service.fund_offer(&taker, "wrong", wrong).await.is_err());
    let buy = service
        .fund_offer(&taker, "buy", funding_request(true, Some(second)))
        .await
        .unwrap();
    let bid = deposit(&service, &buy).await;
    let selected = funding::view(&db, &owner, second).await.unwrap();
    assert_eq!(selected["state"], "taken");
    assert_eq!(
        selected["trade_id"],
        funding::view(&db, &taker, bid).await.unwrap()["trade_id"]
    );
    assert_eq!(
        funding::view(&db, &owner, first).await.unwrap()["state"],
        "open"
    );
    assert!(buy["attempt"]["instructions"]["temp_wallet_id"].is_null());
    assert_eq!(buy["attempt"]["instructions"]["leg"]["amount"], "30900000");
    assert!(db
        .query("SELECT id FROM otc_temp_wallets WHERE role<>'ever'", &[])
        .await
        .unwrap()
        .is_empty());
    assert!(temp_wallets::due_ever_payouts(&db)
        .await
        .unwrap()
        .is_empty());
    service.vault_tick().await.unwrap();
    let payouts = temp_wallets::due_ever_payouts(&db).await.unwrap();
    assert_eq!(payouts.len(), 1);
    assert_eq!(
        payouts[0].body["ever_payee"],
        format!("0:{}", "d".repeat(64))
    );
    assert_eq!(
        payouts[0].body["usdt_payee"],
        format!("0x{}", "b".repeat(40))
    );
    assert_eq!(
        db.query("SELECT id FROM otc_p2p_fees", &[])
            .await
            .unwrap()
            .len(),
        1
    );
    temp_wallets::set_ever_state(&db, &payouts[0].trade_id, "paid", Some("proof"), None)
        .await
        .unwrap();
    for expected in ["accrued", "collected", "collected"] {
        service.vault_tick().await.unwrap();
        let fee: String = db
            .query_one("SELECT state FROM otc_p2p_fees", &[])
            .await
            .unwrap()
            .get(0);
        assert_eq!(fee, expected);
    }
    for (actor, id) in [(&owner, second), (&taker, bid)] {
        assert_eq!(
            funding::view(&db, actor, id).await.unwrap()["state"],
            "settled"
        );
    }
    let pending = service
        .fund_offer(&taker, "pending", funding_request(true, Some(first)))
        .await
        .unwrap();
    let third = deposit(
        &service,
        &service
            .fund_offer(&owner, "third", funding_request(false, None))
            .await
            .unwrap(),
    )
    .await;
    service.cancel_public_offer(&owner, first).await.unwrap();
    let lost = deposit(&service, &pending).await;
    assert_eq!(
        funding::view(&db, &taker, lost).await.unwrap()["state"],
        "refunding"
    );
    assert_eq!(
        funding::view(&db, &owner, third).await.unwrap()["state"],
        "open"
    );
    let refunds = temp_wallets::due_ever_payouts(&db).await.unwrap();
    assert_eq!(refunds.len(), 1);
    assert!(temp_wallets::refundable_settlements(&db)
        .await
        .unwrap()
        .is_empty());
    for state in ["refunding", "refunded", "refunded"] {
        service.vault_tick().await.unwrap();
        assert_eq!(
            funding::view(&db, &taker, lost).await.unwrap()["state"],
            state
        );
    }
    assert_eq!(
        refunds[0].body["ever_payee"],
        format!("0:{}", "b".repeat(64))
    );
    drop(db);
    cleanup(service, task).await;
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn background_matching_in_either_order_and_concurrently() {
    let (mut service, task, owner, taker) = p2p_fixture().await;
    vault::enable(&mut service);
    let db = service.pool.get().await.unwrap();
    for i in 0..3 {
        let buy = service
            .fund_offer(&taker, &format!("bid-{i}"), funding_request(true, None))
            .await
            .unwrap();
        let sell = service
            .fund_offer(&owner, &format!("ask-{i}"), funding_request(false, None))
            .await
            .unwrap();
        let (bid, ask) = match i {
            0 => (
                deposit(&service, &buy).await,
                deposit(&service, &sell).await,
            ),
            1 => {
                let ask = deposit(&service, &sell).await;
                (deposit(&service, &buy).await, ask)
            }
            _ => tokio::join!(deposit(&service, &buy), deposit(&service, &sell)),
        };
        let b = super::repo::funding::view(&db, &taker, bid).await.unwrap();
        let s = super::repo::funding::view(&db, &owner, ask).await.unwrap();
        assert_eq!(s["state"], "taken");
        assert_eq!(b["state"], "taken");
        assert_eq!(b["trade_id"], s["trade_id"]);
    }
    drop(db);
    cleanup(service, task).await;
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn background_expiry_returns_both_late_and_unmatched_deposits_once() {
    use super::repo::{funding, temp_wallets};
    let (mut service, task, owner, taker) = p2p_fixture().await;
    vault::enable(&mut service);
    let mut db = service.pool.get().await.unwrap();
    let ask = service
        .fund_offer(&owner, "ask", funding_request(false, None))
        .await
        .unwrap();
    let sale = deposit(&service, &ask).await;
    let buy = service
        .fund_offer(&taker, "late", funding_request(true, None))
        .await
        .unwrap();
    db.batch_execute("UPDATE otc_offer_funding SET expires_at=now()-interval '1 minute'")
        .await
        .unwrap();
    let bid = deposit(&service, &buy).await;
    assert_eq!(
        funding::view(&db, &taker, bid).await.unwrap()["state"],
        "refunding"
    );
    assert_eq!(
        funding::view(&db, &owner, sale).await.unwrap()["state"],
        "open"
    );
    db.batch_execute("UPDATE otc_public_offers SET expires_at=now()-interval '1 minute'")
        .await
        .unwrap();
    for _ in 0..2 {
        let tx = db.transaction().await.unwrap();
        funding::expire(&tx).await.unwrap();
        tx.commit().await.unwrap();
    }
    assert!(service
        .public_offers(None)
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .is_empty());
    let refunds = temp_wallets::due_ever_payouts(&db).await.unwrap();
    assert_eq!(refunds.len(), 1);
    assert!(temp_wallets::refundable_settlements(&db)
        .await
        .unwrap()
        .is_empty());
    for state in ["refunding", "refunded", "refunded"] {
        service.vault_tick().await.unwrap();
        assert_eq!(
            funding::view(&db, &taker, bid).await.unwrap()["state"],
            state
        );
    }
    assert!(db
        .query("SELECT id FROM otc_p2p_fees", &[])
        .await
        .unwrap()
        .is_empty());
    temp_wallets::set_ever_state(&db, &refunds[0].trade_id, "paid", None, None)
        .await
        .unwrap();
    assert_eq!(
        funding::view(&db, &owner, sale).await.unwrap()["state"],
        "refunded"
    );
    assert!(temp_wallets::due_ever_payouts(&db)
        .await
        .unwrap()
        .is_empty());
    drop(db);
    cleanup(service, task).await;
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn background_worker_finds_and_finalizes_ever_without_a_browser_reference() {
    check_background_ever(false, false).await;
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn qr_worker_discovers_ever_sender_only_after_finality() {
    check_background_ever(true, false).await;
}

#[tokio::test]
#[ignore = "requires OTC_TEST_DATABASE_URL"]
async fn short_qr_ever_refunds_only_the_final_credit_less_gas() {
    check_background_ever(true, true).await;
}

async fn check_background_ever(external: bool, short: bool) {
    use super::repo::funding;
    use axum::{routing::post, Json, Router};
    use std::sync::atomic::{AtomicBool, Ordering};

    let (mut service, task, owner, _) = p2p_fixture().await;
    vault::enable(&mut service);
    let mut request = funding_request(false, None);
    if external {
        request.qr = qr_request(false).qr;
    }
    let sale = service
        .fund_offer(&owner, "offline", request)
        .await
        .unwrap();
    let (_, id, proof) = deposit_proof(&sale);
    let finalized = Arc::new(AtomicBool::new(false));
    let observed = finalized.clone();
    let mut leg = proof.leg;
    if external {
        assert!(leg.sender.is_empty());
        leg.sender = format!("0:{}", "7".repeat(64));
    }
    if short {
        leg.amount = "1000000000".into();
        leg.transfer_amount = "1001000000".into();
    }
    let sender = leg.sender.clone();
    let at = Utc::now().timestamp() + 2;
    let app = Router::new().route(
        "/:reader",
        post(move |Json(body): Json<Value>| {
            let vars = &body["variables"];
            let hash = "3".repeat(64);
            assert!(
                vars["id"] == hash
                    || (vars["address"] == leg.recipient
                        && vars["after"].as_i64().unwrap_or(0) <= at)
            );
            let reply = json!({"data":{"transactions":[{
                "id":hash,"now":at,"status":if observed.load(Ordering::SeqCst) {3} else {1},
                "aborted":true,"compute":{"skipped_reason":0},"account_addr":leg.recipient,
                "balance_delta":leg.amount,"in_message":{"id":"deposit","src":leg.sender,
                "dst":leg.recipient,"value":leg.transfer_amount,"bounced":false}
            }]}});
            async move { Json(reply) }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let rpc = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    Arc::make_mut(&mut service.cfg).everscale_graphql =
        vec![format!("{base}/a"), format!("{base}/b")];

    let db = service.pool.get().await.unwrap();
    if short {
        db.execute(
            "UPDATE otc_offer_funding SET expires_at=now()-interval '1 minute' WHERE id=$1",
            &[&id],
        )
        .await
        .unwrap();
        finalized.store(true, Ordering::SeqCst);
        service.p2p_tick().await.unwrap();
        let body: Value = db
            .query_one("SELECT body FROM otc_p2p_trades WHERE offer_id=$1", &[&id])
            .await
            .unwrap()
            .get(0);
        assert_eq!(body["offer_refund"], "ever");
        assert_eq!(body["ever_payee"], sender);
        assert_eq!(body["ever_units"], "998000000");
        rpc.abort();
        drop(db);
        cleanup(service, task).await;
        return;
    }
    service.p2p_tick().await.unwrap();
    let seen = funding::view(&db, &owner, id).await.unwrap();
    if external {
        assert!(seen["attempt"]["reference"].is_null());
        assert_eq!(seen["attempt"]["instructions"]["leg"]["sender"], "");
    } else {
        assert_eq!(seen["attempt"]["reference"], "3".repeat(64));
    }
    assert_eq!(seen["state"], "confirming");
    assert!(db
        .query("SELECT id FROM otc_public_offers", &[])
        .await
        .unwrap()
        .is_empty());
    finalized.store(true, Ordering::SeqCst);
    service.p2p_tick().await.unwrap();
    let published = funding::view(&db, &owner, id).await.unwrap();
    assert_eq!(published["state"], "open");
    assert_eq!(published["attempt"]["reference"], "3".repeat(64));
    assert_eq!(
        published["attempt"]["instructions"]["leg"]["sender"],
        sender
    );
    rpc.abort();
    drop(db);
    cleanup(service, task).await;
}
