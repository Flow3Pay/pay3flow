//! NEAR direct settlement readers and RPC helpers.
use super::super::error::{invalid, Error, Result};
use super::super::model::{Evidence, Leg};
use chrono::{DateTime, TimeZone, Utc};
use serde_json::{json, Value};

pub(crate) fn reference_valid(reference: &str) -> bool {
    bs58::decode(reference)
        .into_vec()
        .is_ok_and(|bytes| bytes.len() == 32)
}

/// Instructions the payer's wallet needs to build a NEP-141 `ft_transfer`.
pub(crate) fn call(leg: &Leg, contract: &str) -> Value {
    json!({
        "family": "near",
        "contract": contract,
        "from": leg.sender,
        "to": leg.recipient,
        "amount": leg.transfer_amount,
        "decimals": 6,
        "gas": 30_000_000_000_000u64,
        "deposit": "1",
    })
}

impl super::super::Service {
    async fn near_read_raw(&self, endpoint: &str, body: Value) -> Result<Value> {
        let response: Value = self
            .http
            .post(endpoint)
            .json(&body)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(response)
    }

    async fn near_read(&self, endpoint: &str, body: Value) -> Result<Value> {
        let response = self.near_read_raw(endpoint, body).await?;
        if response.get("error").is_some() {
            return Err(invalid("NEAR RPC failed"));
        }
        Ok(response)
    }

