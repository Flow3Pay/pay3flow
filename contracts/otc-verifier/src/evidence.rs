//! All data comes from replicated HTTPS outcalls to deployment-pinned
//! providers. Hints from the matcher select transactions, never their content.
use super::*;

pub(super) trait Reader {
    async fn read(&self, url: &str, body: Option<Value>) -> Result<Value>;
}

fn rpc(method: &str, params: Value) -> Option<Value> {
    Some(json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}))
}

fn number(v: &Value) -> Result<u128> {
    if let Some(n) = v.as_u64() {
        return Ok(n.into());
    }
    let s = v.as_str().ok_or("missing amount")?;
    if let Some(h) = s.strip_prefix("0x") {
        u128::from_str_radix(h, 16).map_err(|_| "invalid amount")
    } else {
        units(s)
    }
}

fn one(v: &Value) -> Result<&Value> {
    match v.as_array().map(Vec::as_slice) {
        Some([row]) => Ok(row),
        _ => Err("missing or ambiguous receipt"),
    }
}

fn same(a: &str, b: &str) -> bool {
    a == b || (a.starts_with("0x") && a.eq_ignore_ascii_case(b))
}

const EVER_TX:&str="query($id:String!){transactions(filter:{in_msg:{eq:$id}},limit:2){id in_msg now status account_addr aborted balance_delta bounce{bounce_type} compute{success skipped_reason} action{success} in_message{id src dst value bounced} out_messages{id src dst value bounced}}}";

async fn ever(cfg: &Config, reader: &impl Reader, id: &str) -> Result<Value> {
    check(
        id.len() == 64
            && id
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
    )?;
    let body = json!({"query":EVER_TX,"variables":{"id":id}});
    let [a, b] = &cfg.rpcs["everscale"];
    let (left, right) = futures::try_join!(
        reader.read(a, Some(body.clone())),
        reader.read(b, Some(body))
    )?;
    check(left["errors"].is_null() && right["errors"].is_null())?;
    let tx = one(&left["data"]["transactions"])?;
    check(tx["in_msg"] == id && tx["status"] == 3 && tx == one(&right["data"]["transactions"])?)?;
    Ok(tx.clone())
}

fn credit(tx: &Value, src: &str, dst: &str, amount: u128, minimum: u128) -> Result<()> {
    let m = &tx["in_message"];
    let skipped = tx["compute"]["skipped_reason"] == 0 && tx["compute"]["success"].is_null();
    check(
        tx["account_addr"] == dst
            && m["src"] == src
            && m["dst"] == dst
            && m["id"] == tx["in_msg"]
            && m["bounced"] == false
            && tx["bounce"].is_null()
            && (skipped || (tx["aborted"] == false && tx["compute"]["success"] == true))
            && (tx["action"].is_null() || tx["action"]["success"] == true)
            && number(&m["value"])? == amount
            && number(&tx["balance_delta"])? >= minimum,
    )
}

pub(super) async fn payout(
    cfg: &Config,
    reader: &impl Reader,
    t: &Value,
    receipt: &str,
) -> Result<u64> {
    let from = field(&t["mirror"], "wallet")?;
    let to = field(t, "ever_payee")?;
    let amount = number(&t["ever"])?;
    let tx = ever(cfg, reader, receipt).await?;
    let msg = one(&tx["out_messages"])?;
    check(
        tx["account_addr"] == from
            && tx["aborted"] == false
            && tx["compute"]["success"] == true
            && tx["action"]["success"] == true
            && msg["src"] == from
            && msg["dst"] == to
            && msg["bounced"] == false
            && number(&msg["value"])? == amount,
    )?;
    let received = ever(cfg, reader, field(msg, "id")?).await?;
    // As in the existing EverWallet worker, the message has the exact
    // booked value. The recipient pays its own chain execution costs.
    credit(&received, from, to, amount, 1)?;
    tx["now"].as_u64().ok_or("missing payout time")
}

