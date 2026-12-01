//! NEAR direct settlement readers and RPC helpers.
use super::super::error::{invalid, Result};
use serde_json::{json, Value};

impl super::super::Service {
    async fn near_read(&self, endpoint: &str, body: Value) -> Result<Value> {
        let response: Value = self
            .http
            .post(endpoint)
            .json(&body)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        if response.get("error").is_some() {
            return Err(invalid("NEAR RPC failed"));
        }
        Ok(response)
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
            match self.near_read(endpoint, body).await {
                Ok(value) => {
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
                    let result = value["result"]["result"]
                        .as_array()
                        .ok_or_else(|| invalid("NEAR ft_balance_of missing"))?;
                    let bytes: Vec<u8> = result
                        .iter()
                        .filter_map(|v| v.as_u64().map(|n| n as u8))
                        .collect();
                    let s = String::from_utf8(bytes)
                        .map_err(|_| invalid("invalid NEAR balance bytes"))?;
                    let s = s.trim_matches('"').trim_matches(char::from(0));
                    // result is JSON string
                    let parsed: Value =
                        serde_json::from_str(s.trim()).unwrap_or(Value::String(s.to_string()));
                    let amount_str = parsed.as_str().unwrap_or(s.trim());
                    return amount_str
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
                    let nonce = value["result"]["nonce"]
                        .as_u64()
                        .ok_or_else(|| invalid("NEAR access key nonce missing"))?;
                    return Ok(nonce);
                }
                Err(error) => last = Some(error),
            }
        }
        Err(last.unwrap_or_else(|| invalid("NEAR access key nonce fetch failed")))
    }
}

fn base64_encode(value: &Value) -> String {
    use base64::Engine;
    let bytes = serde_json::to_vec(value).unwrap_or_default();
    base64::engine::general_purpose::STANDARD.encode(bytes)
}
