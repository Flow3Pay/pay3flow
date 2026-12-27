//! TON direct settlement readers.
//!
//! The wallet returns the hash of the signed external message. The reader walks
//! the wallet -> jetton wallet -> recipient jetton wallet trace, checks the
//! exact jetton amount and owner pair, and only credits once the trace is older
//! than the finality window on two independent TON HTTP endpoints (TonAPI and
//! toncenter dialects).
use super::{
    super::{
        amount,
        error::{invalid, Result},
        model::{Evidence, Leg},
        wallet, Service,
    },
    number,
};
use base64::Engine;
use chrono::{TimeZone, Utc};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

const FINALITY_SECONDS: i64 = 300;
/// Public TON HTTP providers throttle aggressively (TonAPI's anonymous tier
/// allows roughly one request per second). Reads are paced per endpoint and
/// transient throttling is retried instead of turning into an unreadable
/// transfer that leaves an attempt confirming forever.
const TON_HTTP_ATTEMPTS: u32 = 5;
const TON_RETRY_BASE_MS: u64 = 500;
const TON_RETRY_MAX_MS: u64 = 8_000;

pub(crate) struct TonPacer {
    interval: Duration,
    next: Mutex<HashMap<String, tokio::time::Instant>>,
}

impl TonPacer {
    pub(crate) fn new(interval: Duration) -> Self {
        Self {
            interval,
            next: Mutex::new(HashMap::new()),
        }
    }

    async fn wait(&self, endpoint: &str) {
        if self.interval.is_zero() {
            return;
        }
        let key = endpoint.trim_end_matches('/').to_string();
        let now = tokio::time::Instant::now();
        let scheduled = {
            let mut next = self
                .next
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let scheduled = next.get(&key).copied().map_or(now, |at| at.max(now));
            next.insert(key, scheduled + self.interval);
            scheduled
        };
        if scheduled > now {
            tokio::time::sleep_until(scheduled).await;
        }
    }
}

fn ton_retry_after(value: &str) -> Option<Duration> {
    let value = value.trim();
    if let Ok(seconds) = value.parse::<u64>() {
        return Some(Duration::from_secs(seconds));
    }
    let when = chrono::DateTime::parse_from_rfc2822(value)
        .ok()?
        .with_timezone(&Utc);
    Some((when - Utc::now()).to_std().unwrap_or(Duration::ZERO))
}

fn ton_retry_delay(attempt: u32, retry_after: Option<&str>) -> Duration {
    if let Some(delay) = retry_after.and_then(ton_retry_after) {
        return delay.clamp(Duration::from_millis(100), Duration::from_secs(30));
    }
    let exponent = attempt.saturating_sub(1).min(4);
    Duration::from_millis((TON_RETRY_BASE_MS * (1u64 << exponent)).min(TON_RETRY_MAX_MS))
}

pub(crate) fn call(leg: &Leg, jetton: &str) -> Value {
    json!({
        "family": "ton",
        "jetton": jetton,
        "from": leg.sender,
        "to": leg.recipient,
        "amount": leg.transfer_amount,
        "decimals": 6,
    })
}

pub(crate) fn canonical_address(address: &str) -> Option<String> {
    if let Some((workchain, hash)) = address.split_once(':') {
        let workchain: i8 = workchain.parse().ok()?;
        if hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        return Some(format!("{workchain}:{}", hash.to_ascii_lowercase()));
    }
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let bytes = URL_SAFE_NO_PAD.decode(address).ok()?;
    if bytes.len() != 36 || !matches!(bytes[0], 0x11 | 0x51) {
        return None;
    }
    Some(format!("{}:{}", bytes[1] as i8, wallet::hex(&bytes[2..34])))
}

fn address(value: &Value) -> Option<&str> {
    value["address"].as_str()
}

fn decoded<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value["decoded_body"].get(key)
}

fn body_amount(value: &Value) -> Option<u128> {
    number(decoded(value, "amount")?).ok()
}

fn tonapi_seqno(result: &Value) -> Result<u32> {
    let value = result["decoded"]
        .get("seqno")
        .or_else(|| result["stack"][0].get("num"))
        .ok_or_else(|| invalid("TON seqno response is missing its value"))?;
    u32::try_from(number(value)?).map_err(|_| invalid("TON seqno is out of range"))
}

fn ton_uninitialized_seqno(status: Option<&str>) -> Result<u32> {
    match status {
        Some("uninit" | "nonexist" | "non-existent") => Ok(0),
        _ => Err(invalid("TON wallet seqno get-method failed")),
    }
}

fn ton_hash_matches(value: &Value, expected: &str) -> bool {
    fn bytes(hash: &str) -> Option<[u8; 32]> {
        wallet::unhex(hash)
            .ok()
            .and_then(|bytes| bytes.try_into().ok())
            .or_else(|| {
                [
                    base64::engine::general_purpose::STANDARD,
                    base64::engine::general_purpose::URL_SAFE_NO_PAD,
                ]
                .iter()
                .find_map(|engine| engine.decode(hash).ok()?.try_into().ok())
            })
    }
    value
        .as_str()
        .and_then(bytes)
        .is_some_and(|value| bytes(expected) == Some(value))
}

fn ton_incoming_matches(message: &Value, reference: &str, body_hash: Option<&str>) -> bool {
    if ton_hash_matches(&message["hash"], reference)
        || ton_hash_matches(&message["hash_norm"], reference)
    {
        return true;
    }
    body_hash.is_some_and(|expected| {
        ton_hash_matches(&message["message_content"]["hash"], expected)
            || message["raw_body"].as_str().is_some_and(|raw| {
                use tonlib_core::{cell::Cell, tlb_types::tlb::TLB};
                Cell::from_boc_hex(raw).is_ok_and(|cell| cell.cell_hash().to_hex() == expected)
            })
    })
}

