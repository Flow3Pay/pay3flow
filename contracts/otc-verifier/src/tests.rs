use super::*;
use ed25519_dalek::{Signer, SigningKey};
use futures::executor::block_on;
use std::{cell::RefCell, collections::VecDeque};

fn config() -> Config {
    Config {
        direct: "direct.near".into(),
        swap: "swap.near".into(),
        access_sha256: String::new(),
        rpcs: ["everscale", "near", "solana", "ethereum"]
            .into_iter()
            .map(|n| (n.into(), ["a".into(), "b".into()]))
            .collect(),
    }
}
fn order(buy: bool) -> Registration {
    Registration {
        id: if buy {
            "deposit.near".into()
        } else {
            "wallet".into()
        },
        order: if buy { "buyer".into() } else { "seller".into() },
        target: None,
        buy,
        vault: "direct.near".into(),
        network: "near".into(),
        symbol: "USDT".into(),
        net: "5000000".into(),
        ever: "6000000".into(),
        gross: if buy {
            "5150000".into()
        } else {
            "7000000".into()
        },
        budget: "5000000".into(),
        output: "5000000".into(),
        payer: if buy {
            "alice.near".into()
        } else {
            "alice".into()
        },
        payee: if buy { "bob".into() } else { "bob.near".into() },
        key: None,
    }
}
fn terms() -> Value {
    json!({"network":"near","symbol":"USDT","payer":"alice.near","deposit":"hash","net":"5000000","ever":"6000000",
        "ever_payee":"bob","budget":"5000000","mirror":{"network":"near","payee":"bob.near","payer":"alice",
        "wallet":"wallet","deposit":"c".repeat(64),"net":"5000000","ever":"6000000","output":"5000000"}})
}
fn registry() -> Registry {
    let mut db = Registry::default();
    for buy in [true, false] {
        db.register(&config(), order(buy), 100).unwrap();
    }
    db
}
#[test]
fn matcher_cannot_redirect_rebind_or_recycle_an_order() {
    let mut db = registry();
    let id = "deposit.near";
    assert!(db.register(&config(), order(true), 99).is_err());
    for path in [
        "/payer",
        "/net",
        "/ever_payee",
        "/mirror/payee",
        "/mirror/wallet",
        "/mirror/output",
    ] {
        let mut v = terms();
        *v.pointer_mut(path).unwrap() = json!("other");
        assert!(db.pair(id, &v).is_err(), "{path}");
    }
    let mut extra = order(true);
    extra.id = "second.near".into();
    extra.order = "second".into();
    db.register(&config(), extra, 101).unwrap();
    let mut selected = order(true);
    selected.id = "third.near".into();
    selected.order = "third".into();
    selected.target = Some("different seller".into());
    db.register(&config(), selected, 101).unwrap();
    assert!(db.pair("third.near", &terms()).is_err());
    db.commit(id, &terms()).unwrap();
    db.commit(id, &terms()).unwrap();
    assert!(db.commit("second.near", &terms()).is_err());
    let mut refund = terms();
    refund["mirror"] = Value::Null;
    assert!(db.commit(id, &refund).is_err());
}
#[test]
fn only_the_original_browser_can_finish_the_qr_destination() {
    let mut db = Registry::default();
    let key = SigningKey::from_bytes(&[1; 32]);
    let mut b = order(true);
    b.payee.clear();
    b.key = Some(STANDARD.encode(key.verifying_key().to_bytes()));
    db.register(&config(), b, 100).unwrap();
    let sign = |to: &str| {
        STANDARD.encode(
            key.sign(format!("pay3flow/otc/v3\nbuyer\ndeposit.near\n{to}").as_bytes())
                .to_bytes(),
        )
    };
    let id = "deposit.near";
    assert!(db.bind(id, "other", &sign("bob")).is_err());
    db.bind(id, "bob", &sign("bob")).unwrap();
    assert!(db.bind(id, "other", &sign("other")).is_err());
}