    /// Require both configured observers to report this exact key as a
    /// full-access key before accepting a NEP-413 account proof.
    pub(crate) async fn near_full_access_key_matches(
        &self,
        endpoints: &[String],
        account: &str,
        public_key: &str,
    ) -> Result<bool> {
        if endpoints.len() < 2 {
            return Err(Error::Unavailable);
        }
        for endpoint in endpoints.iter().take(2) {
            let body = json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "query",
                "params": {
                    "request_type": "view_access_key",
                    "finality": "final",
                    "account_id": account,
                    "public_key": public_key
                }
            });
            let response = self
                .near_read_raw(endpoint, body)
                .await
                .map_err(|_| Error::Unavailable)?;
            if let Some(error) = response.get("error") {
                let name = error["cause"]["name"]
                    .as_str()
                    .or_else(|| error["data"].as_str())
                    .unwrap_or_default();
                if name.contains("UNKNOWN_ACCOUNT")
                    || name.contains("UNKNOWN_ACCESS_KEY")
                    || name.contains("ACCESS_KEY_NOT_FOUND")
                    || name.contains("does not exist")
                {
                    return Ok(false);
                }
                return Err(Error::Unavailable);
            }
            let permission = &response["result"]["permission"];
            let is_full_access =
                permission.as_str() == Some("FullAccess") || permission.get("FullAccess").is_some();
            if !is_full_access {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Reads a NEP-141 view function and decodes its JSON result.
    async fn near_call_json(
        &self,
        endpoints: &[String],
        contract: &str,
        method: &str,
        args: Value,
    ) -> Result<Option<Value>> {
        let mut last = None;
        for endpoint in endpoints.iter().take(2) {
            let body = json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "query",
                "params": {
                    "request_type": "call_function",
                    "finality": "final",
                    "account_id": contract,
                    "method_name": method,
                    "args_base64": base64_encode(&args)
                }
            });
            match self.near_read(endpoint, body).await {
                Ok(value) => {
                    let bytes = near_result_bytes(&value)?;
                    let text = String::from_utf8(bytes)
                        .map_err(|_| invalid("NEAR view result is not UTF-8"))?;
                    return Ok(Some(
                        serde_json::from_str(text.trim()).unwrap_or(Value::Null),
                    ));
                }
                Err(error) => last = Some(error),
            }
        }
        Err(last.unwrap_or_else(|| invalid("NEAR view call failed")))
    }

    /// `true` when the account already holds NEP-141 storage on the contract;
    /// a transfer to an unregistered account is rejected by the token.
    pub(crate) async fn near_storage_deposited(
        &self,
        endpoints: &[String],
        contract: &str,
        account: &str,
    ) -> Result<bool> {
        let Some(value) = self
            .near_call_json(
                endpoints,
                contract,
                "storage_balance_of",
                json!({"account_id": account}),
            )
            .await?
        else {
            return Ok(false);
        };
        let total = value["total"].as_str().unwrap_or("0");
        Ok(total.parse::<u128>().unwrap_or(0) > 0)
    }

    pub(crate) async fn near_storage_minimum(
        &self,
        endpoints: &[String],
        contract: &str,
    ) -> Result<u128> {
        let terms = self
            .near_call_json(endpoints, contract, "storage_balance_bounds", json!({}))
            .await?
            .ok_or_else(|| invalid("NEAR token storage bounds are missing"))?;
        let amount = super::number(&terms["min"])?;
        if amount == 0 {
            return Err(invalid("NEAR token storage minimum is zero"));
        }
        Ok(amount)
    }

    /// `None` while the hash is unknown, `Some(true)` once the transaction
    /// succeeded, `Some(false)` when it failed on chain.
    pub(crate) async fn near_transaction_confirmed(
        &self,
        endpoints: &[String],
        hash: &str,
        sender: &str,
    ) -> Result<Option<bool>> {
        let mut last = None;
        let mut pending = false;
        for endpoint in endpoints.iter().take(2) {
            let body = json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tx",
                "params": {"tx_hash": hash, "sender_account_id": sender, "wait_until": "NONE"}
            });
            match self.near_read_raw(endpoint, body).await {
                Ok(value) => {
                    if let Some(error) = value.get("error") {
                        let message = error["message"].as_str().unwrap_or_default();
                        let cause = error["cause"]["name"].as_str().unwrap_or_default();
                        if message.contains("UNKNOWN_TRANSACTION")
                            || cause.contains("UNKNOWN_TRANSACTION")
                            || message.contains("UnknownTransaction")
                        {
                            pending = true;
                            continue;
                        }
                        last = Some(invalid("NEAR transaction status failed"));
                        continue;
                    }
                    if value["result"]["final_execution_status"].as_str() != Some("FINAL") {
                        pending = true;
                        continue;
                    }
                    let status = &value["result"]["status"];
                    if status.get("SuccessValue").is_some() {
                        return Ok(Some(true));
                    }
                    if status.get("Failure").is_some() {
                        return Ok(Some(false));
                    }
                    pending = true;
                }
                Err(error) => last = Some(error),
            }
        }
        if pending {
            return Ok(None);
        }
        Err(last.unwrap_or_else(|| invalid("NEAR transaction status read failed")))
    }

    async fn near_block_time(&self, endpoint: &str, block_hash: &str) -> Result<DateTime<Utc>> {
        if block_hash.is_empty() {
            return Ok(Utc::now());
        }
        let body = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "block",
            "params": {"block_id": block_hash}
        });
        let value = self.near_read(endpoint, body).await?;
        let nanos = value["result"]["header"]["timestamp"]
            .as_u64()
            .ok_or_else(|| invalid("NEAR block timestamp is missing"))?;
        let seconds = i64::try_from(nanos / 1_000_000_000).unwrap_or(0);
        Ok(Utc
            .timestamp_opt(seconds, 0)
            .single()
            .unwrap_or_else(Utc::now))
    }

    /// Reads a finalized NEP-141 handoff. Two independent RPCs must agree on the
    /// sender, recipient, amount and outcome before the deposit is credited.
    pub(crate) async fn near_evidence(
        &self,
        reference: &str,
        leg: &Leg,
        contract: &str,
        endpoints: &[String],
    ) -> Result<Option<Evidence>> {
        if !reference_valid(reference) {
            return Err(invalid("invalid NEAR transaction hash"));
        }
        if endpoints.len() < 2 {
            return Err(invalid("two independent NEAR endpoints required"));
        }
        if contract.is_empty() {
            return Err(invalid("NEP-141 token contract is missing"));
        }
        let mut readings = Vec::new();
        for endpoint in endpoints.iter().take(2) {
            let body = json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tx",
                "params": [reference, leg.sender]
            });
            let response = self.near_read_raw(endpoint, body).await?;
            if let Some(error) = response.get("error") {
                let message = error["message"].as_str().unwrap_or_default();
                let cause = error["cause"]["name"].as_str().unwrap_or_default();
                if message.contains("UNKNOWN_TRANSACTION")
                    || cause.contains("UNKNOWN_TRANSACTION")
                    || message.contains("doesn't exist")
                {
                    return Ok(None);
                }
                return Err(invalid("NEAR transaction read failed"));
            }
            let tx = &response["result"];
            let transfer = near_ft_transfer(tx, leg, contract)?;
            let successful = tx["status"].get("SuccessValue").is_some();
            // Only a finalized execution credits a deposit; an executed but
            // unfinalized transaction is read again on the next tick.
            let finalized = tx["final_execution_status"]
                .as_str()
                .is_none_or(|status| status.starts_with("FINAL"));
            let block_hash = tx["transaction_outcome"]["block_hash"]
                .as_str()
                .unwrap_or_default();
            let included_at = self
                .near_block_time(endpoint, block_hash)
                .await
                .unwrap_or_else(|_| Utc::now());
            readings.push(Evidence {
                chain: "near".into(),
                identity: reference.to_string(),
                leg: leg.clone(),
                included_at,
                canonical: true,
                finalized,
                successful,
                raw: json!({
                    "provider": "near",
                    "transaction": tx,
                    "transfer": transfer,
                }),
            });
        }
        let first = readings.remove(0);
        let core = |evidence: &Evidence| {
            json!({
                "identity": evidence.identity,
                "successful": evidence.successful,
                "finalized": evidence.finalized,
                "transfer": evidence.raw["transfer"],
            })
        };
        if readings.iter().any(|reading| core(reading) != core(&first)) {
            return Err(invalid("independent NEAR readings disagree"));
        }
        Ok(Some(first))
    }

    /// Reads native NEAR balance (in yoctoNEAR) via view_account.
    pub(crate) async fn near_native_balance(
        &self,
        endpoints: &[String],
        owner: &str,
    ) -> Result<u128> {
        let mut last = None;
        for endpoint in endpoints.iter().take(2) {
            let body = json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "query",
                "params": {
                    "request_type": "view_account",
                    "finality": "final",
                    "account_id": owner
                }
            });
            match self.near_read_raw(endpoint, body).await {
                Ok(value) => {
                    if value.get("error").is_some() {
                        let name = value["error"]["cause"]["name"]
                            .as_str()
                            .or_else(|| value["error"]["data"].as_str())
                            .unwrap_or("");
                        if name.contains("UNKNOWN_ACCOUNT") || name.contains("does not exist") {
                            return Ok(0);
                        }
                        last = Some(invalid("NEAR RPC failed"));
                        continue;
                    }
                    let amount = value["result"]["amount"]
                        .as_str()
                        .ok_or_else(|| invalid("NEAR balance missing"))?;
                    return amount
                        .parse::<u128>()
                        .map_err(|_| invalid("invalid NEAR balance"));
                }
                Err(error) => last = Some(error),
            }
        }
        Err(last.unwrap_or_else(|| invalid("NEAR native balance read failed")))
    }

    /// Reads a NEP-141 token balance via ft_balance_of.
    pub(crate) async fn near_token_balance(
        &self,
        endpoints: &[String],
        contract: &str,
        owner: &str,
    ) -> Result<u128> {
        let mut last = None;
        for endpoint in endpoints.iter().take(2) {
            let body = json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "query",
                "params": {
                    "request_type": "call_function",
                    "finality": "final",
                    "account_id": contract,
                    "method_name": "ft_balance_of",
                    "args_base64": base64_encode(&json!({"account_id": owner}))
                }
            });
            match self.near_read(endpoint, body).await {
                Ok(value) => {
                    let bytes = near_result_bytes(&value)?;
                    let text = String::from_utf8(bytes)
                        .map_err(|_| invalid("invalid NEAR balance bytes"))?;
                    let text = text.trim().trim_matches('"');
                    return text
                        .parse::<u128>()
                        .map_err(|_| invalid("invalid NEAR token balance"));
                }
                Err(error) => last = Some(error),
            }
        }
        Err(last.unwrap_or_else(|| invalid("NEAR token balance read failed")))
    }

    /// Broadcasts a signed NEAR transaction (borsh bytes). Returns tx hash.
    pub(crate) async fn near_send_transaction(
        &self,
        endpoints: &[String],
        signed_tx: &[u8],
    ) -> Result<String> {
        use base64::Engine;
        let encoded = base64::engine::general_purpose::STANDARD.encode(signed_tx);
        let mut last = None;
        for endpoint in endpoints.iter().take(2) {
            let body = json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "broadcast_tx_commit",
                "params": [encoded]
            });
            match self.near_read(endpoint, body).await {
                Ok(value) => {
                    if let Some(hash) = value["result"]["transaction"]["hash"].as_str() {
                        return Ok(hash.to_string());
                    }
                    if let Some(hash) = value["result"]["transaction_outcome"]["id"].as_str() {
                        return Ok(hash.to_string());
                    }
                    return Err(invalid("NEAR broadcast returned no hash"));
                }
                Err(error) => last = Some(error),
            }
        }
        Err(last.unwrap_or_else(|| invalid("NEAR broadcast failed")))
    }

    /// Fetches a recent block hash for signing.
    pub(crate) async fn near_recent_block_hash(&self, endpoints: &[String]) -> Result<[u8; 32]> {
        let mut last = None;
        for endpoint in endpoints.iter().take(2) {
            let body = json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "block",
                "params": {"finality": "final"}
            });
            match self.near_read(endpoint, body).await {
                Ok(value) => {
                    let hash_str = value["result"]["header"]["hash"]
                        .as_str()
                        .ok_or_else(|| invalid("NEAR block hash missing"))?;
                    // NEAR block hash is base58
                    let bytes = bs58::decode(hash_str)
                        .into_vec()
                        .map_err(|_| invalid("invalid NEAR block hash"))?;
                    if bytes.len() != 32 {
                        return Err(invalid("NEAR block hash wrong length"));
                    }
                    let mut arr = [0u8; 32];
                    arr.copy_from_slice(&bytes);
                    return Ok(arr);
                }
                Err(error) => last = Some(error),
            }
        }
        Err(last.unwrap_or_else(|| invalid("NEAR block hash fetch failed")))
    }

    /// Reads access key nonce for an account.
    pub(crate) async fn near_access_key_nonce(
        &self,
        endpoints: &[String],
        account: &str,
        public_key: &str,
    ) -> Result<u64> {
        let mut last = None;
        let mut nonce = None;
        for endpoint in endpoints.iter().take(2) {
            let body = json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "query",
                "params": {
                    "request_type": "view_access_key",
                    "finality": "final",
                    "account_id": account,
                    "public_key": public_key
                }
            });
            match self.near_read(endpoint, body).await {
                Ok(value) => {
                    let seen = value["result"]["nonce"]
                        .as_u64()
                        .ok_or_else(|| invalid("NEAR access key nonce missing"))?;
                    nonce = Some(nonce.map_or(seen, |previous: u64| previous.max(seen)));
                }
                Err(error) => last = Some(error),
            }
        }
        nonce.ok_or_else(|| last.unwrap_or_else(|| invalid("NEAR access key nonce fetch failed")))
    }
}