impl Service {
    /// TON has two HTTP dialects for the same chain data. TonAPI serves decoded
    /// traces at the host root; toncenter serves the same facts under `/api/v3`
    /// (and broadcasts under `/api/v2`). Either can back a configured endpoint,
    /// so the settlement paths dispatch per endpoint.
    fn is_toncenter(endpoint: &str) -> bool {
        endpoint.contains("toncenter")
    }

    fn ton_base(endpoint: &str) -> &str {
        endpoint.trim_end_matches('/')
    }

    /// Sends one TON HTTP request through the per-endpoint pacer and retries
    /// throttling or provider 5xx responses. TonAPI accepts a bearer token;
    /// toncenter expects `X-API-Key`. Without keys both still work at the
    /// anonymous pacing interval.
    async fn ton_request(
        &self,
        endpoint: &str,
        build: impl Fn() -> reqwest::RequestBuilder,
    ) -> Result<reqwest::Response> {
        let center = Self::is_toncenter(endpoint);
        let api_key = if center {
            self.cfg.toncenter_api_key.as_deref()
        } else {
            self.cfg.ton_api_key.as_deref()
        }
        .map(str::trim)
        .filter(|key| !key.is_empty());
        let mut attempt = 0;
        loop {
            attempt += 1;
            self.ton_pace.wait(endpoint).await;
            let mut request = build();
            if let Some(key) = api_key {
                request = if center {
                    request.header("X-API-Key", key)
                } else {
                    request.header(reqwest::header::AUTHORIZATION, format!("Bearer {key}"))
                };
            }
            let response = request.send().await?;
            let status = response.status();
            if super::transient(status) && attempt < TON_HTTP_ATTEMPTS {
                let retry_after = response
                    .headers()
                    .get(reqwest::header::RETRY_AFTER)
                    .and_then(|value| value.to_str().ok());
                let delay = ton_retry_delay(attempt, retry_after);
                tracing::warn!(
                    endpoint = Self::ton_base(endpoint),
                    status = %status,
                    attempt,
                    delay_ms = delay.as_millis() as u64,
                    "otc.chain.ton_http_retry"
                );
                drop(response);
                tokio::time::sleep(delay).await;
                continue;
            }
            return Ok(response);
        }
    }

    fn toncents_receipt(tx: &Value) -> bool {
        tx["description"]["aborted"].as_bool() != Some(true)
            && tx["description"]["compute_ph"]["success"].as_bool() != Some(false)
            && tx["description"]["action"]["success"].as_bool() != Some(false)
    }

    async fn toncenter_balance(&self, endpoint: &str, owner: &str) -> Result<u128> {
        let body: Value = self
            .ton_request(endpoint, || {
                self.http
                    .get(format!("{}/api/v3/accountStates", Self::ton_base(endpoint)))
                    .query(&[("address", owner), ("include_boc", "false")])
            })
            .await?
            .error_for_status()?
            .json()
            .await?;
        let Some(account) = body["accounts"]
            .as_array()
            .ok_or_else(|| invalid("TON account list missing"))?
            .first()
        else {
            return Ok(0);
        };
        number(&account["balance"]).map_err(|_| invalid("TON native balance is malformed"))
    }

    async fn toncenter_seqno(&self, endpoint: &str, owner: &str) -> Result<u32> {
        let query = json!({"address": owner, "method": "seqno", "stack": []});
        let response = self
            .ton_request(endpoint, || {
                self.http
                    .post(format!("{}/api/v3/runGetMethod", Self::ton_base(endpoint)))
                    .json(&query)
            })
            .await?;
        let body: Value = match response.status() {
            reqwest::StatusCode::BAD_REQUEST | reqwest::StatusCode::NOT_FOUND => Value::Null,
            _ => response.error_for_status()?.json().await?,
        };
        if body["exit_code"].as_i64() != Some(0) {
            let state: Value = self
                .ton_request(endpoint, || {
                    self.http
                        .get(format!("{}/api/v3/accountStates", Self::ton_base(endpoint)))
                        .query(&[("address", owner), ("include_boc", "false")])
                })
                .await?
                .error_for_status()?
                .json()
                .await?;
            return ton_uninitialized_seqno(state["accounts"][0]["status"].as_str());
        }
        let seqno = number(&body["stack"][0]["value"])?;
        u32::try_from(seqno).map_err(|_| invalid("TON seqno is out of range"))
    }

    async fn toncenter_jetton_wallet(
        &self,
        endpoint: &str,
        owner: &str,
        master: &str,
    ) -> Result<Option<String>> {
        let body: Value = self
            .ton_request(endpoint, || {
                self.http
                    .get(format!(
                        "{}/api/v3/jetton/wallets",
                        Self::ton_base(endpoint)
                    ))
                    .query(&[
                        ("owner_address", owner),
                        ("jetton_address", master),
                        ("limit", "1"),
                    ])
            })
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(body["jetton_wallets"]
            .as_array()
            .and_then(|wallets| wallets.first())
            .and_then(|wallet| wallet["address"].as_str())
            .and_then(canonical_address))
    }

    async fn toncenter_token_balance(
        &self,
        endpoint: &str,
        owner: &str,
        master: &str,
    ) -> Result<u128> {
        let body: Value = self
            .ton_request(endpoint, || {
                self.http
                    .get(format!(
                        "{}/api/v3/jetton/wallets",
                        Self::ton_base(endpoint)
                    ))
                    .query(&[
                        ("owner_address", owner),
                        ("jetton_address", master),
                        ("limit", "1"),
                    ])
            })
            .await?
            .error_for_status()?
            .json()
            .await?;
        let Some(wallet) = body["jetton_wallets"]
            .as_array()
            .ok_or_else(|| invalid("TON jetton wallets missing"))?
            .first()
        else {
            return Ok(0);
        };
        number(&wallet["balance"]).map_err(|_| invalid("TON jetton balance is malformed"))
    }