pub(super) async fn deposits(
    cfg: &Config,
    reader: &impl Reader,
    pair: &Pair,
    t: &Value,
) -> Result<()> {
    let b = &pair.bid;
    let asset = intents_asset::token(&b.network, &b.symbol).ok_or("unsupported token")?;
    let status = reader
        .read(
            &format!(
                "https://1click.chaindefuser.com/v0/status?depositAddress={}",
                b.id
            ),
            None,
        )
        .await?;
    let q = &status["quoteResponse"];
    let req = &q["quoteRequest"];
    let details = &status["swapDetails"];
    let hash = field(t, "deposit")?;
    check(
        status["status"] == "SUCCESS"
            && same(field(&q["quote"], "depositAddress")?, &b.id)
            && req["originAsset"] == asset
            && req["destinationAsset"] == asset
            && req["depositType"] == "ORIGIN_CHAIN"
            && req["recipientType"] == "INTENTS"
            && req["recipient"] == b.vault
            && number(&details["amountIn"])? == units(&b.gross)?
            && number(&details["amountOut"])?
                == units(&b.budget)? + (units(&b.net)? * 3).div_ceil(100)
            && same(field(one(&details["originChainTxHashes"])?, "hash")?, hash),
    )?;
    let origin = Transfer {
        network: &b.network,
        symbol: &b.symbol,
        to: &b.id,
        from: Some(field(t, "payer")?),
        amount: units(&b.gross)?,
        hash,
        after: pair.at,
    };
    origin.verify(cfg, reader).await?;
    if let Some((s, at)) = &pair.seller {
        let m = &t["mirror"];
        let sale = ever(cfg, reader, field(m, "deposit")?).await?;
        credit(
            &sale,
            field(m, "payer")?,
            &s.id,
            units(&s.gross)?,
            units(&s.ever)?,
        )?;
        check(sale["now"].as_u64().is_some_and(|v| v >= *at))?;
    }
    Ok(())
}

// External delivery is a same-asset transfer from the vault on Intents.
// The provider chooses the bridge. It must have no alternative payee, fee
// recipient or refund authority, even if the matcher created the quote.
pub(super) struct Withdrawal<'a> {
    network: &'a str,
    symbol: &'a str,
    payee: &'a str,
    vault: &'a str,
    amount: u128,
    minimum: u128,
}

impl<'a> Withdrawal<'a> {
    pub(super) fn new(t: &'a Value, vault: &'a str, refund: bool) -> Result<Self> {
        let net = number(&t["net"])?;
        let (network, payee, amount, minimum) = if refund {
            (
                field(t, "network")?,
                field(t, "payer")?,
                number(&t["budget"])? + (net * 3).div_ceil(100),
                1,
            )
        } else {
            let m = &t["mirror"];
            (
                field(m, "network")?,
                field(m, "payee")?,
                number(&m["output"])?,
                net,
            )
        };
        Ok(Self {
            network,
            symbol: field(t, "symbol")?,
            payee,
            vault,
            amount,
            minimum,
        })
    }

    async fn status(&self, reader: &impl Reader, account: &str) -> Result<Value> {
        check(
            matches!(self.network, "solana" | "ethereum")
                && account.len() == 64
                && account
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
        )?;
        let asset =
            intents_asset::token(self.network, self.symbol).ok_or("unsupported destination")?;
        let status = reader
            .read(
                &format!("https://1click.chaindefuser.com/v0/status?depositAddress={account}"),
                None,
            )
            .await?;
        let response = &status["quoteResponse"];
        let req = &response["quoteRequest"];
        let quote = &response["quote"];
        check(
            req["dry"] == false
                && req["swapType"] == "EXACT_INPUT"
                && req["depositMode"] == "SIMPLE"
                && req["slippageTolerance"] == 0
                && req["originAsset"] == asset
                && req["destinationAsset"] == asset
                && req["depositType"] == "INTENTS"
                && req["recipientType"] == "DESTINATION_CHAIN"
                && same(field(req, "recipient")?, self.payee)
                && req["refundType"] == "INTENTS"
                && req["refundTo"] == self.vault
                && req["appFees"] == json!([])
                && req["virtualChainRecipient"].is_null()
                && req["virtualChainRefundRecipient"].is_null()
                && quote["depositAddress"] == account
                && quote["depositMemo"].is_null()
                && number(&req["amount"])? == self.amount
                && number(&quote["amountIn"])? == self.amount
                && number(&quote["minAmountOut"])? >= self.minimum,
        )?;
        Ok(status)
    }

