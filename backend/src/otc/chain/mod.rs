pub(crate) mod ethereum;
pub(crate) mod everscale;
pub(crate) mod near;
pub(crate) mod solana;
pub(crate) mod ton;
pub(crate) mod tron;
use super::{
    error::{invalid, Result},
    temp_wallet::{self, EvmTransfer, WalletMaterial},
    wallet, Service,
};
use serde_json::{json, Value};

/// Doubles the base fee and adds the tip, which survives about six full blocks
/// of base-fee growth before the transaction is underpriced.
fn fee_cap(base: u128, priority: u128) -> Result<u128> {
    base.checked_mul(2)
        .and_then(|fee| fee.checked_add(priority))
        .ok_or_else(|| invalid("Ethereum fee cap overflow"))
}

fn address_bytes(value: &str) -> Result<[u8; 20]> {
    wallet::unhex(value)?
        .as_slice()
        .try_into()
        .map_err(|_| invalid("invalid Ethereum address"))
}

/// A public RPC answering 429 or 5xx says nothing about the chain. Retrying the
/// read is what keeps a throttled provider from being recorded as a failed
/// settlement attempt.
const RPC_ATTEMPTS: u32 = 6;

fn transient(status: reqwest::StatusCode) -> bool {
    status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error()
}

pub(crate) fn number(value: &Value) -> Result<u128> {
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

pub(crate) fn evm_transaction_hash(raw: &[u8]) -> String {
    let hash = alloy::primitives::keccak256(raw);
    format!("0x{}", wallet::hex(hash.as_slice()))
}
/// One Ethereum contour: the RPC pair that reads it and its ERC-20 token.
/// The desk and peer settlement may point at different networks.
#[derive(Clone)]
pub(crate) struct EvmNet {
    pub rpcs: Vec<String>,
    pub chain_id: u64,
    pub usdt: String,
}
impl Service {
    pub(crate) fn desk_evm(&self) -> EvmNet {
        EvmNet {
            rpcs: self.cfg.ethereum_rpc.clone(),
            chain_id: self.cfg.ethereum_chain_id,
            usdt: self.cfg.usdt_contract.clone(),
        }
    }
    pub(crate) fn p2p_evm(&self) -> EvmNet {
        EvmNet {
            rpcs: self.cfg.p2p_rpc().to_vec(),
            chain_id: self.cfg.p2p_chain(),
            usdt: self.cfg.p2p_usdt().to_string(),
        }
    }
    /// Posts a JSON-RPC or GraphQL read, retrying transient throttling with a
    /// short linear backoff. The body is only parsed after a successful status.
    async fn rpc_post(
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
    async fn evm_read(&self, url: &str, method: &str, params: Value) -> Result<Value> {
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
    pub(crate) async fn evm_agree(
        &self,
        net: &EvmNet,
        method: &str,
        params: Value,
    ) -> Result<Value> {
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
    pub(crate) async fn evm_chain_matches(&self, net: &EvmNet) -> Result<()> {
        if number(&self.evm_agree(net, "eth_chainId", json!([])).await?)?
            != u128::from(net.chain_id)
        {
            return Err(invalid("wrong EVM network"));
        }
        Ok(())
    }
    /// Finalized heights legitimately differ while providers sit at different heads, so the
    /// most conservative reading is used instead of requiring agreement.
    pub(crate) async fn evm_finalized_height(&self, net: &EvmNet) -> Result<u128> {
        let mut height: Option<u128> = None;
        for url in net.rpcs.iter().take(2) {
            let block = self
                .evm_read(url, "eth_getBlockByNumber", json!(["finalized", false]))
                .await?;
            let seen = number(&block["number"])?;
            height = Some(height.map_or(seen, |current| current.min(seen)));
        }
        height.ok_or_else(|| invalid("no Ethereum RPC endpoint configured"))
    }
    /// Heads also differ between providers. The highest observed head is used so the
    /// lag guard stays conservative instead of failing on a one-block difference.
    pub(crate) async fn evm_head(&self, net: &EvmNet) -> Result<u128> {
        let mut head: Option<u128> = None;
        for url in net.rpcs.iter().take(2) {
            let seen = number(&self.evm_read(url, "eth_blockNumber", json!([])).await?)?;
            head = Some(head.map_or(seen, |current| current.max(seen)));
        }
        head.ok_or_else(|| invalid("no Ethereum RPC endpoint configured"))
    }
    /// A concrete finalized block tag shared by every provider. Reads pinned to the
    /// `finalized` tag can disagree while providers advance at different speeds.
    pub(crate) async fn evm_finalized_tag(&self, net: &EvmNet) -> Result<Value> {
        Ok(json!(format!(
            "0x{:x}",
            self.evm_finalized_height(net).await?
        )))
    }
    /// Pending nonces depend on which transactions each provider has admitted to its mempool.
    pub(crate) async fn evm_pending_nonce(&self, net: &EvmNet, address: &str) -> Result<u128> {
        let mut nonce: Option<u128> = None;
        for url in net.rpcs.iter().take(2) {
            let seen = number(
                &self
                    .evm_read(url, "eth_getTransactionCount", json!([address, "pending"]))
                    .await?,
            )?;
            nonce = Some(nonce.map_or(seen, |current| current.max(seen)));
        }
        nonce.ok_or_else(|| invalid("no Ethereum RPC endpoint configured"))
    }
    /// Broadcasts one already-signed EVM envelope. Sending is
    /// kept separate from signing so a caller persists the envelope before it
    /// can be retried.
    pub(crate) async fn evm_send_raw(&self, net: &EvmNet, raw: &[u8]) -> Result<String> {
        let expected = evm_transaction_hash(raw);
        let params = json!([format!("0x{}", wallet::hex(raw))]);
        let mut last = invalid("no Ethereum RPC endpoint configured");
        for url in net.rpcs.iter().take(2) {
            match self
                .evm_read(url, "eth_sendRawTransaction", params.clone())
                .await
            {
                Ok(hash)
                    if hash
                        .as_str()
                        .is_some_and(|hash| hash.eq_ignore_ascii_case(&expected)) =>
                {
                    return Ok(expected);
                }
                Ok(_) => last = invalid("Ethereum RPC returned a different transaction hash"),
                Err(error) => {
                    let message = error.to_string().to_ascii_lowercase();
                    if message.ends_with("already known")
                        || message.ends_with(": known transaction")
                        || message.contains(": known transaction:")
                    {
                        return Ok(expected);
                    }
                    last = error;
                }
            }
        }
        Err(last)
    }

    pub(crate) async fn evm_base_fee(&self, net: &EvmNet) -> Result<u128> {
        self.evm_upper_estimate(
            net,
            "eth_getBlockByNumber",
            json!(["latest", false]),
            |block| number(&block["baseFeePerGas"]),
        )
        .await
    }

    pub(crate) async fn evm_max_priority_fee(&self, net: &EvmNet) -> Result<u128> {
        self.evm_upper_estimate(net, "eth_maxPriorityFeePerGas", json!([]), number)
            .await
    }

    pub(crate) async fn evm_estimate_gas(
        &self,
        net: &EvmNet,
        from: &str,
        to: &str,
        data: &[u8],
        value: u128,
    ) -> Result<u128> {
        self.evm_upper_estimate(
            net,
            "eth_estimateGas",
            json!([{
                "from": from,
                "to": to,
                "data": format!("0x{}", wallet::hex(data)),
                "value": format!("0x{value:x}"),
            }]),
            number,
        )
        .await
    }

    async fn evm_upper_estimate(
        &self,
        net: &EvmNet,
        method: &str,
        params: Value,
        parse: fn(&Value) -> Result<u128>,
    ) -> Result<u128> {
        let [first, second, ..] = net.rpcs.as_slice() else {
            return Err(invalid("two independent Ethereum RPCs required"));
        };
        let (first, second) = tokio::try_join!(
            self.evm_read(first, method, params.clone()),
            self.evm_read(second, method, params),
        )?;
        Ok(parse(&first)?.max(parse(&second)?))
    }

    pub(crate) async fn evm_finalized_receipt(
        &self,
        net: &EvmNet,
        reference: &str,
    ) -> Result<Option<bool>> {
        let [first, second, ..] = net.rpcs.as_slice() else {
            return Err(invalid("two independent Ethereum RPCs required"));
        };
        let (first, second) = tokio::try_join!(
            self.evm_read(first, "eth_getTransactionReceipt", json!([reference])),
            self.evm_read(second, "eth_getTransactionReceipt", json!([reference])),
        )?;
        if first.is_null() || second.is_null() {
            return Ok(None);
        }
        let identity = |receipt: &Value| {
            receipt["transactionHash"]
                .as_str()
                .is_some_and(|identity| identity.eq_ignore_ascii_case(reference))
        };
        let (Some(first_block), Some(second_block)) =
            (first["blockHash"].as_str(), second["blockHash"].as_str())
        else {
            return Err(invalid("Ethereum RPC receipt is missing its block hash"));
        };
        let (height, status) = (number(&first["blockNumber"])?, number(&first["status"])?);
        if !identity(&first) || !identity(&second) {
            return Err(invalid(
                "Ethereum RPC receipt has a different transaction hash",
            ));
        }
        if !first_block.eq_ignore_ascii_case(second_block)
            || height != number(&second["blockNumber"])?
            || status != number(&second["status"])?
            || height > self.evm_finalized_height(net).await?
        {
            return Ok(None);
        }
        match status {
            0 => Ok(Some(false)),
            1 => Ok(Some(true)),
            _ => Err(invalid("Ethereum RPC receipt has an invalid status")),
        }
    }

    /// Builds and signs an ERC-20 transfer without broadcasting it. Callers
    /// that need crash-safe retries persist these bytes and their hash first.
    pub(crate) async fn evm_sign_temp_token_transfer(
        &self,
        material: &WalletMaterial,
        net: &EvmNet,
        token: &str,
        to: &str,
        amount: u128,
    ) -> Result<(Vec<u8>, u128)> {
        if amount == 0 {
            return Err(invalid("EVM transfer amount must be positive"));
        }
        self.evm_chain_matches(net).await?;
        let from = material.address()?;
        let token = wallet::address("ethereum", token)?;
        let to = wallet::address("ethereum", to)?;
        let calldata = temp_wallet::erc20_transfer_calldata(address_bytes(&to)?, amount);
        let gas = self
            .evm_estimate_gas(net, &from, &token, &calldata, 0)
            .await?;
        let gas_limit = gas.saturating_add(gas / 4);
        let priority = self.evm_max_priority_fee(net).await?;
        let max_fee = fee_cap(self.evm_base_fee(net).await?, priority)?;
        let nonce = self.evm_pending_nonce(net, &from).await?;
        let transfer = EvmTransfer {
            chain_id: net.chain_id,
            nonce: u64::try_from(nonce)
                .map_err(|_| invalid("Ethereum nonce exceeds the signing range"))?,
            gas_limit: u64::try_from(gas_limit)
                .map_err(|_| invalid("Ethereum gas estimate exceeds the signing range"))?,
            max_fee_per_gas: max_fee,
            max_priority_fee_per_gas: priority,
            to: address_bytes(&token)?,
            value: 0,
            calldata,
        };
        let gas_cost = gas_limit
            .checked_mul(max_fee)
            .ok_or_else(|| invalid("Ethereum gas cost exceeds the supported range"))?;
        Ok((material.sign_evm_transfer(&transfer)?, gas_cost))
    }

    /// Builds and signs a native-coin transfer from the treasury to a
    /// temporary wallet without broadcasting it. Gas funding persists these
    /// bytes and their hash before sending so an ambiguous response can be
    /// retried with the same transaction.
    pub(crate) async fn evm_sign_temp_native_transfer(
        &self,
        material: &WalletMaterial,
        net: &EvmNet,
        to: &str,
        value: u128,
    ) -> Result<Vec<u8>> {
        if value == 0 {
            return Err(invalid("EVM native transfer amount must be positive"));
        }
        self.evm_chain_matches(net).await?;
        let from = material.address()?;
        let to = wallet::address("ethereum", to)?;
        let gas = self.evm_estimate_gas(net, &from, &to, &[], value).await?;
        let gas_limit = gas.saturating_add(gas / 4);
        let priority = self.evm_max_priority_fee(net).await?;
        let max_fee = fee_cap(self.evm_base_fee(net).await?, priority)?;
        let nonce = self.evm_pending_nonce(net, &from).await?;
        let transfer = EvmTransfer {
            chain_id: net.chain_id,
            nonce: u64::try_from(nonce)
                .map_err(|_| invalid("Ethereum nonce exceeds the signing range"))?,
            gas_limit: u64::try_from(gas_limit)
                .map_err(|_| invalid("Ethereum gas estimate exceeds the signing range"))?,
            max_fee_per_gas: max_fee,
            max_priority_fee_per_gas: priority,
            to: address_bytes(&to)?,
            value,
            calldata: Vec::new(),
        };
        material.sign_evm_transfer(&transfer)
    }

    /// Only send to the platform EOA. Bound the value by the maximum
    /// possible transaction fee; unused EIP-1559 headroom stays as dust.
    pub(crate) async fn evm_sign_gas_return(
        &self,
        material: &WalletMaterial,
        net: &EvmNet,
        treasury: &str,
    ) -> Result<Option<Vec<u8>>> {
        self.evm_chain_matches(net).await?;
        let from = material.address()?;
        let balance = number(
            &self
                .evm_agree(net, "eth_getBalance", json!([from, "latest"]))
                .await?,
        )?;
        if balance == 0 {
            return Ok(None);
        }
        let priority = self.evm_max_priority_fee(net).await?;
        let cap = fee_cap(self.evm_base_fee(net).await?, priority)?;
        if balance <= 21_000u128.saturating_mul(cap) {
            return Ok(None);
        }
        let gas = self.evm_estimate_gas(net, &from, treasury, &[], 1).await?;
        let value = balance.saturating_sub(gas.saturating_mul(cap));
        if value == 0 {
            return Ok(None);
        }
        let transfer = EvmTransfer {
            chain_id: net.chain_id,
            nonce: self
                .evm_pending_nonce(net, &from)
                .await?
                .try_into()
                .map_err(|_| invalid("invalid EVM nonce"))?,
            gas_limit: gas
                .try_into()
                .map_err(|_| invalid("invalid EVM gas limit"))?,
            max_fee_per_gas: cap,
            max_priority_fee_per_gas: priority,
            to: address_bytes(treasury)?,
            value,
            calldata: Vec::new(),
        };
        material.sign_evm_transfer(&transfer).map(Some)
    }

    /// Publishes one already-signed external message to the Everscale network.
    /// Sending stays separate from signing so a caller persists the message
    /// hash before retrying an ambiguous broadcast.
    pub(crate) async fn ever_send_boc(&self, boc: &str) -> Result<()> {
        use base64::Engine as _;
        // Public Evercloud exposes no `sendMessage` mutation; it accepts an
        // external message as a request keyed by the message hash instead.
        let message = everscale_types::boc::Boc::decode_base64(boc)
            .map_err(|_| invalid("invalid EVER message BOC"))?;
        let hash = wallet::unhex(&message.repr_hash().to_string())?;
        let id = base64::engine::general_purpose::STANDARD.encode(hash);
        let expire_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| invalid("system clock is before the Unix epoch"))?
            .as_millis()
            .saturating_add(300_000) as f64;
        let payload = json!({
            "query": "mutation Post($requests:[Request!]){postRequests(requests:$requests)}",
            "variables": {"requests": [{"id": id, "body": boc, "expireAt": expire_at}]},
        });
        // A timeout may follow acceptance. Fail over with the same signed
        // bytes and request ID so either endpoint can relay only this message.
        for (index, endpoint) in self.cfg.everscale_graphql.iter().take(2).enumerate() {
            let mut request = self.http.post(endpoint).json(&payload);
            if let Some(authorization) = &self.cfg.everscale_graphql_authorization {
                request = request.header("Authorization", authorization);
            }
            let response = async {
                request
                    .send()
                    .await?
                    .error_for_status()?
                    .json::<Value>()
                    .await
            }
            .await;
            match response {
                Ok(body)
                    if body["errors"].is_null()
                        && body["data"]["postRequests"]
                            .as_array()
                            .is_some_and(|ids| !ids.is_empty()) =>
                {
                    return Ok(())
                }
                Ok(_) => tracing::debug!(index, "otc.ever.broadcast_rejected"),
                Err(error) => {
                    tracing::debug!(index, error=%error.without_url(), "otc.ever.broadcast_failed")
                }
            }
        }
        Err(invalid(
            "no Everscale endpoint acknowledged the external message",
        ))
    }

    /// Signs an EVER transfer without broadcasting. Callers persist the BOC
    /// before handing it to `ever_send_boc` so uncertain sends can be replayed.
    pub(crate) fn ever_sign_temp_transfer(
        &self,
        material: &WalletMaterial,
        to: &str,
        amount: u128,
    ) -> Result<(String, String)> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| invalid("system clock is before the Unix epoch"))?;
        let now_ms =
            u64::try_from(now.as_millis()).map_err(|_| invalid("EVER message time overflow"))?;
        let expire = u32::try_from(now.as_secs().saturating_add(600))
            .map_err(|_| invalid("EVER message expiry overflow"))?;
        let secret = material.ed25519_secret()?;
        super::everwallet::transfer(&secret, to, amount, now_ms, expire)
    }

    /// Signs and broadcasts an EVER transfer from a temporary wallet. The
    /// caller checks the balance and gas reserve first.
    pub(crate) async fn ever_temp_transfer(
        &self,
        material: &WalletMaterial,
        to: &str,
        amount: u128,
    ) -> Result<String> {
        let (hash, boc) = self.ever_sign_temp_transfer(material, to, amount)?;
        self.ever_send_boc(&boc).await?;
        Ok(hash)
    }

    pub(crate) async fn ever_agree(&self, query: &str, variables: Value) -> Result<Value> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fee_cap_leaves_room_for_base_fee_growth() {
        assert_eq!(fee_cap(10, 2).unwrap(), 22);
        assert_eq!(fee_cap(0, 0).unwrap(), 0);
        assert!(fee_cap(u128::MAX, 1).is_err());
    }

    #[test]
    fn addresses_are_exactly_twenty_bytes() {
        assert_eq!(
            address_bytes(&format!("0x{}", "a".repeat(40))).unwrap(),
            [0xaa; 20]
        );
        assert!(address_bytes(&format!("0x{}", "a".repeat(38))).is_err());
        assert!(address_bytes("0xzz").is_err());
    }
}