    async fn toncenter_send_boc(&self, endpoint: &str, boc: &str) -> Result<()> {
        let payload = json!({"boc": boc});
        let body: Value = self
            .ton_request(endpoint, || {
                self.http
                    .post(format!("{}/api/v2/sendBoc", Self::ton_base(endpoint)))
                    .json(&payload)
            })
            .await?
            .json()
            .await?;
        if body["ok"].as_bool() != Some(true) {
            tracing::warn!(body=%body, "otc.chain.ton_send_boc_rejected");
            let error = body["error"].as_str().unwrap_or("unknown rejection");
            return Err(invalid(&format!("TON sendBoc rejected: {error}")));
        }
        Ok(())
    }

    async fn toncenter_transaction(&self, endpoint: &str, hash: &str) -> Result<Option<Value>> {
        Ok(self
            .toncenter_transactions_by_message(endpoint, "msg_hash", hash)
            .await?
            .into_iter()
            .next())
    }

    async fn toncenter_transactions_by_message(
        &self,
        endpoint: &str,
        hash_field: &str,
        hash: &str,
    ) -> Result<Vec<Value>> {
        let body: Value = self
            .ton_request(endpoint, || {
                self.http
                    .get(format!(
                        "{}/api/v3/transactionsByMessage",
                        Self::ton_base(endpoint)
                    ))
                    .query(&[(hash_field, hash), ("direction", "in"), ("limit", "8")])
            })
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(body["transactions"].as_array().cloned().unwrap_or_default())
    }

    async fn toncenter_transfers(
        &self,
        endpoint: &str,
        sender_wallet: &str,
        master: &str,
        transaction_lt: &str,
    ) -> Result<Vec<Value>> {
        let body: Value = self
            .ton_request(endpoint, || {
                self.http
                    .get(format!(
                        "{}/api/v3/jetton/transfers",
                        Self::ton_base(endpoint)
                    ))
                    .query(&[
                        ("jetton_wallet", sender_wallet),
                        ("jetton_master", master),
                        ("start_lt", transaction_lt),
                        ("end_lt", transaction_lt),
                        ("limit", "16"),
                    ])
            })
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(body["jetton_transfers"]
            .as_array()
            .cloned()
            .unwrap_or_default())
    }

    /// Confirms a jetton transfer through toncenter's indexed transfer list.
    /// That list exposes the owner, destination, amount and abort flag of the
    /// transfer the signed wallet transaction produced, which is exactly what
    /// the authorized leg asserts.
    async fn toncenter_observed(
        &self,
        endpoint: &str,
        reference: &str,
        leg: &Leg,
        master: &str,
        boc: Option<&[u8]>,
    ) -> Result<Option<Evidence>> {
        let Some(tx) = self
            .ton_wallet_transaction(endpoint, reference, &leg.sender, boc)
            .await?
        else {
            return Ok(None);
        };
        let sender =
            canonical_address(&leg.sender).ok_or_else(|| invalid("invalid TON sender address"))?;
        let recipient = canonical_address(&leg.recipient)
            .ok_or_else(|| invalid("invalid TON recipient address"))?;
        let expected = amount::integer(&leg.transfer_amount)?;
        let account = tx["account"].as_str().unwrap_or_default();
        if canonical_address(account).as_deref() != Some(sender.as_str()) {
            return Err(invalid("TON handoff is not a signed wallet transaction"));
        }
        let Some(hash) = tx["hash"].as_str() else {
            return Ok(None);
        };
        let Some(outgoing) = tx["out_msgs"].as_array() else {
            return Ok(None);
        };
        let Some(sender_wallet) = self
            .ton_jetton_wallet(endpoint, &leg.sender, master)
            .await?
        else {
            return Ok(None);
        };
        let mut indexed = None;
        for message in outgoing {
            let Some(message_hash) = message["hash"].as_str() else {
                continue;
            };
            let Some(sender_tx) = self.toncenter_transaction(endpoint, message_hash).await? else {
                continue;
            };
            let (Some(sender_hash), Some(lt)) =
                (sender_tx["hash"].as_str(), sender_tx["lt"].as_str())
            else {
                continue;
            };
            if Self::ton_address_value(&sender_tx["account"])
                .and_then(canonical_address)
                .as_deref()
                != Some(sender_wallet.as_str())
            {
                continue;
            }
            let transfers = self
                .toncenter_transfers(endpoint, &sender_wallet, master, lt)
                .await?;
            if let Some(transfer) = transfers.into_iter().find(|transfer| {
                ton_hash_matches(&transfer["transaction_hash"], sender_hash)
                    && canonical_address(transfer["source"].as_str().unwrap_or_default()).as_deref()
                        == Some(sender.as_str())
                    && canonical_address(transfer["destination"].as_str().unwrap_or_default())
                        .as_deref()
                        == Some(recipient.as_str())
                    && number(&transfer["amount"]).ok() == Some(expected)
                    && canonical_address(transfer["jetton_master"].as_str().unwrap_or_default())
                        == canonical_address(master)
            }) {
                indexed = Some((sender_tx, transfer));
                break;
            }
        }
        let Some((sender_tx, transfer)) = indexed else {
            return Ok(None);
        };
        if transfer["transaction_aborted"].as_bool() == Some(true) {
            return Err(invalid("TON jetton transfer was aborted"));
        }
        let Some(recipient_wallet) = self
            .ton_jetton_wallet(endpoint, &leg.recipient, master)
            .await?
        else {
            return Ok(None);
        };
        let internal_hash = sender_tx["out_msgs"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|message| {
                message["destination"]
                    .as_str()
                    .and_then(canonical_address)
                    .as_deref()
                    == Some(recipient_wallet.as_str())
            })
            .and_then(|message| message["hash"].as_str());
        let Some(internal_hash) = internal_hash else {
            return Ok(None);
        };
        let Some(recipient_tx) = self.toncenter_transaction(endpoint, internal_hash).await? else {
            return Ok(None);
        };
        if Self::ton_address_value(&recipient_tx["account"])
            .and_then(canonical_address)
            .as_deref()
            != Some(recipient_wallet.as_str())
        {
            return Err(invalid(
                "TON recipient transaction belongs to a different wallet",
            ));
        }
        let included = tx["now"]
            .as_i64()
            .ok_or_else(|| invalid("TON time is missing"))?;
        let delivered_at = recipient_tx["now"]
            .as_i64()
            .ok_or_else(|| invalid("TON delivery time is missing"))?;
        let finalized = Utc::now().timestamp() - delivered_at >= FINALITY_SECONDS;
        Ok(Some(Evidence {
            chain: "ton".into(),
            identity: hash.to_string(),
            leg: leg.clone(),
            included_at: Utc
                .timestamp_opt(included, 0)
                .single()
                .ok_or_else(|| invalid("invalid TON trace time"))?,
            canonical: true,
            finalized,
            successful: Self::toncents_receipt(&tx)
                && Self::toncents_receipt(&sender_tx)
                && Self::toncents_receipt(&recipient_tx),
            raw: json!({
                "provider": "toncenter",
                "wallet_transaction": tx,
                "transfer": transfer,
            }),
        }))
    }

