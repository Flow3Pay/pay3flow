//! One restricted function-call key, no account with transfer authority.
//! The escrow independently enforces recipients, fees, credits and transitions.
use super::*;
use near_api_types::{
    crypto::{public_key::ED25519PublicKey, secret_key::ED25519SecretKey},
    transaction::{actions::FunctionCallAction, SignedTransaction, Transaction, TransactionV0},
    AccountId, Action, CryptoHash, NearGas, NearToken, PublicKey, SecretKey,
};

impl Service {
    pub(super) async fn deployment(&self) -> Result<Value> {
        let direct = self.vault_account(false)?;
        let swap = self.vault_account(true)?;
        let cfg = self.vault_view(direct, "config", json!({})).await?;
        let pair = self.vault_view(swap, "config", json!({})).await?;
        if cfg["version"] != 5
            || cfg["swap"] != swap
            || pair["version"] != 5
            || pair["escrow"] != direct
            || cfg["fee_recipient"]
                != *self.cfg.fee_recipients.get("near").ok_or(Error::Disabled)?
        {
            return Err(invalid("wrong Intents deployment"));
        }
        Ok(cfg)
    }

    pub(in crate::otc) async fn vault_command(&self, request: Value) -> Result<()> {
        let endpoints = self
            .cfg
            .p2p_chain_endpoints("near")
            .ok_or(Error::Disabled)?;
        let account = self.vault_account(false)?;
        let id = account
            .parse::<AccountId>()
            .map_err(|_| invalid("invalid vault"))?;
        let seed: [u8; 32] = STANDARD
            .decode(self.cfg.command_key.as_deref().ok_or(Error::Disabled)?)
            .ok()
            .and_then(|s| s.try_into().ok())
            .ok_or(Error::Disabled)?;
        let public = ed25519_dalek::SigningKey::from_bytes(&seed)
            .verifying_key()
            .to_bytes();
        let key = format!("ed25519:{}", bs58::encode(public).into_string());
        let mut nonce = 0;
        for endpoint in endpoints.iter().take(2) {
            let rpc = json!({"jsonrpc":"2.0","id":1,"method":"query","params":{
                "request_type":"view_access_key","finality":"final","account_id":account,"public_key":key}});
            let response = self.near_read(endpoint, rpc).await?;
            let result = &response["result"];
            let permission = &result["permission"]["FunctionCall"];
            if permission["receiver_id"] != account
                || permission["method_names"] != json!(["command"])
            {
                return Err(invalid("OTC requires a command-only NEAR access key"));
            }
            nonce = nonce.max(result["nonce"].as_u64().ok_or(Error::Unavailable)?);
        }
        let transaction = Transaction::V0(TransactionV0 {
            signer_id: id.clone(),
            receiver_id: id,
            public_key: PublicKey::ED25519(ED25519PublicKey(public)),
            nonce: nonce.checked_add(1).ok_or(Error::Unavailable)?,
            block_hash: CryptoHash(self.near_recent_block_hash(endpoints).await?),
            actions: vec![Action::FunctionCall(Box::new(FunctionCallAction {
                method_name: "command".into(),
                args: serde_json::to_vec(&request)?,
                gas: NearGas::from_tgas(160),
                deposit: NearToken::from_yoctonear(0),
            }))],
        });
        let secret = SecretKey::ED25519(ED25519SecretKey::from_secret_key(seed));
        let signed = SignedTransaction::new(secret.sign(transaction.get_hash()), transaction);
        let encoded = STANDARD.encode(borsh::to_vec(&signed).map_err(|_| Error::Unavailable)?);
        let rpc = json!({"jsonrpc":"2.0","id":1,"method":"broadcast_tx_commit","params":[encoded]});
        for endpoint in endpoints.iter().take(2) {
            if let Ok(response) = self.near_read(endpoint, rpc.clone()).await {
                let result = &response["result"];
                if result["status"]["SuccessValue"].is_string() {
                    tracing::debug!(op=?request["op"],hash=?result["transaction"]["hash"],"otc.intents.submitted");
                    return Ok(());
                }
                tracing::debug!(op=?request["op"],status=?result["status"],"otc.intents.command_failed");
            }
        }
        Err(Error::Unavailable)
    }

    pub(super) async fn relay_action(
        &self,
        body: &Value,
        order: &Value,
        reference: Option<&str>,
    ) -> Result<()> {
        let phase = order["phase"].as_str().unwrap_or_default();
        let id = &body["vault_order"];
        let mut request = match phase {
            "" if order.is_null() => json!({"op":"lock","terms":body["vault_terms"]}),
            "Matched" if reference.is_some() => json!({"op":"release","receipt":reference}),
            "Pricing"
                if order["refund"] == false
                    && reference.is_none()
                    && order["fill_deadline"]
                        .as_u64()
                        .is_some_and(|n| n <= Utc::now().timestamp() as u64) =>
            {
                json!({"op":"cancel_unfilled"})
            }
            "Pricing" => {
                json!({"op":"route","quote":self.withdrawal_quote(body,order["refund"]==true).await?})
            }
            "Returning" | "Bridging" => {
                json!({"op":"delivered","receipt":self.delivery_receipt(body,order).await?})
            }
            "PayoutDue" | "RefundDue" | "FeeDue" | "CostsDue" => json!({"op":"progress"}),
            _ => return Ok(()),
        };
        request["id"] = id.clone();
        self.vault_command(request).await
    }
}