    pub(super) async fn route(
        &self,
        reader: &impl Reader,
        account: &Value,
        now: u64,
    ) -> Result<Value> {
        if self.network == "near" {
            return Ok(Value::Null);
        }
        let account = account.as_str().ok_or("missing withdrawal quote")?;
        let status = self.status(reader, account).await?;
        check(
            status["status"] == "PENDING_DEPOSIT"
                && status["swapDetails"]["depositedAmount"].is_null(),
        )?;
        let q = &status["quoteResponse"];
        let time = |s: &str| {
            chrono::DateTime::parse_from_rfc3339(s)
                .map(|dt| dt.timestamp().max(0) as u64)
                .map_err(|_| "bad deadline")
        };
        let deadline = time(field(&q["quoteRequest"], "deadline")?)?
            .min(time(field(&q["quote"], "deadline")?)?)
            .min(time(field(&q["quote"], "timeWhenInactive")?)?);
        // Leave room for finality and provider indexing.
        check(deadline > now + 900)?;
        Ok(json!({"account":account,"expires":deadline-600}))
    }

    pub(super) async fn delivery(
        &self,
        cfg: &Config,
        reader: &impl Reader,
        account: &str,
    ) -> Result<String> {
        let status = self.status(reader, account).await?;
        let details = &status["swapDetails"];
        check(
            status["status"] == "SUCCESS"
                && number(&details["amountIn"])? == self.amount
                && number(&details["amountOut"])? >= self.minimum
                && number(&details["refundedAmount"])? == 0,
        )?;
        let receipt = field(one(&details["destinationChainTxHashes"])?, "hash")?;
        Transfer {
            network: self.network,
            symbol: self.symbol,
            to: self.payee,
            from: None,
            amount: self.minimum,
            hash: receipt,
            after: 0,
        }
        .verify(cfg, reader)
        .await?;
        Ok(receipt.into())
    }
}

struct Transfer<'a> {
    network: &'a str,
    symbol: &'a str,
    to: &'a str,
    from: Option<&'a str>,
    amount: u128,
    hash: &'a str,
    after: u64,
}