    async fn ton_get(&self, endpoint: &str, path: &str) -> Result<Option<Value>> {
        let response = self
            .ton_request(endpoint, || {
                self.http.get(format!("{}{path}", Self::ton_base(endpoint)))
            })
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        Ok(Some(response.error_for_status()?.json().await?))
    }

    /// Reads native TON balance (in nanoton) from the first TonAPI endpoint.
    pub(crate) async fn ton_native_balance(
        &self,
        endpoints: &[String],
        owner: &str,
    ) -> Result<u128> {
        let mut last = None;
        for endpoint in endpoints.iter().take(2) {
            if Self::is_toncenter(endpoint) {
                match self.toncenter_balance(endpoint, owner).await {
                    Ok(balance) => return Ok(balance),
                    Err(error) => {
                        last = Some(error);
                        continue;
                    }
                }
            }
            match self
                .ton_get(endpoint, &format!("/v2/accounts/{}", owner))
                .await
            {
                Ok(Some(account)) => {
                    let balance = number(&account["balance"])
                        .map_err(|_| invalid("TON native balance is malformed"))?;
                    return Ok(balance);
                }
                Ok(None) => return Ok(0),
                Err(error) => last = Some(error),
            }
        }
        Err(last.unwrap_or_else(|| invalid("no TON endpoint configured for native balance")))
    }

    /// Broadcasts a serialized TON external message (BoC).
    pub(crate) async fn ton_send_boc(&self, endpoints: &[String], boc: &[u8]) -> Result<()> {
        use base64::Engine;
        let encoded = base64::engine::general_purpose::STANDARD.encode(boc);
        let mut last = None;
        for endpoint in endpoints.iter().take(2) {
            if Self::is_toncenter(endpoint) {
                match self.toncenter_send_boc(endpoint, &encoded).await {
                    Ok(()) => return Ok(()),
                    Err(error) => {
                        last = Some(error);
                        continue;
                    }
                }
            }
            let payload = json!({"boc": encoded});
            match self
                .ton_request(endpoint, || {
                    self.http
                        .post(format!(
                            "{}/v2/blockchain/message",
                            Self::ton_base(endpoint)
                        ))
                        .json(&payload)
                })
                .await
            {
                Ok(response) if response.status().is_success() => return Ok(()),
                Ok(response) => {
                    let status = response.status();
                    let body = response.text().await.unwrap_or_default();
                    last = Some(invalid(&format!(
                        "TON sendBoc rejected with HTTP {status}: {body}"
                    )));
                }
                Err(error) => last = Some(invalid(&format!("TON sendBoc failed: {error}"))),
            }
        }
        Err(last.unwrap_or_else(|| invalid("TON broadcast failed")))
    }

    /// Reads the wallet contract's get-method. The TonAPI account record
    /// contains balance and status but does not contain a wallet seqno.
    async fn ton_seqno_at(&self, endpoint: &str, owner: &str) -> Result<u32> {
        if Self::is_toncenter(endpoint) {
            return self.toncenter_seqno(endpoint, owner).await;
        }
        let result = self
            .ton_get(
                endpoint,
                &format!("/v2/blockchain/accounts/{owner}/methods/seqno"),
            )
            .await;
        // An undeployed account cannot run get-methods. Only an explicit
        // account-state read may turn a rejected method into seqno zero.
        match result {
            Ok(Some(body)) if body["success"].as_bool() == Some(true) => {
                return tonapi_seqno(&body)
            }
            Ok(_) => {}
            Err(crate::otc::Error::Http(error))
                if error.status() == Some(reqwest::StatusCode::BAD_REQUEST) => {}
            Err(error) => return Err(error),
        }
        let state = self
            .ton_get(endpoint, &format!("/v2/accounts/{owner}"))
            .await?;
        match state {
            Some(state) => ton_uninitialized_seqno(state["status"].as_str()),
            None => Ok(0),
        }
    }

