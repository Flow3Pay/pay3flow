//! The matcher is a courier. It cannot choose the signing key, change a
//! committed order or assert an external payment. Trust final vault reads,
//! never an HTTP acknowledgement or successful transaction submission.
use super::*;
use crate::otc::wallet;

impl Service {
    pub(super) async fn deployment(&self, swap: bool) -> Result<Value> {
        let vault = self.vault_account(swap)?;
        let cfg = self.vault_view(vault, "config", json!({})).await?;
        let canister = field(&cfg, "canister")?;
        let verifier = field(&cfg, "verifier")?;
        if cfg["version"] != 3
            || cfg["swap"] != swap
            || cfg["fee_recipient"]
                != *self.cfg.fee_recipients.get("near").ok_or(Error::Disabled)?
            || verifier.len() != 64
            || wallet::unhex(verifier)?.len() != 32
            || !(5..=63).contains(&canister.len())
            || !canister
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err(invalid("wrong Intents deployment"));
        }
        Ok(cfg)
    }

    pub(in crate::otc) async fn verifier_request(
        &self,
        swap: bool,
        mut request: Value,
    ) -> Result<()> {
        let cfg = self.deployment(swap).await?;
        if swap {
            let direct = self.deployment(false).await?;
            if direct["verifier"] != cfg["verifier"] || direct["canister"] != cfg["canister"] {
                return Err(invalid("different Intents verifiers"));
            }
        }
        let account = field(&cfg, "verifier")?;
        request["verifier"] = json!(account);
        let op = field(&request, "op")?.to_string();
        let submit = !matches!(op.as_str(), "register" | "bind");
        let endpoints = self
            .cfg
            .p2p_chain_endpoints("near")
            .ok_or(Error::Disabled)?;
        if submit {
            let key = format!(
                "ed25519:{}",
                bs58::encode(wallet::unhex(account)?).into_string()
            );
            let nonce = self.near_access_key_nonce(endpoints, account, &key).await?;
            request["nonce"] = json!(nonce.checked_add(1).ok_or(Error::Unavailable)?);
            request["block"] =
                json!(STANDARD.encode(self.near_recent_block_hash(endpoints).await?));
        }
        #[cfg(not(test))]
        let url = format!("https://{}.raw.icp0.io/verify", field(&cfg, "canister")?);
        #[cfg(test)]
        let url = format!("{}/verify", self.cfg.relay_origin);
        let token = self.cfg.verifier_token.as_deref().ok_or(Error::Disabled)?;
        let response = self
            .http
            .post(url)
            .bearer_auth(token)
            .json(&request)
            .timeout(std::time::Duration::from_secs(if submit {
                120
            } else {
                15
            }))
            .send()
            .await?;
        let result: Value = response.json().await?;
        if result["ok"] != true {
            tracing::debug!(%op,reason=?result["error"],"otc.intents.verification_pending");
            return Err(Error::Unavailable);
        }
        if submit {
            let bytes = STANDARD
                .decode(field(&result, "transaction")?)
                .map_err(|_| invalid("invalid signed transaction"))?;
            let hash = self.near_send_transaction(endpoints, &bytes).await?;
            tracing::debug!(%op,%hash,"otc.intents.submitted");
        }
        Ok(())
    }

    pub(super) async fn relay_action(
        &self,
        body: &Value,
        order: &Value,
        reference: Option<&str>,
    ) -> Result<()> {
        let phase = order["phase"].as_str().unwrap_or_default();
        let swap = body["vault_swap"] == true;
        let op = match phase {
            "" if order.is_null() => "lock",
            "Matched" if reference.is_some() => "release",
            "Returning" | "Bridging" => "delivered",
            "PayoutDue" if body["vault_terms"]["mirror"]["network"] != "near" => "route",
            "RefundDue" if body["vault_terms"]["network"] != "near" => "route",
            "Unconfirmed" | "PayoutDue" | "SolverDue" | "RefundDue" | "FeeDue" => "progress",
            "AwaitingFill" if swap => {
                if order["fill_deadline"].as_u64().ok_or(Error::Unavailable)?
                    <= Utc::now().timestamp() as u64
                {
                    "cancel_unfilled"
                } else {
                    let t = &body["vault_terms"];
                    let m = &t["mirror"];
                    let asset = pay3flow_wallets::intents_asset::token(
                        field(m, "network")?,
                        field(t, "symbol")?,
                    )
                    .ok_or(Error::RouteUnavailable)?;
                    let liquidity = self
                        .vault_view(
                            self.vault_account(true)?,
                            "liquidity",
                            json!({"asset":asset}),
                        )
                        .await?;
                    if amount::integer(liquidity.as_str().ok_or(Error::Unavailable)?)?
                        < units(m, "output")?
                    {
                        return Ok(());
                    }
                    "progress"
                }
            }
            _ => return Ok(()),
        };
        let refund = matches!(phase, "RefundDue" | "Returning")
            || (op == "lock" && body["vault_terms"]["mirror"].is_null());
        let account = match op {
            "lock" | "route" => self.withdrawal_quote(body, refund).await?,
            "delivered" => json!(field(&order["route"], "account")?),
            _ => Value::Null,
        };
        self.verifier_request(
            swap,
            json!({"op":op,"id":body["vault_order"],"terms":body["vault_terms"],
            "receipt":reference,"refund":refund,"account":account}),
        )
        .await
    }
}