impl Transfer<'_> {
    fn amount_ok(&self, n: u128) -> bool {
        if self.from.is_some() {
            n == self.amount
        } else {
            n >= self.amount
        }
    }

    async fn verify(&self, cfg: &Config, reader: &impl Reader) -> Result<()> {
        let [a, b] = cfg.rpcs.get(self.network).ok_or("missing readers")?;
        let (left, right) = futures::try_join!(self.at(a, reader), self.at(b, reader))?;
        check(left == right)
    }

    async fn at(&self, url: &str, reader: &impl Reader) -> Result<String> {
        match self.network {
            "ethereum" => self.ethereum(url, reader).await,
            "near" => self.near(url, reader).await,
            "solana" => self.solana(url, reader).await,
            _ => Err("unknown token network"),
        }
    }

    async fn ethereum(&self, url: &str, reader: &impl Reader) -> Result<String> {
        let token = intents_asset::token("ethereum", self.symbol).ok_or("unsupported token")?;
        let contract = &token[11..53];
        let result = reader
            .read(url, rpc("eth_getTransactionReceipt", json!([self.hash])))
            .await?;
        let tx = &result["result"];
        check(same(field(tx, "transactionHash")?, self.hash) && tx["status"] == "0x1")?;
        let mut hits = 0;
        for log in tx["logs"].as_array().ok_or("missing logs")? {
            let topics = &log["topics"];
            let address = |v: &Value, expected: &str| {
                v.as_str().is_some_and(|v| {
                    expected.starts_with("0x")
                        && v.eq_ignore_ascii_case(&format!("0x{:0>64}", &expected[2..]))
                })
            };
            if same(field(log, "address")?, contract)
                && log["removed"] != true
                && topics[0] == "0xddf252ad1be2c89b69c2b068fc378daa952ba7f163c4a11628f55a4df523b3ef"
                && address(&topics[2], self.to)
                && self.from.is_none_or(|sender| address(&topics[1], sender))
                && self.amount_ok(number(&log["data"])?)
            {
                hits += 1;
            }
        }
        check(hits == 1)?;
        let block = reader
            .read(
                url,
                rpc("eth_getBlockByNumber", json!([tx["blockNumber"], false])),
            )
            .await?;
        check(
            block["result"]["hash"] == tx["blockHash"]
                && number(&block["result"]["timestamp"])? >= u128::from(self.after),
        )?;
        // Both readers must have finalized at least the receipt block.
        let head = reader
            .read(
                url,
                rpc("eth_getBlockByNumber", json!(["finalized", false])),
            )
            .await?;
        check(number(&head["result"]["number"])? >= number(&tx["blockNumber"])?)?;
        Ok(field(tx, "blockHash")?.into())
    }

    async fn near(&self, url: &str, reader: &impl Reader) -> Result<String> {
        let token = intents_asset::token("near", self.symbol).ok_or("unsupported token")?;
        let from = self.from.ok_or("no NEAR payer")?;
        let result = reader
            .read(
                url,
                rpc(
                    "tx",
                    json!({"tx_hash":self.hash,"sender_account_id":from,"wait_until":"FINAL"}),
                ),
            )
            .await?;
        let tx = &result["result"];
        let action = &one(&tx["transaction"]["actions"])?["FunctionCall"];
        let args: Value = serde_json::from_slice(
            &STANDARD
                .decode(field(action, "args")?)
                .map_err(|_| "invalid NEAR call")?,
        )
        .map_err(|_| "invalid NEAR call")?;
        check(
            tx["final_execution_status"] == "FINAL"
                && tx["status"]["SuccessValue"].is_string()
                && tx["transaction"]["hash"] == self.hash
                && tx["transaction"]["signer_id"] == from
                && tx["transaction"]["receiver_id"] == token[7..]
                && action["method_name"] == "ft_transfer"
                && args["receiver_id"] == self.to
                && self.amount_ok(number(&args["amount"])?),
        )?;
        let hash = field(&tx["transaction_outcome"], "block_hash")?;
        let block = reader
            .read(url, rpc("block", json!({"block_id":hash})))
            .await?;
        check(
            number(&block["result"]["header"]["timestamp"])? / 1_000_000_000
                >= u128::from(self.after),
        )?;
        Ok(hash.into())
    }

    async fn solana(&self, url: &str, reader: &impl Reader) -> Result<String> {
        let mint = match self.symbol {
            "USDT" => "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB",
            "USDC" => "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
            _ => return Err("unknown mint"),
        };
        let result=reader.read(url,rpc("getTransaction",json!([self.hash,{"encoding":"jsonParsed","commitment":"finalized","maxSupportedTransactionVersion":0}]))).await?;
        let tx = &result["result"];
        check(
            tx["transaction"]["signatures"][0] == self.hash
                && tx["meta"].get("err") == Some(&Value::Null)
                && tx["blockTime"]
                    .as_u64()
                    .is_some_and(|time| time >= self.after),
        )?;
        let balance = |key: &str, owner: &str| -> Result<u128> {
            let mut total = 0u128;
            for item in tx["meta"][key].as_array().ok_or("missing SPL balances")? {
                if item["mint"] == mint && item["owner"] == owner {
                    total = total
                        .checked_add(number(&item["uiTokenAmount"]["amount"])?)
                        .ok_or("overflow")?;
                }
            }
            Ok(total)
        };
        let delta = |owner: &str| -> Result<i128> {
            Ok(balance("postTokenBalances", owner)? as i128
                - balance("preTokenBalances", owner)? as i128)
        };
        check(self.amount_ok(delta(self.to)?.try_into().map_err(|_| "no SPL credit")?))?;
        if let Some(from) = self.from {
            check(
                delta(from)? == -(self.amount as i128)
                    && tx["transaction"]["message"]["accountKeys"]
                        .as_array()
                        .is_some_and(|keys| {
                            keys.iter()
                                .any(|key| key["pubkey"] == from && key["signer"] == true)
                        }),
            )?;
        }
        Ok(tx["slot"].as_u64().ok_or("missing slot")?.to_string())
    }
}