    pub(crate) async fn ton_seqno(&self, endpoints: &[String], owner: &str) -> Result<u32> {
        let mut last = None;
        let mut seqno = None;
        for endpoint in endpoints.iter().take(2) {
            match self.ton_seqno_at(endpoint, owner).await {
                Ok(value) => seqno = Some(seqno.map_or(value, |previous: u32| previous.max(value))),
                Err(error) => last = Some(error),
            }
        }
        seqno.ok_or_else(|| last.unwrap_or_else(|| invalid("TON seqno read failed")))
    }

    pub(crate) async fn ton_transfer_expired(
        &self,
        endpoints: &[String],
        owner: &str,
        boc: &[u8],
    ) -> Result<bool> {
        let (valid_until, seqno) = super::super::temp_wallet::ton::message_validity(boc)?;
        if Utc::now().timestamp() < i64::from(valid_until) + FINALITY_SECONDS || endpoints.len() < 2
        {
            return Ok(false);
        }
        // A wallet that advanced might have executed this exact envelope. Only
        // discard it when both readers still see a seqno it could not consume.
        for endpoint in endpoints.iter().take(2) {
            if self.ton_seqno_at(endpoint, owner).await? > seqno {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub(crate) async fn ton_token_balance(
        &self,
        endpoints: &[String],
        owner: &str,
        master: &str,
    ) -> Result<u128> {
        let expected = canonical_address(master).ok_or_else(|| invalid("invalid jetton master"))?;
        let mut last = None;
        for endpoint in endpoints.iter().take(2) {
            if Self::is_toncenter(endpoint) {
                match self.toncenter_token_balance(endpoint, owner, master).await {
                    Ok(balance) => return Ok(balance),
                    Err(error) => {
                        last = Some(error);
                        continue;
                    }
                }
            }
            match self
                .ton_get(endpoint, &format!("/v2/accounts/{owner}/jettons"))
                .await
            {
                Ok(Some(body)) => {
                    let entry = body["balances"]
                        .as_array()
                        .ok_or_else(|| invalid("TON jetton balances missing"))?
                        .iter()
                        .find(|balance| {
                            address(&balance["jetton"])
                                .and_then(canonical_address)
                                .as_deref()
                                == Some(expected.as_str())
                        });
                    let Some(entry) = entry else {
                        return Ok(0);
                    };
                    // The account endpoint reports native TON, not jetton units.
                    return number(&entry["balance"])
                        .map_err(|_| invalid("TON jetton balance is malformed"));
                }
                Ok(None) => return Ok(0),
                Err(error) => last = Some(error),
            }
        }
        Err(last.unwrap_or_else(|| invalid("no TON endpoint configured for balance reads")))
    }

    async fn ton_transaction(&self, endpoint: &str, hash: &str) -> Result<Option<Value>> {
        self.ton_get(
            endpoint,
            &format!("/v2/blockchain/messages/{hash}/transaction"),
        )
        .await
    }

    fn ton_address_value(value: &Value) -> Option<&str> {
        value.as_str().or_else(|| value["address"].as_str())
    }

    fn tonapi_receipt(transaction: &Value) -> Option<bool> {
        Some(transaction["success"].as_bool()? && transaction["aborted"].as_bool() != Some(true))
    }

    /// Recent transactions of one account, in both endpoint dialects.
    async fn toncenter_account_transactions(
        &self,
        endpoint: &str,
        owner: &str,
        hash: Option<&str>,
    ) -> Result<Vec<Value>> {
        let body: Value = self
            .ton_request(endpoint, || {
                let mut request = self
                    .http
                    .get(format!("{}/api/v3/transactions", Self::ton_base(endpoint)))
                    .query(&[("account", owner), ("limit", "32")]);
                if let Some(hash) = hash {
                    request = request.query(&[("hash", hash)]);
                }
                request
            })
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(body["transactions"].as_array().cloned().unwrap_or_default())
    }

    async fn tonapi_account_transactions(&self, endpoint: &str, owner: &str) -> Result<Vec<Value>> {
        let Some(body) = self
            .ton_get(
                endpoint,
                &format!("/v2/blockchain/accounts/{owner}/transactions?limit=32"),
            )
            .await?
        else {
            return Ok(Vec::new());
        };
        Ok(body["transactions"].as_array().cloned().unwrap_or_default())
    }

    async fn ton_wallet_transaction(
        &self,
        endpoint: &str,
        reference: &str,
        owner: &str,
        boc: Option<&[u8]>,
    ) -> Result<Option<Value>> {
        let owner_raw =
            canonical_address(owner).ok_or_else(|| invalid("invalid TON wallet address"))?;
        let normalized = boc
            .map(super::super::temp_wallet::ton::message_hash)
            .transpose()?;
        let body_hash = boc
            .map(super::super::temp_wallet::ton::message_body_hash)
            .transpose()?;
        let center = Self::is_toncenter(endpoint);
        let reference = normalized.as_deref().unwrap_or(reference);
        let found = if center {
            self.toncenter_transaction(endpoint, reference).await
        } else {
            self.ton_transaction(endpoint, reference).await
        };
        let matches_owner = |transaction: &Value| {
            Self::ton_address_value(&transaction["account"])
                .and_then(canonical_address)
                .as_deref()
                == Some(owner_raw.as_str())
        };
        let matches = |transaction: &Value| {
            matches_owner(transaction)
                && ton_incoming_matches(&transaction["in_msg"], reference, body_hash.as_deref())
        };
        if let Ok(Some(transaction)) = found {
            if matches(&transaction) || (boc.is_none() && matches_owner(&transaction)) {
                return Ok(Some(transaction));
            }
        }
        // A QR payer can copy the wallet transaction ID from an explorer.
        // It differs from the incoming message ID returned by a connector.
        // Stored BOCs must still match their signed message or body.
        if boc.is_none() {
            let hash = reference.strip_prefix("0x").unwrap_or(reference);
            let by_hash = if center {
                self.toncenter_account_transactions(endpoint, owner, Some(hash))
                    .await
                    .map(|rows| rows.into_iter().next())
            } else {
                self.ton_get(endpoint, &format!("/v2/blockchain/transactions/{hash}"))
                    .await
            };
            if let Ok(Some(tx)) = by_hash {
                if matches_owner(&tx) && ton_hash_matches(&tx["hash"], hash) {
                    return Ok(Some(tx));
                }
            }
        }
        if let Some(body_hash) = body_hash.as_deref().filter(|_| center) {
            if let Ok(transactions) = self
                .toncenter_transactions_by_message(endpoint, "body_hash", body_hash)
                .await
            {
                if let Some(transaction) = transactions.into_iter().find(matches) {
                    return Ok(Some(transaction));
                }
            }
        }
        let history = if center {
            self.toncenter_account_transactions(endpoint, owner, None)
                .await?
        } else {
            self.tonapi_account_transactions(endpoint, owner).await?
        };
        Ok(history.into_iter().find(matches))
    }

    /// The sender's wallet may accept the external message but skip sending
    /// its internal transfer. Require an outgoing message as well.
    pub(crate) async fn ton_message_confirmed(
        &self,
        endpoints: &[String],
        hash: &str,
        owner: &str,
        boc: Option<&[u8]>,
        native_recipient: Option<&str>,
    ) -> Result<Option<bool>> {
        if endpoints.len() < 2 {
            return Err(invalid("two independent TON endpoints required"));
        }
        let native_recipient = native_recipient
            .map(|recipient| {
                canonical_address(recipient).ok_or_else(|| invalid("invalid TON gas recipient"))
            })
            .transpose()?;
        let mut agreed = None;
        for endpoint in endpoints.iter().take(2) {
            let Some(transaction) = self
                .ton_wallet_transaction(endpoint, hash, owner, boc)
                .await?
            else {
                return Ok(None);
            };
            let Some(receipt) = Self::finalized_ton_wallet_receipt(
                &transaction,
                Self::is_toncenter(endpoint),
                Utc::now().timestamp(),
            ) else {
                return Ok(None);
            };
            if let Some(recipient) = native_recipient.as_deref().filter(|_| receipt.1) {
                if !self
                    .ton_native_credit(endpoint, &transaction, recipient)
                    .await?
                {
                    return Ok(None);
                }
            }
            if agreed.is_some_and(|previous| previous != receipt) {
                return Err(invalid("independent TON wallet receipts disagree"));
            }
            agreed = Some(receipt);
        }
        Ok(agreed.map(|(_, success)| success))
    }

    async fn ton_native_credit(
        &self,
        endpoint: &str,
        sender_tx: &Value,
        recipient: &str,
    ) -> Result<bool> {
        let Some(hash) = sender_tx["out_msgs"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|message| {
                Self::ton_address_value(&message["destination"])
                    .and_then(canonical_address)
                    .as_deref()
                    == Some(recipient)
            })
            .and_then(|message| message["hash"].as_str())
        else {
            return Ok(false);
        };
        let center = Self::is_toncenter(endpoint);
        let delivery = if center {
            self.toncenter_transaction(endpoint, hash).await?
        } else {
            self.ton_transaction(endpoint, hash).await?
        };
        let Some(delivery) = delivery else {
            return Ok(false);
        };
        let (timestamp, credited, executed) = if center {
            (
                &delivery["now"],
                &delivery["description"]["credit_ph"]["credit"],
                delivery["description"]["aborted"].as_bool() == Some(false)
                    && Self::toncents_receipt(&delivery),
            )
        } else {
            (
                &delivery["utime"],
                &delivery["credit_phase"]["credit"],
                Self::tonapi_receipt(&delivery) == Some(true),
            )
        };
        let inbound = &delivery["in_msg"];
        // A non-bounceable transfer credits an undeployed wallet even when
        // the compute phase was skipped. Legacy bounceable transfers need
        // evidence that the recipient executed successfully.
        Ok(Self::ton_address_value(&delivery["account"])
            .and_then(canonical_address)
            .as_deref()
            == Some(recipient)
            && ton_hash_matches(&inbound["hash"], hash)
            && inbound["bounced"].as_bool() == Some(false)
            && (inbound["bounce"].as_bool() == Some(false) || executed)
            && number(credited).is_ok_and(|amount| amount > 0)
            && timestamp
                .as_i64()
                .is_some_and(|at| at <= Utc::now().timestamp() - FINALITY_SECONDS))
    }

    fn finalized_ton_wallet_receipt(tx: &Value, center: bool, now: i64) -> Option<(i64, bool)> {
        let (timestamp, success) = if center {
            (
                tx["now"].as_i64()?,
                tx["description"]["aborted"]
                    .as_bool()
                    .map(|_| Self::toncents_receipt(tx))?,
            )
        } else {
            (tx["utime"].as_i64()?, Self::tonapi_receipt(tx)?)
        };
        (timestamp <= now - FINALITY_SECONDS)
            .then_some((timestamp, success && !tx["out_msgs"].as_array()?.is_empty()))
    }

    pub(crate) async fn ton_jetton_wallet(
        &self,
        endpoint: &str,
        owner: &str,
        master: &str,
    ) -> Result<Option<String>> {
        if Self::is_toncenter(endpoint) {
            return self.toncenter_jetton_wallet(endpoint, owner, master).await;
        }
        let Some(body) = self
            .ton_get(endpoint, &format!("/v2/accounts/{owner}/jettons"))
            .await?
        else {
            return Ok(None);
        };
        let expected = canonical_address(master).ok_or_else(|| invalid("invalid jetton master"))?;
        let wallet = body["balances"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|balance| {
                address(&balance["jetton"])
                    .and_then(canonical_address)
                    .as_deref()
                    == Some(expected.as_str())
            })
            .and_then(|balance| address(&balance["wallet_address"]))
            .and_then(canonical_address);
        Ok(wallet)
    }

    fn ton_outgoing<'a>(tx: &'a Value, op: &str) -> Option<&'a Value> {
        tx["out_msgs"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|message| message["decoded_op_name"].as_str() == Some(op))
    }

    async fn ton_observed(
        &self,
        endpoint: &str,
        reference: &str,
        leg: &Leg,
        master: &str,
        boc: Option<&[u8]>,
    ) -> Result<Option<Evidence>> {
        if Self::is_toncenter(endpoint) {
            return self
                .toncenter_observed(endpoint, reference, leg, master, boc)
                .await;
        }
        let Some(sender_wallet) = self
            .ton_jetton_wallet(endpoint, &leg.sender, master)
            .await?
        else {
            return Ok(None);
        };
        let Some(wallet_tx) = self
            .ton_wallet_transaction(endpoint, reference, &leg.sender, boc)
            .await?
        else {
            return Ok(None);
        };
        let sender =
            canonical_address(&leg.sender).ok_or_else(|| invalid("invalid TON sender address"))?;
        let recipient = canonical_address(&leg.recipient)
            .ok_or_else(|| invalid("invalid TON recipient address"))?;
        let expected = amount::integer(&leg.transfer_amount)?;

        if canonical_address(address(&wallet_tx["account"]).unwrap_or_default()).as_deref()
            != Some(sender.as_str())
            || wallet_tx["in_msg"]["msg_type"].as_str() != Some("ext_in_msg")
        {
            return Err(invalid("TON handoff is not a signed wallet transaction"));
        }
        let Some(transfer) = Self::ton_outgoing(&wallet_tx, "jetton_transfer") else {
            return Ok(None);
        };
        if Self::ton_address_value(&transfer["decoded_body"]["destination"])
            .and_then(canonical_address)
            .as_deref()
            != Some(recipient.as_str())
            || body_amount(transfer) != Some(expected)
        {
            return Err(invalid(
                "TON jetton transfer differs from the authorized leg",
            ));
        }
        let Some(transfer_hash) = transfer["hash"].as_str() else {
            return Ok(None);
        };
        let Some(transfer_tx) = self.ton_transaction(endpoint, transfer_hash).await? else {
            return Ok(None);
        };
        if canonical_address(address(&transfer_tx["account"]).unwrap_or_default()).as_deref()
            != Some(sender_wallet.as_str())
            || transfer_tx["in_msg"]["decoded_op_name"].as_str() != Some("jetton_transfer")
            || Self::ton_address_value(&transfer_tx["in_msg"]["decoded_body"]["destination"])
                .and_then(canonical_address)
                .as_deref()
                != Some(recipient.as_str())
            || body_amount(&transfer_tx["in_msg"]) != Some(expected)
        {
            return Err(invalid(
                "TON jetton wallet transaction differs from the authorized leg",
            ));
        }
        let Some(internal) = Self::ton_outgoing(&transfer_tx, "jetton_internal_transfer") else {
            return Ok(None);
        };
        if Self::ton_address_value(&internal["decoded_body"]["from"])
            .and_then(canonical_address)
            .as_deref()
            != Some(sender.as_str())
            || body_amount(internal) != Some(expected)
        {
            return Err(invalid(
                "TON internal jetton transfer differs from the authorized leg",
            ));
        }
        let Some(internal_hash) = internal["hash"].as_str() else {
            return Ok(None);
        };
        let Some(recipient_tx) = self.ton_transaction(endpoint, internal_hash).await? else {
            return Ok(None);
        };
        let Some(recipient_wallet) = self
            .ton_jetton_wallet(endpoint, &leg.recipient, master)
            .await?
        else {
            return Ok(None);
        };
        if canonical_address(address(&recipient_tx["account"]).unwrap_or_default()).as_deref()
            != Some(recipient_wallet.as_str())
            || recipient_tx["in_msg"]["decoded_op_name"].as_str()
                != Some("jetton_internal_transfer")
            || body_amount(&recipient_tx["in_msg"]) != Some(expected)
        {
            return Err(invalid(
                "TON recipient jetton transaction differs from the authorized leg",
            ));
        }

        let times: Vec<i64> = [&wallet_tx, &transfer_tx, &recipient_tx]
            .iter()
            .map(|tx| {
                tx["utime"]
                    .as_i64()
                    .ok_or_else(|| invalid("TON time is missing"))
            })
            .collect::<Result<_>>()?;
        let included = *times
            .iter()
            .min()
            .ok_or_else(|| invalid("TON trace is empty"))?;
        let finalized = times
            .iter()
            .max()
            .is_some_and(|last| Utc::now().timestamp() - *last >= FINALITY_SECONDS);
        let successful = wallet_tx["success"].as_bool() == Some(true)
            && wallet_tx["aborted"].as_bool() != Some(true)
            && transfer_tx["success"].as_bool() == Some(true)
            && recipient_tx["success"].as_bool() == Some(true);
        Ok(Some(Evidence {
            chain: "ton".into(),
            identity: wallet_tx["hash"].as_str().unwrap_or(reference).to_string(),
            leg: leg.clone(),
            included_at: Utc
                .timestamp_opt(included, 0)
                .single()
                .ok_or_else(|| invalid("invalid TON trace time"))?,
            canonical: true,
            finalized,
            successful,
            raw: json!({
                "provider": "ton",
                "wallet_transaction": wallet_tx,
                "transfer_transaction": transfer_tx,
                "recipient_transaction": recipient_tx,
            }),
        }))
    }

    pub(crate) async fn ton_evidence(
        &self,
        reference: &str,
        leg: &Leg,
        master: &str,
        endpoints: &[String],
    ) -> Result<Option<Evidence>> {
        self.ton_evidence_for_message(reference, leg, master, endpoints, None)
            .await
    }

    pub(crate) async fn ton_evidence_for_message(
        &self,
        reference: &str,
        leg: &Leg,
        master: &str,
        endpoints: &[String],
        boc: Option<&[u8]>,
    ) -> Result<Option<Evidence>> {
        if wallet::unhex(reference)?.len() != 32 {
            return Err(invalid("invalid TON message reference"));
        }
        if endpoints.len() < 2 {
            return Err(invalid("two independent TON endpoints required"));
        }
        if crate::route_execution::validate_otc_wallet_address("ton", master).is_err() {
            return Err(invalid("invalid jetton master"));
        }
        let mut readings = Vec::new();
        for endpoint in endpoints.iter().take(2) {
            let Some(evidence) = self
                .ton_observed(endpoint, reference, leg, master, boc)
                .await?
            else {
                return Ok(None);
            };
            readings.push(evidence);
        }
        let first = readings.remove(0);
        // TonAPI reports hashes as hex and toncenter as base64, so the two
        // readings are compared on the facts both of them derive from chain
        // state: when the transfer landed and whether it succeeded. Each
        // provider already checks the amount and destination against the leg.
        let core = |evidence: &Evidence| {
            json!({
                "included_at": evidence.included_at,
                "finalized": evidence.finalized,
                "successful": evidence.successful,
                "amount": evidence.leg.transfer_amount,
                "recipient": evidence.leg.recipient,
            })
        };
        if readings.iter().any(|reading| core(reading) != core(&first)) {
            return Err(invalid("independent TON readings disagree"));
        }
        Ok(Some(first))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ton_addresses_compare_in_raw_form() {
        let raw = "0:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        assert_eq!(canonical_address(raw).as_deref(), Some(raw));
        let friendly = "UQAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAJKZ";
        assert_eq!(
            canonical_address(friendly).as_deref(),
            Some("0:0000000000000000000000000000000000000000000000000000000000000000")
        );
    }

    #[test]
    fn ton_body_amounts_are_quantum_strings() {
        let message = json!({"decoded_body": {"amount": "1000000"}});
        assert_eq!(body_amount(&message), Some(1_000_000));
        assert_eq!(body_amount(&json!({"decoded_body": {}})), None);
    }

    #[test]
    fn tonapi_reads_contract_seqno_without_defaulting_an_active_wallet_to_zero() {
        assert_eq!(
            tonapi_seqno(&json!({"decoded": {"seqno": 37}})).unwrap(),
            37
        );
        assert_eq!(
            tonapi_seqno(&json!({"stack": [{"num": "0x25"}]})).unwrap(),
            37
        );
        assert!(tonapi_seqno(&json!({"status": "active", "balance": 500_000_000})).is_err());
        assert!(ton_uninitialized_seqno(Some("active")).is_err());
        assert_eq!(ton_uninitialized_seqno(Some("uninit")).unwrap(), 0);
    }

    #[test]
    fn ton_confirms_only_the_signed_inbound_and_a_finalized_wallet_receipt() {
        let hash = "aa".repeat(32);
        let body = "bb".repeat(32);
        let indexed_body = base64::engine::general_purpose::STANDARD.encode([0xbb; 32]);
        assert!(ton_incoming_matches(
            &json!({"hash_norm": hash}),
            &hash,
            Some(&body)
        ));
        assert!(ton_incoming_matches(
            &json!({"message_content": {"hash": indexed_body}}),
            &hash,
            Some(&body)
        ));
        assert!(!ton_incoming_matches(
            &json!({"hash": "cc".repeat(32)}),
            &hash,
            Some(&body)
        ));

        let tonapi = json!({"utime": 1000, "success": true, "aborted": false, "out_msgs": [{}]});
        let center = json!({"now": 1000, "description": {"aborted": false}, "out_msgs": [{}]});
        assert_eq!(
            Service::finalized_ton_wallet_receipt(&tonapi, false, 1299),
            None
        );
        assert_eq!(
            Service::finalized_ton_wallet_receipt(&tonapi, false, 1300),
            Some((1000, true))
        );
        assert_eq!(
            Service::finalized_ton_wallet_receipt(&center, true, 1300),
            Some((1000, true))
        );
        let skipped = json!({"utime": 1000, "success": true, "aborted": false, "out_msgs": []});
        assert_eq!(
            Service::finalized_ton_wallet_receipt(&skipped, false, 1300),
            Some((1000, false))
        );
    }

    #[test]
    fn ton_retry_delay_honors_retry_after_and_caps_backoff() {
        assert_eq!(ton_retry_after("2"), Some(Duration::from_secs(2)));
        assert_eq!(ton_retry_delay(1, Some("3")), Duration::from_secs(3));
        assert_eq!(ton_retry_delay(1, Some("0")), Duration::from_millis(100));
        assert_eq!(ton_retry_delay(1, None), Duration::from_millis(500));
        assert_eq!(
            ton_retry_delay(20, None),
            Duration::from_millis(TON_RETRY_MAX_MS)
        );
    }

    #[tokio::test]
    async fn ton_pacer_spaces_one_endpoint_without_blocking_another() {
        let pacer = TonPacer::new(Duration::from_millis(60));
        let started = tokio::time::Instant::now();
        tokio::join!(
            pacer.wait("https://ton.example"),
            pacer.wait("https://ton.example"),
            pacer.wait("https://ton.example")
        );
        assert!(started.elapsed() >= Duration::from_millis(100));
        let other = tokio::time::Instant::now();
        pacer.wait("https://other.example").await;
        assert!(other.elapsed() < Duration::from_millis(50));
    }
}