/// The single `ft_transfer` in a NEAR transaction that matches the leg, or an
/// error when it is absent or ambiguous.
fn near_ft_transfer(tx: &Value, leg: &Leg, contract: &str) -> Result<Value> {
    let transaction = &tx["transaction"];
    if transaction["signer_id"].as_str() != Some(leg.sender.as_str())
        || transaction["receiver_id"].as_str() != Some(contract)
    {
        return Err(invalid(
            "NEAR transaction is not a handoff from the payer to the deal token",
        ));
    }
    let mut matched = 0usize;
    for action in transaction["actions"].as_array().into_iter().flatten() {
        let Some(call) = action.get("FunctionCall") else {
            continue;
        };
        if call["method_name"].as_str() != Some("ft_transfer") {
            continue;
        }
        let args = near_action_args(&call["args"])
            .ok_or_else(|| invalid("NEAR ft_transfer arguments are malformed"))?;
        if args["receiver_id"].as_str() != Some(leg.recipient.as_str())
            || args["amount"].as_str() != Some(leg.transfer_amount.as_str())
        {
            continue;
        }
        matched += 1;
    }
    if matched != 1 {
        return Err(invalid(
            "exact NEP-141 ft_transfer evidence missing or ambiguous",
        ));
    }
    Ok(json!({
        "sender": leg.sender,
        "recipient": leg.recipient,
        "contract": contract,
        "amount": leg.transfer_amount,
    }))
}

