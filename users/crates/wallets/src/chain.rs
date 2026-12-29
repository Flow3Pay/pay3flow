use super::{
    error::{invalid, Error, Result},
    Service,
};
use serde_json::{json, Value};
/// A public RPC answering 429 or 5xx says nothing about the chain. Retrying the
/// read is what keeps a throttled provider from being recorded as a failed
/// settlement attempt.
const RPC_ATTEMPTS: u32 = 6;

pub fn transient(status: reqwest::StatusCode) -> bool {
    status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error()
}

pub fn number(value: &Value) -> Result<u128> {
    if let Some(n) = value.as_u64() {
        return Ok(u128::from(n));
    }
    let value = value
        .as_str()
        .ok_or_else(|| invalid("chain amount is missing"))?;
    if let Some(hex) = value.strip_prefix("0x") {
        u128::from_str_radix(hex, 16).map_err(|_| invalid("chain amount overflow"))
    } else {
        value.parse().map_err(|_| invalid("invalid chain amount"))
    }
}

/// One Ethereum contour: the RPC pair that reads it and its ERC-20 token.
/// The desk and peer settlement may point at different networks.
#[derive(Clone)]
pub struct EvmNet {
    pub rpcs: Vec<String>,
    pub chain_id: u64,
    pub usdt: String,
}
impl Service {
    pub fn desk_evm(&self) -> EvmNet {
        EvmNet {
            rpcs: self.cfg.ethereum_rpc.clone(),
            chain_id: self.cfg.ethereum_chain_id,
            usdt: self.cfg.usdt_contract.clone(),
        }
    }
    pub fn p2p_evm(&self) -> EvmNet {
        EvmNet {
            rpcs: self.cfg.p2p_rpc().to_vec(),
            chain_id: self.cfg.p2p_chain(),
            usdt: self.cfg.p2p_usdt().to_string(),
        }
    }
    /// Posts a JSON-RPC or GraphQL read, retrying transient throttling with a
    /// short linear backoff. The body is only parsed after a successful status.
    pub async fn rpc_post(
        &self,
        url: &str,
        body: &Value,
        authorization: Option<&str>,
    ) -> Result<Value> {
        let mut attempt = 0;
        loop {
            attempt += 1;
            let mut request = self.http.post(url).json(body);
            if let Some(value) = authorization {
                request = request.header("Authorization", value);
            }
            let response = request.send().await?;
            if transient(response.status()) && attempt < RPC_ATTEMPTS {
                let delay_ms = (500u64 * (1u64 << (attempt - 1).min(4))).min(8000);
                tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
                continue;
            }
            return Ok(response.error_for_status()?.json().await?);
        }
    }
    pub async fn evm_read(&self, url: &str, method: &str, params: Value) -> Result<Value> {
        let query = json!({"jsonrpc":"2.0","id":1,"method":method,"params":params});
        let body = self.rpc_post(url, &query, None).await?;
        if body.get("error").is_some() || body.get("result").is_none() {
            let detail = body["error"]["message"]
                .as_str()
                .unwrap_or("unknown RPC error");
            return Err(invalid(&format!("Ethereum RPC failed: {detail}")));
        }
        Ok(body["result"].clone())
    }
    pub async fn evm_agree(&self, net: &EvmNet, method: &str, params: Value) -> Result<Value> {
        if net.rpcs.len() < 2 {
            return Err(invalid("two independent Ethereum RPCs required"));
        }
        let mut values = Vec::new();
        for url in net.rpcs.iter().take(2) {
            values.push(self.evm_read(url, method, params.clone()).await?);
        }
        if values[0] != values[1] {
            return Err(invalid("independent Ethereum RPC readings disagree"));
        }
        Ok(values.remove(0))
    }
    pub async fn evm_chain_matches(&self, net: &EvmNet) -> Result<()> {
        if number(&self.evm_agree(net, "eth_chainId", json!([])).await?)?
            != u128::from(net.chain_id)
        {
            return Err(invalid("wrong EVM network"));
        }
        Ok(())
    }
    pub async fn ever_agree(&self, query: &str, variables: Value) -> Result<Value> {
        if self.cfg.everscale_graphql.len() < 2 {
            return Err(invalid("two independent Everscale endpoints required"));
        }
        let mut values = Vec::new();
        for url in self.cfg.everscale_graphql.iter().take(2) {
            let body = self
                .rpc_post(
                    url,
                    &json!({"query":query,"variables":variables}),
                    self.cfg.everscale_graphql_authorization.as_deref(),
                )
                .await?;
            if body.get("errors").is_some() || body.get("data").is_none() {
                return Err(invalid("Everscale observer query failed"));
            }
            values.push(body["data"].clone());
        }
        if values[0] != values[1] {
            return Err(invalid("independent Everscale readings disagree"));
        }
        Ok(values.remove(0))
    }
}
impl Service {
    pub async fn near_read_raw(&self, endpoint: &str, body: Value) -> Result<Value> {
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

    pub async fn near_read(&self, endpoint: &str, body: Value) -> Result<Value> {
        let response = self.near_read_raw(endpoint, body).await?;
        if response.get("error").is_some() {
            return Err(invalid("NEAR RPC failed"));
        }
        Ok(response)
    }

    /// Require both configured observers to report this exact key as a
    /// full-access key before accepting a NEP-413 account proof.
    pub async fn near_full_access_key_matches(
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
}