struct Replies(RefCell<VecDeque<Value>>);
impl Replies {
    fn new(responses: Vec<Value>) -> Self {
        Self(RefCell::new(responses.into()))
    }
}
impl evidence::Reader for Replies {
    async fn read(&self, _: &str, _: Option<Value>) -> Result<Value> {
        self.0.borrow_mut().pop_front().ok_or("missing")
    }
}
fn received(id: &str, src: &str, dst: &str, amount: u64) -> Value {
    json!({"data":{"transactions":[{"in_msg":id,"now":101,"status":3,"account_addr":dst,"aborted":false,
        "compute":{"success":true},"in_message":{"id":id,"src":src,"dst":dst,"value":amount,"bounced":false},
        "balance_delta":amount-10}]}})
}
#[test]
fn release_requires_both_readers_to_see_successful_send_and_credit() {
    let receipt = "a".repeat(64);
    let id = "b".repeat(64);
    let send = json!({"data":{"transactions":[{"in_msg":receipt,"now":111,"status":3,"account_addr":"wallet",
        "aborted":false,"action":{"success":true},"compute":{"success":true},
        "out_messages":[{"id":id,"src":"wallet","dst":"bob","value":"6000000","bounced":false}]}]}});
    let credit = received(&id, "wallet", "bob", 6000000);
    let run = |responses| {
        block_on(evidence::payout(
            &config(),
            &Replies::new(responses),
            &terms(),
            &receipt,
        ))
    };
    assert!(run(vec![send.clone(), send.clone()]).is_err());
    for (key, bad) in [
        ("balance_delta", json!("0")),
        ("aborted", json!(true)),
        ("account_addr", json!("other")),
        ("status", json!(1)),
    ] {
        let mut altered = credit.clone();
        altered["data"]["transactions"][0][key] = bad;
        assert!(run(vec![
            send.clone(),
            send.clone(),
            credit.clone(),
            altered.clone()
        ])
        .is_err());
        assert!(run(vec![send.clone(), send.clone(), altered.clone(), altered]).is_err());
    }
    assert_eq!(
        run(vec![send.clone(), send, credit.clone(), credit]),
        Ok(111)
    );
}
#[test]
fn deposit_requires_final_payer_credit_to_this_vault_and_a_funded_ever_wallet() {
    let asset = intents_asset::token("near", "USDT").unwrap();
    let status = json!({"status":"SUCCESS","quoteResponse":{"quote":{"depositAddress":"deposit.near"},
        "quoteRequest":{"originAsset":asset,"destinationAsset":asset,"depositType":"ORIGIN_CHAIN","recipientType":"INTENTS","recipient":"direct.near"}},
        "swapDetails":{"amountIn":"5150000","amountOut":"5150000","originChainTxHashes":[{"hash":"hash"}]}});
    let args = STANDARD.encode(br#"{"receiver_id":"deposit.near","amount":"5150000"}"#);
    let tx = json!({"result":{"final_execution_status":"FINAL","status":{"SuccessValue":""},"transaction_outcome":{"block_hash":"block"},
        "transaction":{"hash":"hash","signer_id":"alice.near","receiver_id":&asset[7..],"actions":[{"FunctionCall":{"method_name":"ft_transfer","args":args}}]}}});
    let sale = received(&"c".repeat(64), "alice", "wallet", 7000000);
    let run = |status: Value, sec: u64| {
        let block = json!({"result":{"header":{"timestamp":sec*1_000_000_000}}});
        let replies = Replies::new(vec![
            status,
            tx.clone(),
            block.clone(),
            tx.clone(),
            block,
            sale.clone(),
            sale.clone(),
        ]);
        let pair = registry().pair("deposit.near", &terms()).unwrap();
        block_on(evidence::deposits(&config(), &replies, &pair, &terms()))
    };
    assert_eq!(run(status.clone(), 100), Ok(()));
    assert!(run(status.clone(), 99).is_err());
    let mut wrong = status;
    wrong["quoteResponse"]["quoteRequest"]["recipient"] = json!("evil.near");
    assert!(run(wrong, 100).is_err());
}

fn quote(network: &str, payee: &str, receipt: &str) -> Value {
    let asset = intents_asset::token(network, "USDT").unwrap();
    let limit = "2030-01-01T00:00:00.000Z";
    json!({"status":"SUCCESS","quoteResponse":{"quoteRequest":{
      "dry":false,"swapType":"EXACT_INPUT","depositMode":"SIMPLE","slippageTolerance":0,
      "originAsset":asset,"destinationAsset":asset,"recipient":payee,"amount":"5000000","deadline":limit,
      "depositType":"INTENTS","recipientType":"DESTINATION_CHAIN","refundType":"INTENTS","refundTo":"direct.near","appFees":[]},
      "quote":{"amountIn":"5000000","minAmountOut":"5000000","depositAddress":"a".repeat(64),
               "deadline":limit,"timeWhenInactive":limit}},
      "swapDetails":{"amountIn":"5000000","amountOut":"5000000","refundedAmount":"0","destinationChainTxHashes":[{"hash":receipt}]}})
}

#[test]
fn refuses_expired_underfunded_or_redirected_withdrawals() {
    let mut t = terms();
    t["mirror"]["network"] = json!("solana");
    let mut status = quote("solana", "bob.near", "sig");
    status["status"] = json!("PENDING_DEPOSIT");
    let run = |v: Value, now: u64| {
        let reader = Replies::new(vec![v]);
        let w = evidence::Withdrawal::new(&t, "direct.near", false).unwrap();
        block_on(w.route(&reader, &json!("a".repeat(64)), now))
    };
    assert_eq!(run(status.clone(), 10).unwrap()["expires"], 1893455400);
    assert!(run(status.clone(), 1893456000).is_err());
    for (path, bad) in [
        ("/quoteResponse/quoteRequest/recipient", json!("thief")),
        ("/quoteResponse/quoteRequest/refundTo", json!("thief.near")),
        (
            "/quoteResponse/quoteRequest/appFees",
            json!([{"recipient":"thief.near"}]),
        ),
        (
            "/quoteResponse/quoteRequest/destinationAsset",
            json!("nep141:wrong.near"),
        ),
        ("/quoteResponse/quote/minAmountOut", json!("4999999")),
        ("/quoteResponse/quote/depositAddress", json!("b".repeat(64))),
        ("/status", json!("SUCCESS")),
    ] {
        let mut v = status.clone();
        *v.pointer_mut(path).unwrap() = bad;
        assert!(run(v, 10).is_err(), "{path}");
    }
}

#[test]
fn delivery_traces_the_exact_quote_and_final_erc20_log() {
    let mut t = terms();
    let payee = format!("0x{}", "a".repeat(40));
    t["mirror"]["network"] = json!("ethereum");
    t["mirror"]["payee"] = json!(payee);
    let bridge = quote("ethereum", &payee, "0xabc");
    let run = |hash: &str, amount: u64, finalized: u64| {
        let tx = json!({"result":{"transactionHash":"0xabc","blockNumber":"0x5","blockHash":"0x6","status":"0x1",
          "logs":[{"address":"0xdac17f958d2ee523a2206206994597c13d831ec7",
          "topics":["0xddf252ad1be2c89b69c2b068fc378daa952ba7f163c4a11628f55a4df523b3ef","0x0",format!("0x{:0>64}",&payee[2..])],
          "data":format!("0x{amount:064x}")}]}});
        let block = json!({"result":{"hash":"0x6","timestamp":"0x1111"}});
        let head = json!({"result":{"number":finalized}});
        let reader = Replies::new(vec![
            bridge.clone(),
            tx.clone(),
            block.clone(),
            head.clone(),
            tx,
            block,
            head,
        ]);
        block_on(
            evidence::Withdrawal::new(&t, "direct.near", false)
                .unwrap()
                .delivery(&config(), &reader, &hash.repeat(64)),
        )
    };
    assert!(run("b", 5000000, 5).is_err());
    assert!(run("a", 5000000, 4).is_err());
    assert!(run("a", 4999999, 5).is_err());
    assert_eq!(run("a", 5000000, 5).unwrap(), "0xabc");
}

#[test]
fn solana_delivery_requires_a_final_net_credit_in_the_correct_mint() {
    let mut t = terms();
    t["mirror"]["network"] = json!("solana");
    t["mirror"]["payee"] = json!("recipient");
    let bridge = quote("solana", "recipient", "sig");
    let run = |mint: &str, balance: &str| {
        let entry = |amount: &str| json!({"mint":mint,"owner":"recipient","uiTokenAmount":{"amount":amount}});
        let tx = json!({"result":{"slot":123,"blockTime":105,"transaction":{"signatures":["sig"]},
           "meta":{"err":null,"preTokenBalances":[entry("1")],"postTokenBalances":[entry(balance)]}}});
        let reader = Replies::new(vec![bridge.clone(), tx.clone(), tx]);
        block_on(
            evidence::Withdrawal::new(&t, "direct.near", false)
                .unwrap()
                .delivery(&config(), &reader, &"a".repeat(64)),
        )
    };
    let mint = "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB";
    assert!(run("other", "5000001").is_err());
    assert!(run(mint, "5000000").is_err());
    assert_eq!(run(mint, "5000001").unwrap(), "sig");
}