/// `ft_transfer` arguments, which the RPC returns base64-encoded.
fn near_action_args(value: &Value) -> Option<Value> {
    if value.is_object() {
        return Some(value.clone());
    }
    use base64::Engine;
    let encoded = value.as_str()?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// The JSON-RPC `result.result` array as raw bytes.
fn near_result_bytes(value: &Value) -> Result<Vec<u8>> {
    let result = value["result"]["result"]
        .as_array()
        .ok_or_else(|| invalid("NEAR view result is missing"))?;
    Ok(result
        .iter()
        .filter_map(|byte| byte.as_u64().map(|byte| byte as u8))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leg() -> Leg {
        Leg {
            chain: "near".into(),
            amount: "1000000".into(),
            transfer_amount: "1000000".into(),
            sender: "ab".repeat(32),
            recipient: "cd".repeat(32),
        }
    }

    fn transaction(value: &Leg) -> Value {
        use base64::Engine;
        let args = json!({"receiver_id": value.recipient, "amount": value.transfer_amount});
        let args =
            base64::engine::general_purpose::STANDARD.encode(serde_json::to_vec(&args).unwrap());
        json!({
            "final_execution_status": "FINAL",
            "status": {"SuccessValue": ""},
            "transaction": {
                "signer_id": value.sender,
                "receiver_id": "usdt.near",
                "actions": [{"FunctionCall": {
                    "method_name": "ft_transfer",
                    "args": args,
                    "gas": 30_000_000_000_000u64,
                    "deposit": "1",
                }}],
            },
            "transaction_outcome": {"block_hash": "11111111111111111111111111111111"},
        })
    }

    #[test]
    fn near_requires_exactly_one_matching_ft_transfer() {
        let value = leg();
        let tx = transaction(&value);
        assert!(near_ft_transfer(&tx, &value, "usdt.near").is_ok());
        let mut wrong = tx.clone();
        wrong["transaction"]["receiver_id"] = json!("usdc.near");
        assert!(near_ft_transfer(&wrong, &value, "usdt.near").is_err());
        let mut duplicated = tx.clone();
        let action = duplicated["transaction"]["actions"][0].clone();
        duplicated["transaction"]["actions"] = json!([action.clone(), action]);
        assert!(near_ft_transfer(&duplicated, &value, "usdt.near").is_err());
    }

    #[test]
    fn near_references_are_32_byte_base58_hashes() {
        assert!(reference_valid(&bs58::encode([1u8; 32]).into_string()));
        assert!(!reference_valid(&bs58::encode([1u8; 20]).into_string()));
        assert!(!reference_valid("not-base58"));
    }

    #[test]
    fn near_call_keeps_the_token_identity() {
        let value = call(&leg(), "usdt.near");
        assert_eq!(value["family"], "near");
        assert_eq!(value["contract"], "usdt.near");
        assert_eq!(value["amount"], "1000000");
    }
}

fn base64_encode(value: &Value) -> String {
    use base64::Engine;
    let bytes = serde_json::to_vec(value).unwrap_or_default();
    base64::engine::general_purpose::STANDARD.encode(bytes)
}
