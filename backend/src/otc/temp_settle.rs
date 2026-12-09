//! Settlement of stablecoin temporary wallets.
//!
//! Phase D/E: the payer's stablecoin lands on a platform wallet. The worker
//! pays the agreed net to the real payee (directly on the same network, or
//! through an exact-output NEAR Intents route for EVM outputs), withholds the
//! service fee, then recycles the address. EVM deals settle from the treasury
//! or the temporary wallet itself; Solana, NEAR and TON always pay from the
//! temporary wallet with its own signed NEP/SPL/jetton transfer, so no direct
//! payer-to-payee transfer is required on those networks.
use super::{
    amount,
    error::{invalid, Result},
    repo,
    temp_wallet::{self, WalletMaterial},
    Service,
};
use crate::route_engine::{Amount, Asset, NearQuoteRequest, NearSwapStatus};
use serde_json::{json, Value};

const FEE_SWEEP_THRESHOLD_UNITS: u128 = 1_000_000;
/// An EverWallet `sendTransaction` costs a few thousand nEver. The payer's
/// `p2p_ever_fee_reserve` is added to the deposit, but the receiving
/// transaction charges its own fee from that value, so the temporary wallet
/// never holds the reserve in full and must not be asked for it again.
const EVER_PAYOUT_FEE_ALLOWANCE_UNITS: u128 = 2_000_000;

impl Service {
    /// Reports whether every configured EVM custody route has an existing,
    /// readable treasury with the configured minimum native gas reserve.
    /// This is an observation only; it does not provision wallets or sign.
    /// Provisions one treasury wallet per configured custody network so its
    /// address exists, and can be funded, before the first deal needs gas.
    pub(crate) async fn bootstrap_treasuries(&self) {
        if !self.cfg.temp_wallets {
            return;
        }
        let client = match self.pool.get().await {
            Ok(client) => client,
            Err(error) => {
                tracing::warn!(error = %error, "otc.temp.treasury_bootstrap_pool_failed");
                return;
            }
        };
        for chain in self.cfg.temp_wallet_networks() {
            if let Err(error) = self.ensure_treasury(&client, &chain).await {
                tracing::warn!(chain, error = %error, "otc.temp.treasury_bootstrap_failed");
            }
        }
    }

    pub(crate) async fn temp_custody_readiness(&self) -> Value {
        if !self.cfg.temp_wallets {
            return json!({"enabled": false, "networks": {}});
        }
        let networks = [
            "ethereum",
            "polygon-pos",
            "avalanche-c",
            "solana",
            "near",
            "ton",
        ];
        let client = match self.pool.get().await {
            Ok(client) => client,
            Err(error) => {
                return json!({
                    "enabled": self.cfg.temp_wallets,
                    "networks": {},
                    "error": format!("treasury database unavailable: {error}"),
                });
            }
        };
        let mut status = serde_json::Map::new();
        let reserve = amount::units(&self.cfg.temp_gas_reserve, 18).unwrap_or(u128::MAX);
        let threshold = reserve.saturating_mul(2);
        for chain in networks {
            // Non-EVM chains use p2p_chain_rpcs, not p2p_evm_rpcs.
            let is_evm = chain != "solana" && chain != "near" && chain != "ton";
            let rpcs = if is_evm {
                self.cfg.p2p_evm_rpcs(chain)
            } else {
                self.cfg.p2p_chain_endpoints(chain)
            };
            let Some(rpcs) = rpcs.filter(|rpcs| rpcs.len() >= 2) else {
                status.insert(
                    chain.to_string(),
                    json!({"ready": false, "reason": "two independent RPC endpoints are not configured"}),
                );
                continue;
            };
            let treasury = match repo::temp_wallets::treasury(&client, chain).await {
                Ok(Some(treasury)) => treasury,
                Ok(None) => {
                    status.insert(
                        chain.to_string(),
                        json!({"ready": false, "reason": "treasury wallet has not been provisioned"}),
                    );
                    continue;
                }
                Err(error) => {
                    status.insert(
                        chain.to_string(),
                        json!({"ready": false, "reason": format!("treasury lookup failed: {error}")}),
                    );
                    continue;
                }
            };
            // Solana readiness: check native SOL balance.
            if chain == "solana" {
                let reading = self.solana_native_balance(&rpcs, &treasury.address).await;
                match reading {
                    Ok(balance) => {
                        let required = TokenChain::Solana.gas_reserve().saturating_mul(2);
                        status.insert(
                            chain.to_string(),
                            json!({
                                "ready": balance >= required,
                                "treasury_gas_ready": balance >= required,
                                "treasury_address": treasury.address,
                                "native_balance_lamports": balance.to_string(),
                                "required_native_balance_lamports": required.to_string(),
                                "reason": if balance < required {
                                    json!("treasury SOL balance below reserve")
                                } else {
                                    Value::Null
                                },
                            }),
                        );
                    }
                    Err(error) => {
                        status.insert(
                            chain.to_string(),
                            json!({"ready": false, "treasury_address": treasury.address, "reason": format!("Solana RPC readiness check failed: {error}")}),
                        );
                    }
                }
                continue;
            }
            if chain == "near" {
                let reading = self.near_native_balance(&rpcs, &treasury.address).await;
                match reading {
                    Ok(balance) => {
                        let required = TokenChain::Near.gas_reserve().saturating_mul(2);
                        status.insert(
                            chain.to_string(),
                            json!({
                                "ready": balance >= required,
                                "treasury_gas_ready": balance >= required,
                                "treasury_address": treasury.address,
                                "native_balance_yocto": balance.to_string(),
                                "required_native_balance_yocto": required.to_string(),
                                "reason": if balance < required {
                                    json!("treasury NEAR balance below reserve")
                                } else {
                                    Value::Null
                                },
                            }),
                        );
                    }
                    Err(error) => {
                        status.insert(
                            chain.to_string(),
                            json!({"ready": false, "treasury_address": treasury.address, "reason": format!("NEAR RPC readiness check failed: {error}")}),
                        );
                    }
                }
                continue;
            }
            if chain == "ton" {
                let reading = self.ton_native_balance(&rpcs, &treasury.address).await;
                match reading {
                    Ok(balance) => {
                        let required = TokenChain::Ton.gas_reserve().saturating_mul(2);
                        status.insert(
                            chain.to_string(),
                            json!({
                                "ready": balance >= required,
                                "treasury_gas_ready": balance >= required,
                                "treasury_address": treasury.address,
                                "native_balance_nanoton": balance.to_string(),
                                "required_native_balance_nanoton": required.to_string(),
                                "reason": if balance < required {
                                    json!("treasury TON balance below reserve")
                                } else {
                                    Value::Null
                                },
                            }),
                        );
                    }
                    Err(error) => {
                        status.insert(
                            chain.to_string(),
                            json!({"ready": false, "treasury_address": treasury.address, "reason": format!("TON RPC readiness check failed: {error}")}),
                        );
                    }
                }
                continue;
            }
            let net = super::chain::EvmNet {
                rpcs: rpcs.to_vec(),
                chain_id: super::config::evm_chain_id(chain).unwrap_or_default(),
                usdt: self.cfg.p2p_usdt().to_string(),
            };
            let reading = async {
                self.evm_chain_matches(&net).await?;
                self.evm_agree(&net, "eth_getBalance", json!([treasury.address, "latest"]))
                    .await
                    .and_then(|value| super::chain::number(&value))
            }
            .await;
            match reading {
                Ok(balance) => {
                    status.insert(
                        chain.to_string(),
                        json!({
                            "ready": balance >= threshold,
                            "treasury_gas_ready": balance >= threshold,
                            "treasury_address": treasury.address,
                            "native_balance_wei": balance.to_string(),
                            "required_native_balance_wei": threshold.to_string(),
                            "reason": if balance < threshold {
                                json!("treasury native gas reserve must cover deal-wallet funding plus the treasury payout")
                            } else {
                                Value::Null
                            },
                        }),
                    );
                }
                Err(error) => {
                    status.insert(
                        chain.to_string(),
                        json!({"ready": false, "treasury_address": treasury.address, "reason": format!("independent RPC readiness check failed: {error}")}),
                    );
                }
            }
        }
        // The treasury is the wallet that pays deal-wallet gas, and operations
        // normally want that to be the same wallet that receives the service
        // fee. Expose both so a mismatch is visible instead of discovered when a
        // deal fails to settle.
        for (chain, entry) in status.iter_mut() {
            let Some(entry) = entry.as_object_mut() else {
                continue;
            };
            let Some(address) = entry
                .get("treasury_address")
                .and_then(Value::as_str)
                .map(str::to_string)
            else {
                continue;
            };
            let fee_recipient = self.cfg.fee_recipients.get(chain.as_str());
            entry.insert("fee_recipient".into(), json!(fee_recipient));
            entry.insert(
                "gas_source_matches_fee_recipient".into(),
                json!(fee_recipient.is_some_and(|fee| fee.eq_ignore_ascii_case(&address))),
            );
        }
        json!({
            "enabled": self.cfg.temp_wallets,
            "minimum_native_reserve": self.cfg.temp_gas_reserve,
            "networks": status,
            "note": "The treasury wallet pays temporary-wallet gas; the service fee is swept to the configured fee recipient. Readiness checks the treasury's native balance against twice OTC_TEMP_GAS_RESERVE (one reserve funds the deal wallet, the other pays the treasury's own transaction) and reports whether that wallet is also the fee recipient. It does not report token inventory or guarantee a route quote.",
        })
    }

    pub(crate) async fn temp_settlement_tick(&self) -> Result<()> {
        if !self.cfg.temp_wallets {
            return Ok(());
        }
        let client = self.pool.get().await?;
        // Provision durable treasuries for every EVM network whose temp-wallet
        // signer and independent RPC pair are configured. These rows are
        // operator-funded and never recycled or deleted.
        for chain in self.cfg.temp_wallet_networks() {
            self.ensure_treasury(&client, &chain).await?;
        }
        drop(client);
        // Top up treasury gas before processing settlements so deal wallets can
        // always be funded.
        if let Err(error) = self.treasury_gas_topup_tick().await {
            tracing::warn!(error=%error, "otc.temp.gas_topup_tick_failed");
        }
        let client = self.pool.get().await?;
        let rows = repo::temp_wallets::due_settlements(&client).await?;
        drop(client);
        for row in rows {
            if let Err(error) = self.settle_temp(&row).await {
                tracing::warn!(trade=%row.trade_id, error=%error, "otc.temp.settlement_failed");
                let client = self.pool.get().await?;
                repo::temp_wallets::note_error(&client, &row.trade_id, &error.to_string()).await?;
            }
        }
        // A deal that closed without a payout returns the payer's deposit.
        if let Err(error) = self.refund_tick().await {
            tracing::warn!(error=%error, "otc.temp.refund_tick_failed");
        }
        if let Err(error) = self.ever_settlement_tick().await {
            tracing::warn!(error=%error, "otc.temp.ever_settlement_failed");
        }
        Ok(())
    }

    fn temp_net(&self, chain: &str, body: &Value) -> Result<super::chain::EvmNet> {
        let chain_id = super::config::evm_chain_id(chain)
            .ok_or_else(|| invalid("temporary wallet network is not EVM"))?;
        let rpcs = self
            .cfg
            .p2p_evm_rpcs(chain)
            .filter(|endpoints| endpoints.len() >= 2)
            .ok_or_else(|| invalid("two independent OTC EVM endpoints are required"))?;
        Ok(super::chain::EvmNet {
            rpcs: rpcs.to_vec(),
            chain_id,
            usdt: temp_token(body)?.to_string(),
        })
    }

    fn material(&self, row: &repo::temp_wallets::SettlementRow) -> Result<WalletMaterial> {
        self.material_for(
            &row.chain,
            row.derivation_index,
            &row.salt,
            &row.key_ciphertext,
        )
    }

    fn material_for(
        &self,
        chain: &str,
        derivation_index: i32,
        salt: &[u8],
        key_ciphertext: &[u8],
    ) -> Result<WalletMaterial> {
        let seed = temp_wallet::open(&self.secrets_key, salt, key_ciphertext)?;
        let chain = temp_wallet::Chain::parse(chain)?;
        let index = u32::try_from(derivation_index)
            .map_err(|_| invalid("temporary wallet derivation index is invalid"))?;
        WalletMaterial::from_seed(chain, &seed[..], index, false)
    }

    /// Makes sure a deal wallet can pay its own transaction. Gas comes from
    /// the permanent treasury through a signed envelope that is persisted
    /// before broadcast, so an ambiguous RPC response replays the same
    /// transfer instead of signing a second one. Returns `true` once the
    /// wallet holds the configured reserve.
    async fn ensure_temp_gas(
        &self,
        client: &deadpool_postgres::Client,
        trade_id: &uuid::Uuid,
        role: &str,
        chain: &str,
        net: &super::chain::EvmNet,
        address: &str,
    ) -> Result<bool> {
        let latest = json!("latest");
        let required = amount::units(&self.cfg.temp_gas_reserve, 18)?;
        let balance = super::chain::number(
            &self
                .evm_agree(net, "eth_getBalance", json!([address, latest]))
                .await?,
        )?;
        if balance >= required {
            return Ok(true);
        }
        // Top up exactly what is missing instead of sending the whole reserve
        // again, so a partially funded wallet is not overpaid.
        let shortfall = required.saturating_sub(balance);
        match repo::temp_wallets::gas_funding(client, trade_id, role).await? {
            Some((state, reference)) if state == "submitted" => {
                let reference =
                    reference.ok_or_else(|| invalid("gas funding reference is missing"))?;
                let receipt = self
                    .evm_agree(net, "eth_getTransactionReceipt", json!([reference]))
                    .await?;
                if receipt.is_null() {
                    if let Some(signed) =
                        repo::temp_wallets::gas_signed(client, trade_id, role).await?
                    {
                        if let Err(error) = self.evm_send_raw(net, &signed).await {
                            repo::temp_wallets::note_gas_broadcast_error(
                                client,
                                trade_id,
                                role,
                                &error.to_string(),
                            )
                            .await?;
                            tracing::warn!(trade=%trade_id, error=%error, "otc.temp.gas_funding_replay_failed");
                        }
                    } else {
                        return Err(invalid("persisted gas funding transaction is missing"));
                    }
                    return Ok(false);
                }
                if super::chain::number(&receipt["status"])? != 1 {
                    repo::temp_wallets::note_gas_error(
                        client,
                        trade_id,
                        role,
                        "gas funding transaction reverted",
                    )
                    .await?;
                    return Ok(false);
                }
                let balance = super::chain::number(
                    &self
                        .evm_agree(net, "eth_getBalance", json!([address, latest]))
                        .await?,
                )?;
                return Ok(balance >= required);
            }
            _ => {}
        }
        let treasury = self.ensure_treasury(client, chain).await?;
        if !repo::temp_wallets::claim_gas(client, trade_id, role, address).await? {
            return Ok(false);
        }
        let material = self.treasury_material(&treasury)?;
        let signed = match self
            .evm_sign_temp_native_transfer(&material, net, address, shortfall)
            .await
        {
            Ok(signed) => signed,
            Err(error) => {
                repo::temp_wallets::note_gas_error(client, trade_id, role, &error.to_string())
                    .await?;
                return Err(error);
            }
        };
        let reference = super::chain::evm_transaction_hash(&signed);
        if !repo::temp_wallets::set_gas_signed(client, trade_id, role, &reference, &signed).await? {
            return Ok(false);
        }
        if let Err(error) = self.evm_send_raw(net, &signed).await {
            repo::temp_wallets::note_gas_broadcast_error(
                client,
                trade_id,
                role,
                &error.to_string(),
            )
            .await?;
            tracing::warn!(trade=%trade_id, error=%error, "otc.temp.gas_funding_broadcast_failed");
        } else {
            tracing::info!(trade=%trade_id, treasury=%treasury.address, to=%address, amount=shortfall, reference, "otc.temp.gas_funded");
        }
        Ok(false)
    }

    async fn settle_temp(&self, row: &repo::temp_wallets::SettlementRow) -> Result<()> {
        if row.chain == "solana" {
            return self.solana_settle(row).await;
        }
        if row.chain == "near" {
            return self.near_settle(row).await;
        }
        if row.chain == "ton" {
            return self.ton_settle(row).await;
        }
        let net = self.temp_net(&row.chain, &row.body)?;
        let gross = amount::integer(
            row.body["fee_policy"]["gross_units"]
                .as_str()
                .or_else(|| row.body["usdt_units"].as_str())
                .ok_or_else(|| invalid("deal terms are malformed"))?,
        )?;
        let payout = amount::integer(
            row.body["fee_policy"]["net_units"]
                .as_str()
                .ok_or_else(|| invalid("deal fee terms are malformed"))?,
        )?;
        fee_split(gross, payout)?;
        let latest = json!("latest");
        let client = self.pool.get().await?;
        match row.state.as_str() {
            "awaiting_payment" => {
                if !repo::temp_wallets::claim_awaiting(&client, &row.trade_id).await? {
                    return Ok(());
                }
                let balance = self.erc20_balance_of(&net, &row.address, &latest).await?;
                if balance < gross {
                    repo::temp_wallets::set_state(&client, &row.trade_id, "awaiting_payment", None)
                        .await?;
                    return Ok(());
                }
                if !self
                    .ensure_temp_gas(
                        &client,
                        &row.trade_id,
                        &row.role,
                        &row.chain,
                        &net,
                        &row.address,
                    )
                    .await?
                {
                    repo::temp_wallets::set_state(
                        &client,
                        &row.trade_id,
                        "awaiting_payment",
                        Some("temporary wallet gas funding is in progress"),
                    )
                    .await?;
                    return Ok(());
                }
                let material = self.material(row)?;
                let same_network = row.body["stablecoin_network"]
                    .as_str()
                    .unwrap_or("ethereum")
                    == row.chain;
                let result = if !same_network {
                    self.temp_intents_payout(&client, row, &material, gross, payout)
                        .await
                } else {
                    let payee = row.body["usdt_payee"]
                        .as_str()
                        .ok_or_else(|| invalid("deal payee is missing"))?;
                    self.temp_treasury_payout(&client, row, &net, payee, payout)
                        .await
                };
                match result {
                    Ok(reference) => {
                        tracing::info!(trade=%row.trade_id, reference, "otc.temp.payout_sent");
                    }
                    Err(error) => {
                        // Nothing is known to be on chain; release the claim so
                        // the balance gate can decide whether a retry is safe.
                        repo::temp_wallets::set_state(
                            &client,
                            &row.trade_id,
                            "awaiting_payment",
                            Some(&error.to_string()),
                        )
                        .await?;
                        return Err(error);
                    }
                }
            }
            "payout_claim" => {
                // Only stale claims reach this arm. The balance check in
                // `awaiting_payment` prevents a second payout if the first
                // transaction landed before the worker stopped.
                repo::temp_wallets::set_state(
                    &client,
                    &row.trade_id,
                    "awaiting_payment",
                    Some("recovered a stale payout claim"),
                )
                .await?;
            }
            "payout_submitted" => {
                let reference = row
                    .reference
                    .as_deref()
                    .ok_or_else(|| invalid("payout reference is missing"))?;
                let receipt = self
                    .evm_agree(&net, "eth_getTransactionReceipt", json!([reference]))
                    .await?;
                if receipt.is_null() {
                    if let Some(raw) = &row.payout_signed_transaction {
                        self.evm_send_raw(&net, raw).await?;
                    }
                    return Ok(());
                }
                if super::chain::number(&receipt["status"])? != 1 {
                    repo::temp_wallets::set_state(
                        &client,
                        &row.trade_id,
                        "failed",
                        Some("stablecoin payout reverted"),
                    )
                    .await?;
                    return Ok(());
                }
                self.after_paid(&client, row).await?;
            }
            "intents_submitted" => {
                let Some(provider) = &self.near_intents else {
                    return Err(invalid("NEAR Intents is not configured"));
                };
                let deposit = row
                    .deposit_address
                    .as_deref()
                    .ok_or_else(|| invalid("Intents deposit address is missing"))?;
                let status = provider
                    .status_with_memo(deposit, row.deposit_memo.as_deref())
                    .await
                    .map_err(|error| {
                        tracing::warn!(trade=%row.trade_id, error=%error, "otc.temp.intents_status_failed");
                        super::error::Error::RouteUnavailable
                    })?;
                match status.status.to_ascii_uppercase().as_str() {
                    "SUCCESS" => {
                        let delivered = intents_output(&status)
                            .ok_or_else(|| invalid("Intents success has no delivered amount"))?;
                        if delivered < payout {
                            tracing::warn!(trade=%row.trade_id, delivered, payout, "otc.temp.intents_shortfall");
                            return Ok(());
                        }
                        if direct_delivery(&row.body) {
                            // Intents already delivered to the payee: sweep the
                            // withheld fee from the source wallet and finish.
                            self.after_paid(&client, row).await?;
                        } else {
                            self.submit_intents_output_payout(&client, row, payout)
                                .await?;
                        }
                    }
                    "REFUNDED" => {
                        repo::temp_wallets::set_state(
                            &client,
                            &row.trade_id,
                            "intents_refunded",
                            Some("Intents refunded the deposit; funds are back on the temporary wallet"),
                        )
                        .await?;
                    }
                    "FAILED" => {
                        repo::temp_wallets::set_state(
                            &client,
                            &row.trade_id,
                            "failed",
                            Some("Intents failed the swap; check the temporary wallet balance"),
                        )
                        .await?;
                    }
                    "PENDING" => {
                        repo::temp_wallets::stall_expired_intents(&client, &row.trade_id).await?;
                    }
                    _ => {}
                }
            }
            "intents_payout_claim" => {
                // The signed transaction is persisted before broadcast, so a
                // stale claim has not moved funds and can safely resume polling.
                repo::temp_wallets::set_state(
                    &client,
                    &row.trade_id,
                    "intents_submitted",
                    Some("recovered a stale cross-network payout claim"),
                )
                .await?;
            }
            "intents_payout_submitted" => {
                let output_chain = row.body["stablecoin_network"]
                    .as_str()
                    .ok_or_else(|| invalid("deal output network is missing"))?;
                let output_wallet = row.body["temp_wallets"]
                    .as_array()
                    .and_then(|wallets| wallets.iter().find(|wallet| wallet["role"] == "usd_out"))
                    .and_then(|wallet| wallet["address"].as_str())
                    .ok_or_else(|| invalid("cross-network USD temporary wallet is missing"))?;
                let reference = row
                    .reference
                    .as_deref()
                    .ok_or_else(|| invalid("cross-network payout reference is missing"))?;
                if let Some(chain) = TokenChain::parse(output_chain) {
                    let rpcs = self.cfg.p2p_chain_endpoints(chain.id()).ok_or_else(|| {
                        invalid("temporary-wallet RPC endpoints are not configured")
                    })?;
                    match self
                        .token_confirmed(chain, rpcs, reference, output_wallet)
                        .await?
                    {
                        None => {
                            let payee = row.body["usdt_payee"].as_str().unwrap_or_default();
                            if self
                                .token_payout_on_chain(chain, rpcs, output_wallet, payee, payout)
                                .await
                            {
                                // The payout already executed; a stale TON
                                // envelope can only be rejected with
                                // `exitcode=33`, so finalize instead of retrying.
                                tracing::info!(trade=%row.trade_id, reference, "otc.temp.token_payout_confirmed_by_history");
                                self.token_after_paid(&client, row, chain, rpcs).await?;
                                return Ok(());
                            }
                            if let Some(raw) = &row.output_signed_transaction {
                                if let Err(error) = self.broadcast_token(chain, rpcs, raw).await {
                                    tracing::warn!(trade=%row.trade_id, error=%error, "otc.temp.token_payout_replay_failed");
                                }
                            }
                            return Ok(());
                        }
                        Some(false) => {
                            repo::temp_wallets::reset_intents_payout(
                                &client,
                                &row.trade_id,
                                "cross-network temp payout reverted; safe to retry",
                            )
                            .await?;
                            return Ok(());
                        }
                        Some(true) => {
                            self.after_paid(&client, row).await?;
                        }
                    }
                } else {
                    let net = self.output_temp_net(row)?;
                    let receipt = self
                        .evm_agree(&net, "eth_getTransactionReceipt", json!([reference]))
                        .await?;
                    if receipt.is_null() {
                        if let Some(raw) = &row.output_signed_transaction {
                            // Re-broadcasting the exact persisted envelope is
                            // idempotent even when the first response was lost.
                            self.evm_send_raw(&net, raw).await?;
                        }
                        return Ok(());
                    }
                    if super::chain::number(&receipt["status"])? != 1 {
                        repo::temp_wallets::reset_intents_payout(
                            &client,
                            &row.trade_id,
                            "cross-network temp payout reverted; safe to retry",
                        )
                        .await?;
                        return Ok(());
                    }
                    self.after_paid(&client, row).await?;
                }
            }
            "fee_submitted" => {
                let reference = row
                    .fee_reference
                    .as_deref()
                    .ok_or_else(|| invalid("fee reference is missing"))?;
                let receipt = self
                    .evm_agree(&net, "eth_getTransactionReceipt", json!([reference]))
                    .await?;
                if receipt.is_null() {
                    if let Some(raw) = &row.fee_signed_transaction {
                        self.evm_send_raw(&net, raw).await?;
                    }
                    return Ok(());
                }
                if super::chain::number(&receipt["status"])? != 1 {
                    repo::temp_wallets::set_state(
                        &client,
                        &row.trade_id,
                        "fee_retained",
                        Some("service-fee sweep reverted; fee stays on the temporary wallet"),
                    )
                    .await?;
                    return Ok(());
                }
                self.recycle(&client, row).await?;
                repo::temp_wallets::set_state(&client, &row.trade_id, "settled", None).await?;
                self.retire_reserved_roles(&client, &row.trade_id).await?;
                repo::p2p::finish_trade(&client, &row.trade_id).await?;
                tracing::info!(trade=%row.trade_id, "otc.temp.settled");
            }
            "settled" | "fee_retained" => {
                // The payout is complete but a previous completion attempt
                // failed after the state was recorded. Retry the idempotent
                // trade and offer finalization.
                self.retire_reserved_roles(&client, &row.trade_id).await?;
                repo::p2p::finish_trade(&client, &row.trade_id).await?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Cross-network payout: Intents delivers the exact output to our separate
    /// USD temp. A later worker step verifies and forwards it to the payee.
    async fn temp_intents_payout(
        &self,
        client: &deadpool_postgres::Client,
        row: &repo::temp_wallets::SettlementRow,
        material: &WalletMaterial,
        gross: u128,
        payout: u128,
    ) -> Result<String> {
        let provider = self
            .near_intents
            .as_ref()
            .ok_or(super::error::Error::RouteUnavailable)?;
        let output_network = row.body["stablecoin_network"]
            .as_str()
            .ok_or_else(|| invalid("deal network is missing"))?;
        // Direct delivery sends the output straight to the payee; the custodial
        // route delivers to the output temporary wallet first.
        let recipient = if direct_delivery(&row.body) {
            row.body["usdt_payee"]
                .as_str()
                .ok_or_else(|| invalid("deal payee is missing"))?
        } else {
            row.body["temp_wallets"]
                .as_array()
                .and_then(|wallets| wallets.iter().find(|wallet| wallet["role"] == "usd_out"))
                .and_then(|wallet| wallet["address"].as_str())
                .ok_or_else(|| invalid("cross-network USD temporary wallet is missing"))?
        };
        let symbol = row.body["stablecoin"].as_str().unwrap_or("USDT");
        let from = Asset::new(symbol, Some(&row.chain))?;
        let to = Asset::new(symbol, Some(output_network))?;
        let quote = provider
            .executable_quote(NearQuoteRequest {
                from,
                to,
                origin_asset_id: row.body["temp_wallet"]["asset_id"]
                    .as_str()
                    .map(str::to_string),
                destination_asset_id: row.body["stablecoin_asset_id"].as_str().map(str::to_string),
                amount: Amount::new(
                    amount::decimal(payout, 6),
                    Asset::new(symbol, Some(output_network))?,
                )?,
                recipient: recipient.to_string(),
                refund_to: row.address.clone(),
                slippage_bps: 100,
                app_fees: Vec::new(),
                dry: false,
            })
            .await
            .map_err(|error| {
                tracing::warn!(trade=%row.trade_id, error=%error, "otc.temp.intents_quote_failed");
                super::error::Error::RouteUnavailable
            })?;
        if amount::units(&quote.output.value, 6)? != payout {
            return Err(super::error::Error::Conflict(
                "the cross-network quote does not deliver the exact deal amount".into(),
            ));
        }
        let source_units = amount::units(&quote.input.value, 6)?;
        if source_units > gross {
            return Err(super::error::Error::Conflict(
                "the cross-network route costs exceed the withheld service fee".into(),
            ));
        }
        let deposit = quote
            .deposit_address
            .as_deref()
            .filter(|address| !address.trim().is_empty())
            .ok_or(super::error::Error::RouteUnavailable)?;
        let memo = crate::route_engine::first_string(&quote.raw, &["depositMemo", "deposit_memo"]);
        let token = temp_token(&row.body)?;
        let reference = if let Some(src_chain) = TokenChain::parse(&row.chain) {
            let rpcs = self
                .cfg
                .p2p_chain_endpoints(src_chain.id())
                .ok_or_else(|| invalid("temporary-wallet RPC endpoints are not configured"))?;
            let (reference, signed) = self
                .sign_token_transfer(
                    src_chain,
                    rpcs,
                    material,
                    &row.address,
                    deposit,
                    token,
                    deposit,
                    source_units,
                    true,
                )
                .await?;
            if let Err(error) = self.broadcast_token(src_chain, rpcs, &signed).await {
                tracing::warn!(trade=%row.trade_id, error=%error, "otc.temp.source_deposit_broadcast_failed");
            }
            reference
        } else {
            let net = self.temp_net(&row.chain, &row.body)?;
            self.evm_temp_token_transfer(material, &net, token, deposit, source_units)
                .await?
        };
        repo::temp_wallets::set_intents_quote(
            client,
            &row.trade_id,
            &reference,
            deposit,
            memo.as_deref(),
            &quote.quote_id,
            &source_units.to_string(),
            &payout.to_string(),
        )
        .await?;
        Ok(reference)
    }

    fn output_temp_net(
        &self,
        row: &repo::temp_wallets::SettlementRow,
    ) -> Result<super::chain::EvmNet> {
        let chain = row.body["stablecoin_network"]
            .as_str()
            .ok_or_else(|| invalid("deal output network is missing"))?;
        let chain_id = super::config::evm_chain_id(chain)
            .ok_or_else(|| invalid("temporary output wallet is not on a supported EVM network"))?;
        let rpcs = self
            .cfg
            .p2p_evm_rpcs(chain)
            .filter(|endpoints| endpoints.len() >= 2)
            .ok_or_else(|| invalid("two independent output-network EVM endpoints are required"))?;
        let token = row.body["stablecoin_contract"]
            .as_str()
            .ok_or_else(|| invalid("deal output token is missing"))?;
        Ok(super::chain::EvmNet {
            rpcs: rpcs.to_vec(),
            chain_id,
            usdt: token.to_string(),
        })
    }

    /// Pays the agreed stablecoin amount from the USD output temp after
    /// Intents has delivered and the exact output balance is verified.
    async fn submit_intents_output_payout(
        &self,
        client: &deadpool_postgres::Client,
        row: &repo::temp_wallets::SettlementRow,
        payout: u128,
    ) -> Result<()> {
        if !repo::temp_wallets::claim_intents_payout(client, &row.trade_id).await? {
            return Ok(());
        }
        let output_wallet = row.body["temp_wallets"]
            .as_array()
            .and_then(|wallets| wallets.iter().find(|wallet| wallet["role"] == "usd_out"))
            .and_then(|wallet| wallet["address"].as_str())
            .ok_or_else(|| invalid("cross-network USD temporary wallet is missing"))?;
        let output_chain = row.body["stablecoin_network"]
            .as_str()
            .ok_or_else(|| invalid("deal output network is missing"))?;
        // The output payout spends the stablecoin that Intents delivered on
        // the destination chain, not the source mint.
        let token = row.body["stablecoin_contract"]
            .as_str()
            .or_else(|| row.body["usdt_contract"].as_str())
            .ok_or_else(|| invalid("deal output token is missing"))?
            .to_string();
        // Non-EVM destinations are settled by the destination temp wallet's own
        // signed token transfer. EVM destinations keep the existing EVM path.
        if let Some(chain) = TokenChain::parse(output_chain) {
            let rpcs = self
                .cfg
                .p2p_chain_endpoints(chain.id())
                .ok_or_else(|| invalid("temporary-wallet RPC endpoints are not configured"))?;
            let balance = self
                .token_custody_balance(chain, rpcs, output_wallet, &token)
                .await?;
            if balance < payout {
                repo::temp_wallets::set_state(
                    client,
                    &row.trade_id,
                    "intents_submitted",
                    Some("Intents output is not yet visible on the USD temporary wallet"),
                )
                .await?;
                return Ok(());
            }
            let mut gas_row = row.clone();
            gas_row.chain = output_chain.to_string();
            gas_row.role = "usd_out".to_string();
            gas_row.address = output_wallet.to_string();
            if !self
                .ensure_token_native_gas(client, &gas_row, chain, rpcs)
                .await?
            {
                repo::temp_wallets::set_state(
                    client,
                    &row.trade_id,
                    "intents_submitted",
                    Some("USD output temporary wallet gas funding is in progress"),
                )
                .await?;
                return Ok(());
            }
            let secret =
                repo::temp_wallets::wallet_secret_for_role(client, &row.trade_id, "usd_out")
                    .await?
                    .ok_or_else(|| invalid("cross-network USD wallet key is missing"))?;
            let material = self.material_for(
                &secret.chain,
                secret.derivation_index,
                &secret.salt,
                &secret.key_ciphertext,
            )?;
            let payee = row.body["usdt_payee"]
                .as_str()
                .ok_or_else(|| invalid("deal payee is missing"))?;
            let (reference, signed) = self
                .sign_token_transfer(
                    chain,
                    rpcs,
                    &material,
                    output_wallet,
                    payee,
                    &token,
                    payee,
                    payout,
                    true,
                )
                .await?;
            repo::temp_wallets::set_intents_payout_reference(
                client,
                &row.trade_id,
                &reference,
                &signed,
            )
            .await?;
            if let Err(error) = self.broadcast_token(chain, rpcs, &signed).await {
                tracing::warn!(trade=%row.trade_id, error=%error, "otc.temp.token_payout_broadcast_failed");
            }
            tracing::info!(trade=%row.trade_id, chain=chain.id(), reference, payout, "otc.temp.token_payout_sent");
            return Ok(());
        }
        let net = self.output_temp_net(row)?;
        let balance = self
            .erc20_balance_of(&net, output_wallet, &json!("latest"))
            .await?;
        if balance < payout {
            repo::temp_wallets::set_state(
                client,
                &row.trade_id,
                "intents_submitted",
                Some("Intents output is not yet visible on the USD temporary wallet"),
            )
            .await?;
            return Ok(());
        }
        if !self
            .ensure_temp_gas(
                client,
                &row.trade_id,
                "usd_out",
                output_chain,
                &net,
                output_wallet,
            )
            .await?
        {
            repo::temp_wallets::set_state(
                client,
                &row.trade_id,
                "intents_submitted",
                Some("USD output temporary wallet gas funding is in progress"),
            )
            .await?;
            return Ok(());
        }
        let secret = repo::temp_wallets::wallet_secret_for_role(client, &row.trade_id, "usd_out")
            .await?
            .ok_or_else(|| invalid("cross-network USD wallet key is missing"))?;
        let material = self.material_for(
            &secret.chain,
            secret.derivation_index,
            &secret.salt,
            &secret.key_ciphertext,
        )?;
        let payee = row.body["usdt_payee"]
            .as_str()
            .ok_or_else(|| invalid("deal payee is missing"))?;
        let signed = self
            .evm_sign_temp_token_transfer(&material, &net, &net.usdt, payee, payout)
            .await?;
        let reference = super::chain::evm_transaction_hash(&signed);
        // Persist the exact envelope before broadcasting it. A restart or a
        // lost RPC response can safely retry the same transaction hash.
        repo::temp_wallets::set_intents_payout_reference(
            client,
            &row.trade_id,
            &reference,
            &signed,
        )
        .await?;
        self.evm_send_raw(&net, &signed).await?;
        Ok(())
    }

    /// Same-network payout directly from the temporary wallet, leaving the
    /// withheld fee on that wallet until the fee sweep. Treasury only funds
    /// native gas; it does not need to front the stablecoin net.
    async fn temp_treasury_payout(
        &self,
        client: &deadpool_postgres::Client,
        row: &repo::temp_wallets::SettlementRow,
        net: &super::chain::EvmNet,
        payee: &str,
        payout: u128,
    ) -> Result<String> {
        let material = self.material(row)?;
        let latest = json!("latest");
        let balance = self.erc20_balance_of(net, &row.address, &latest).await?;
        if balance < payout {
            return Err(invalid(
                "the temporary wallet cannot cover the agreed payout; fund it before retrying",
            ));
        }
        let gas = super::chain::number(
            &self
                .evm_agree(net, "eth_getBalance", json!([row.address, latest]))
                .await?,
        )?;
        if gas < amount::units(&self.cfg.temp_gas_reserve, 18)? {
            return Err(invalid(
                "the temporary wallet needs native gas before payout",
            ));
        }
        let signed = self
            .evm_sign_temp_token_transfer(&material, net, temp_token(&row.body)?, payee, payout)
            .await?;
        let reference = super::chain::evm_transaction_hash(&signed);
        repo::temp_wallets::set_temp_payout_reference(client, &row.trade_id, &reference, &signed)
            .await?;
        self.evm_send_raw(net, &signed).await?;
        tracing::info!(trade=%row.trade_id, address=%row.address, payout, "otc.temp.direct_payout_sent");
        Ok(reference)
    }

    /// Returns the chain's permanent treasury, generating and sealing it on
    /// first use. Its native balance funds outgoing treasury transactions.
    async fn ensure_treasury(
        &self,
        client: &deadpool_postgres::Client,
        chain: &str,
    ) -> Result<repo::temp_wallets::TreasuryWallet> {
        let parsed = temp_wallet::Chain::parse(chain)?;
        // Operator-provided raw key takes precedence over a generated one.
        // Env var name: OTC_TREASURY_KEY_<CHAIN_UPPER> (dashes -> underscores),
        // value is 32 bytes hex.
        let env_name = format!(
            "OTC_TREASURY_KEY_{}",
            chain.to_ascii_uppercase().replace('-', "_")
        );
        let env_material: Option<(WalletMaterial, bool)> =
            if let Ok(hex_key) = std::env::var(&env_name) {
                let bytes = super::wallet::unhex(hex_key.trim())
                    .map_err(|_| invalid("invalid OTC_TREASURY_KEY hex"))?;
                Some((WalletMaterial::from_raw(parsed, &bytes)?, true))
            } else {
                None
            };

        // If an operator key is configured, re-provision the treasury when the
        // stored row is stale (a generated platform key, or a different key),
        // so a newly sealed operator key actually takes effect instead of being
        // shadowed by a pre-existing row.
        if let Some(existing) = repo::temp_wallets::treasury(client, chain).await? {
            let needs_reprovision = match &env_material {
                Some((material, _)) => {
                    let derived = material.address()?;
                    existing.address != derived || !existing.raw
                }
                None => false,
            };
            if !needs_reprovision {
                return Ok(existing);
            }
            repo::temp_wallets::set_status(client, &existing.id, "deleted").await?;
        }

        let (material, raw) = match env_material {
            Some((material, raw)) => (material, raw),
            None => (WalletMaterial::generate(parsed)?, false),
        };
        let sealed = temp_wallet::seal(&self.secrets_key, material.seed())?;
        repo::temp_wallets::insert(
            client,
            &uuid::Uuid::new_v4(),
            None,
            "treasury",
            parsed.id(),
            &material.address()?,
            material.derivation_index(),
            &sealed.salt,
            &sealed.ciphertext,
            None,
            raw,
        )
        .await?;
        repo::temp_wallets::treasury(client, chain)
            .await?
            .ok_or_else(|| invalid("the treasury wallet could not be provisioned"))
    }

    /// Checks every configured EVM treasury and, when the native balance drops
    /// below `temp_gas_low_threshold`, initiates an exact-output NEAR Intents
    /// swap from the treasury USDT balance targeting `temp_gas_target` native
    /// units.  Uses `otc_temp_gas_topups` for idempotent, crash-safe execution.
    async fn treasury_gas_topup_tick(&self) -> Result<()> {
        let Some(provider) = &self.near_intents else {
            return Ok(());
        };
        let low = amount::units(&self.cfg.temp_gas_low_threshold, 18)?;
        let target = amount::units(&self.cfg.temp_gas_target, 18)?;
        if low == 0 || target == 0 || target <= low {
            return Ok(());
        }
        for chain in self.cfg.temp_wallet_networks() {
            // The Intents top-up swaps treasury USDT into native gas, which only
            // exists for EVM treasuries today; non-EVM treasuries are funded by
            // the operator and must not log a failure every tick.
            if super::config::evm_chain_id(&chain).is_none() {
                continue;
            }
            if let Err(error) = self.topup_chain_gas(&chain, provider, low, target).await {
                tracing::warn!(chain, error=%error, "otc.temp.gas_topup_chain_failed");
            }
        }
        Ok(())
    }

    async fn topup_chain_gas(
        &self,
        chain: &str,
        provider: &crate::route_engine::NearIntentsProvider,
        low: u128,
        target: u128,
    ) -> Result<()> {
        use crate::route_engine::{Amount, NearQuoteRequest};

        let chain_id = super::config::evm_chain_id(chain)
            .ok_or_else(|| invalid("temporary wallet network is not EVM"))?;
        let rpcs = self
            .cfg
            .p2p_evm_rpcs(chain)
            .filter(|e| e.len() >= 2)
            .ok_or_else(|| invalid("two independent EVM endpoints are required"))?;
        let mut net = super::chain::EvmNet {
            rpcs: rpcs.to_vec(),
            chain_id,
            usdt: self.cfg.p2p_usdt().to_string(),
        };

        let client = self.pool.get().await?;
        let treasury = self.ensure_treasury(&client, chain).await?;

        // An in-flight top-up must be reconciled even if the native balance
        // recovered while its chain or Intents confirmation was delayed.
        if let Some(row) = repo::temp_wallets::active_gas_topup(&client, chain).await? {
            return self
                .resume_gas_topup(&row, &treasury, chain, &net, provider)
                .await;
        }

        let balance = super::chain::number(
            &self
                .evm_agree(&net, "eth_getBalance", json!([treasury.address, "latest"]))
                .await?,
        )?;
        if balance >= low {
            return Ok(());
        }

        // Native gas is obtained by swapping USDT for wrapped native tokens via
        // NEAR Intents.  The wrapped token is automatically unwrapped to the
        // treasury address on delivery.
        let (usdt_asset, native_asset) = gas_topup_assets(chain)?;
        let usdt_token = provider
            .unique_token_for_asset(&usdt_asset)
            .await
            .map_err(|_| super::error::Error::RouteUnavailable)?;
        let native_token = provider
            .unique_token_for_asset(&native_asset)
            .await
            .map_err(|_| super::error::Error::RouteUnavailable)?;
        if !usdt_token.symbol.eq_ignore_ascii_case("USDT")
            || usdt_token.decimals != Some(6)
            || usdt_token
                .contract_address
                .as_deref()
                .is_none_or(|address| {
                    crate::route_execution::validate_otc_wallet_address(chain, address).is_err()
                })
            || native_token.symbol != native_asset.symbol
            || native_token.decimals != Some(18)
        {
            return Err(super::error::Error::RouteUnavailable);
        }
        net.usdt = usdt_token
            .contract_address
            .clone()
            .ok_or(super::error::Error::RouteUnavailable)?;

        let target_decimal = amount::decimal(target, 18);
        let quote = provider
            .executable_quote(NearQuoteRequest {
                from: usdt_asset.clone(),
                to: native_asset.clone(),
                origin_asset_id: Some(usdt_token.asset_id),
                destination_asset_id: Some(native_token.asset_id),
                amount: Amount::new(target_decimal, native_asset)
                    .map_err(|_| invalid("invalid gas topup target amount"))?,
                recipient: treasury.address.clone(),
                refund_to: treasury.address.clone(),
                slippage_bps: 200,
                app_fees: Vec::new(),
                dry: false,
            })
            .await
            .map_err(|error| {
                tracing::warn!(chain, error=%error, "otc.temp.gas_topup_quote_failed");
                super::error::Error::RouteUnavailable
            })?;

        let source_units = amount::units(&quote.input.value, 6)?;

        // Guard: the treasury must hold enough USDT to cover the swap.
        let usdt_balance = self
            .erc20_balance_of(&net, &treasury.address, &json!("latest"))
            .await?;
        if usdt_balance < source_units {
            tracing::warn!(
                chain,
                usdt_balance,
                source_units,
                "otc.temp.gas_topup_insufficient_usdt"
            );
            return Ok(());
        }

        let deposit = quote
            .deposit_address
            .as_deref()
            .filter(|a| !a.trim().is_empty())
            .ok_or(super::error::Error::RouteUnavailable)?;
        let memo = crate::route_engine::first_string(&quote.raw, &["depositMemo", "deposit_memo"]);

        // Persist the row before signing so a crash after signing cannot lose
        // the reference entirely.
        let topup_id = uuid::Uuid::new_v4();
        if !repo::temp_wallets::insert_gas_topup(&client, &topup_id, chain, &treasury.address)
            .await?
        {
            return Ok(());
        }

        let material = self.treasury_material(&treasury)?;
        let signed = self
            .evm_sign_temp_token_transfer(&material, &net, &net.usdt, deposit, source_units)
            .await?;
        let reference = super::chain::evm_transaction_hash(&signed);

        if !repo::temp_wallets::set_gas_topup_submitted(
            &client,
            &topup_id,
            &reference,
            &signed,
            deposit,
            memo.as_deref(),
            &quote.quote_id,
            &source_units.to_string(),
            &target.to_string(),
        )
        .await?
        {
            return Ok(());
        }
        self.evm_send_raw(&net, &signed).await?;

        tracing::info!(
            chain,
            treasury = treasury.address,
            source_units,
            target_units = target,
            reference,
            "otc.temp.gas_topup_submitted"
        );
        Ok(())
    }

    async fn resume_gas_topup(
        &self,
        row: &repo::temp_wallets::GasTopupRow,
        treasury: &repo::temp_wallets::TreasuryWallet,
        chain: &str,
        net: &super::chain::EvmNet,
        provider: &crate::route_engine::NearIntentsProvider,
    ) -> Result<()> {
        let client = self.pool.get().await?;
        match row.state.as_str() {
            "claim" => {
                // Row exists but signing never completed; mark as failed so the
                // next tick starts a fresh topup.
                repo::temp_wallets::note_gas_topup_error(
                    &client,
                    &row.id,
                    "topup claim was not completed before the worker stopped; retrying",
                )
                .await?;
            }
            "submitted" => {
                // Older rows can predate durable quote metadata; do not send
                // an untraceable deposit again without operator reconciliation.
                if row.deposit_address.as_deref().is_none_or(str::is_empty)
                    || row.quote_id.as_deref().is_none_or(str::is_empty)
                    || row.source_units.as_deref().is_none_or(str::is_empty)
                    || row.target_units.as_deref().is_none_or(str::is_empty)
                {
                    tracing::error!(
                        chain,
                        topup = %row.id,
                        "otc.temp.gas_topup_missing_intents_metadata"
                    );
                    return Ok(());
                }
                let reference = row
                    .reference
                    .as_deref()
                    .ok_or_else(|| invalid("gas top-up transaction reference is missing"))?;
                let receipt = self
                    .evm_agree(net, "eth_getTransactionReceipt", json!([reference]))
                    .await?;
                if receipt.is_null() {
                    if let Some(raw) =
                        repo::temp_wallets::gas_topup_signed(&client, &row.id).await?
                    {
                        if let Err(error) = self.evm_send_raw(net, &raw).await {
                            tracing::warn!(
                                chain,
                                topup = %row.id,
                                error = %error,
                                "otc.temp.gas_topup_replay_failed"
                            );
                        }
                    } else {
                        return Err(invalid("persisted gas top-up transaction is missing"));
                    }
                    return Ok(());
                }
                if super::chain::number(&receipt["status"])? != 1 {
                    repo::temp_wallets::fail_gas_topup(
                        &client,
                        &row.id,
                        "USDT transfer to NEAR Intents reverted on chain",
                    )
                    .await?;
                    return Ok(());
                }
                repo::temp_wallets::set_gas_topup_intents(&client, &row.id).await?;
            }
            "intents_submitted" => {
                // Expire rows that have been pending for over two hours.
                if repo::temp_wallets::stall_expired_gas_topup(&client, &row.id).await? {
                    tracing::warn!(chain, topup=%row.id, "otc.temp.gas_topup_stalled");
                    return Ok(());
                }
                let deposit = match row.deposit_address.as_deref() {
                    Some(d) if !d.is_empty() => d,
                    _ => return Ok(()),
                };
                let status = match provider
                    .status_with_memo(deposit, row.deposit_memo.as_deref())
                    .await
                {
                    Ok(s) => s,
                    Err(error) => {
                        tracing::warn!(chain, error=%error, "otc.temp.gas_topup_status_failed");
                        return Ok(());
                    }
                };
                match status.status.to_ascii_uppercase().as_str() {
                    "SUCCESS" => {
                        repo::temp_wallets::set_gas_topup_completed(&client, &row.id).await?;
                        tracing::info!(
                            chain,
                            treasury = treasury.address,
                            "otc.temp.gas_topup_completed"
                        );
                    }
                    "REFUNDED" | "FAILED" => {
                        repo::temp_wallets::note_gas_topup_error(
                            &client,
                            &row.id,
                            &format!("NEAR Intents {}", status.status),
                        )
                        .await?;
                    }
                    // PENDING: nothing to do, check again next tick.
                    _ => {}
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Accept-time guard: the treasury must hold enough native gas to fund a
    /// deal wallet and still pay its own transactions. This keeps a new deal
    /// from parking in `awaiting_payment` for lack of gas.
    pub(crate) async fn temp_treasury_gas_preflight(&self, chain: &str) -> Result<()> {
        // Non-EVM chains: verify treasury exists and has native gas.
        if chain == "solana" {
            let rpcs = self
                .cfg
                .p2p_chain_endpoints(chain)
                .filter(|endpoints| endpoints.len() >= 2)
                .ok_or_else(|| invalid("two independent Solana endpoints are required"))?;
            let client = self.pool.get().await?;
            let treasury = self.ensure_treasury(&client, chain).await?;
            let balance = self.solana_native_balance(rpcs, &treasury.address).await?;
            let required = TokenChain::Solana.gas_reserve().saturating_mul(2); // 0.006 SOL
            if balance < required {
                return Err(super::error::Error::Conflict(format!(
                    "the {chain} treasury {} holds {} lamports but needs {}; fund it before accepting",
                    treasury.address, balance, required
                )));
            }
            return Ok(());
        }
        if chain == "near" {
            let rpcs = self
                .cfg
                .p2p_chain_endpoints(chain)
                .filter(|endpoints| endpoints.len() >= 2)
                .ok_or_else(|| invalid("two independent NEAR endpoints are required"))?;
            let client = self.pool.get().await?;
            let treasury = self.ensure_treasury(&client, chain).await?;
            let balance = self.near_native_balance(rpcs, &treasury.address).await?;
            let required = TokenChain::Near.gas_reserve().saturating_mul(2); // 0.0002 NEAR
            if balance < required {
                return Err(super::error::Error::Conflict(format!(
                    "the {chain} treasury {} holds {} yoctoNEAR but needs {}; fund it before accepting",
                    treasury.address, balance, required
                )));
            }
            return Ok(());
        }
        if chain == "ton" {
            let rpcs = self
                .cfg
                .p2p_chain_endpoints(chain)
                .filter(|endpoints| endpoints.len() >= 2)
                .ok_or_else(|| invalid("two independent TON endpoints are required"))?;
            let client = self.pool.get().await?;
            let treasury = self.ensure_treasury(&client, chain).await?;
            let balance = self.ton_native_balance(rpcs, &treasury.address).await?;
            let required = TokenChain::Ton.gas_reserve().saturating_mul(2); // 1 TON
            if balance < required {
                return Err(super::error::Error::Conflict(format!(
                    "the {chain} treasury {} holds {} nanoton but needs {}; fund it before accepting",
                    treasury.address, balance, required
                )));
            }
            return Ok(());
        }
        let chain_id = super::config::evm_chain_id(chain)
            .ok_or_else(|| invalid("temporary wallet network is not EVM"))?;
        let rpcs = self
            .cfg
            .p2p_evm_rpcs(chain)
            .filter(|endpoints| endpoints.len() >= 2)
            .ok_or_else(|| invalid("two independent OTC EVM endpoints are required"))?;
        let net = super::chain::EvmNet {
            rpcs: rpcs.to_vec(),
            chain_id,
            usdt: self.cfg.p2p_usdt().to_string(),
        };
        let client = self.pool.get().await?;
        let treasury = self.ensure_treasury(&client, chain).await?;
        let balance = super::chain::number(
            &self
                .evm_agree(&net, "eth_getBalance", json!([treasury.address, "latest"]))
                .await?,
        )?;
        let required = amount::units(&self.cfg.temp_gas_reserve, 18)?.saturating_mul(2);
        if balance < required {
            return Err(super::error::Error::Conflict(format!(
                "the {chain} treasury {} holds {} native but needs {} for deal-wallet gas plus its own payout; fund it before accepting",
                treasury.address,
                amount::decimal(balance, 18),
                amount::decimal(required, 18)
            )));
        }
        Ok(())
    }

    /// Accept-time guard: a same-network deal the treasury cannot front fails
    /// before any temporary address exists.
    pub(crate) async fn temp_treasury_preflight(
        &self,
        chain: &str,
        token: &str,
        payout: u128,
    ) -> Result<()> {
        if chain == "solana" {
            // Solana: check SOL gas balance only (token fronting not yet implemented).
            let rpcs = self
                .cfg
                .p2p_chain_endpoints(chain)
                .filter(|endpoints| endpoints.len() >= 2)
                .ok_or_else(|| invalid("two independent Solana endpoints are required"))?;
            let client = self.pool.get().await?;
            let treasury = self.ensure_treasury(&client, chain).await?;
            let balance = self.solana_native_balance(rpcs, &treasury.address).await?;
            let required = TokenChain::Solana.gas_reserve().saturating_mul(2);
            if balance < required {
                return Err(super::error::Error::Conflict(format!(
                    "the {chain} treasury {} needs native gas before accepting same-network deals",
                    treasury.address
                )));
            }
            return Ok(());
        }
        if chain == "near" {
            let rpcs = self
                .cfg
                .p2p_chain_endpoints(chain)
                .filter(|endpoints| endpoints.len() >= 2)
                .ok_or_else(|| invalid("two independent NEAR endpoints are required"))?;
            let client = self.pool.get().await?;
            let treasury = self.ensure_treasury(&client, chain).await?;
            let balance = self.near_native_balance(rpcs, &treasury.address).await?;
            let required = TokenChain::Near.gas_reserve().saturating_mul(2);
            if balance < required {
                return Err(super::error::Error::Conflict(format!(
                    "the {chain} treasury {} needs native gas before accepting same-network deals",
                    treasury.address
                )));
            }
            return Ok(());
        }
        if chain == "ton" {
            let rpcs = self
                .cfg
                .p2p_chain_endpoints(chain)
                .filter(|endpoints| endpoints.len() >= 2)
                .ok_or_else(|| invalid("two independent TON endpoints are required"))?;
            let client = self.pool.get().await?;
            let treasury = self.ensure_treasury(&client, chain).await?;
            let balance = self.ton_native_balance(rpcs, &treasury.address).await?;
            let required = TokenChain::Ton.gas_reserve().saturating_mul(2);
            if balance < required {
                return Err(super::error::Error::Conflict(format!(
                    "the {chain} treasury {} needs native gas before accepting same-network deals",
                    treasury.address
                )));
            }
            return Ok(());
        }
        let chain_id = super::config::evm_chain_id(chain)
            .ok_or_else(|| invalid("temporary wallet network is not EVM"))?;
        let rpcs = self
            .cfg
            .p2p_evm_rpcs(chain)
            .filter(|endpoints| endpoints.len() >= 2)
            .ok_or_else(|| invalid("two independent OTC EVM endpoints are required"))?;
        let net = super::chain::EvmNet {
            rpcs: rpcs.to_vec(),
            chain_id,
            usdt: token.to_string(),
        };
        let client = self.pool.get().await?;
        let treasury = self.ensure_treasury(&client, chain).await?;
        let latest = json!("latest");
        let balance = self
            .erc20_balance_of(&net, &treasury.address, &latest)
            .await?;
        if balance < payout {
            return Err(super::error::Error::Conflict(format!(
                "the {chain} treasury {} holds {} but the deal needs {}; fund it before accepting",
                treasury.address,
                amount::decimal(balance, 6),
                amount::decimal(payout, 6)
            )));
        }
        let gas = super::chain::number(
            &self
                .evm_agree(&net, "eth_getBalance", json!([treasury.address, latest]))
                .await?,
        )?;
        let required = amount::units(&self.cfg.temp_gas_reserve, 18)?.saturating_mul(2);
        if gas < required {
            return Err(super::error::Error::Conflict(format!(
                "the {chain} treasury {} needs native gas for the deal wallet and its own payout before accepting same-network deals",
                treasury.address
            )));
        }
        Ok(())
    }

    /// Non-EVM custody: the payer deposits the stablecoin on the deal's
    /// temporary wallet, the worker pays the agreed net from that wallet,
    /// sweeps the withheld fee to the permanent treasury and recycles the
    /// address.
    ///
    /// Every envelope is signed by the deal key and persisted before it is
    /// broadcast, so a lost RPC response replays exactly the same transfer
    /// instead of paying twice. Confirmation is always read from chain state.
    async fn token_custody_settle(
        &self,
        row: &repo::temp_wallets::SettlementRow,
        chain: TokenChain,
    ) -> Result<()> {
        let gross = amount::integer(
            row.body["fee_policy"]["gross_units"]
                .as_str()
                .or_else(|| row.body["usdt_units"].as_str())
                .ok_or_else(|| invalid("deal terms are malformed"))?,
        )?;
        let payout = amount::integer(
            row.body["fee_policy"]["net_units"]
                .as_str()
                .ok_or_else(|| invalid("deal fee terms are malformed"))?,
        )?;
        fee_split(gross, payout)?;
        let token = token_contract(&row.body)?.to_string();
        let rpcs = self
            .cfg
            .p2p_chain_endpoints(chain.id())
            .ok_or_else(|| invalid("temporary-wallet RPC endpoints are not configured"))?;
        let client = self.pool.get().await?;
        match row.state.as_str() {
            "awaiting_payment" => {
                if !repo::temp_wallets::claim_awaiting(&client, &row.trade_id).await? {
                    return Ok(());
                }
                let balance = self
                    .token_custody_balance(chain, rpcs, &row.address, &token)
                    .await?;
                if balance < gross {
                    repo::temp_wallets::set_state(&client, &row.trade_id, "awaiting_payment", None)
                        .await?;
                    return Ok(());
                }
                if !self
                    .ensure_token_native_gas(&client, row, chain, rpcs)
                    .await?
                {
                    repo::temp_wallets::set_state(
                        &client,
                        &row.trade_id,
                        "awaiting_payment",
                        Some("temporary wallet gas funding is in progress"),
                    )
                    .await?;
                    return Ok(());
                }
                let same_network =
                    row.body["stablecoin_network"].as_str().unwrap_or("") == row.chain;
                if !same_network {
                    let material = self.material(row)?;
                    match self
                        .temp_intents_payout(&client, row, &material, gross, payout)
                        .await
                    {
                        Ok(reference) => {
                            tracing::info!(trade=%row.trade_id, reference, "otc.temp.intents_sent");
                        }
                        Err(error) => {
                            repo::temp_wallets::set_state(
                                &client,
                                &row.trade_id,
                                "awaiting_payment",
                                Some(&error.to_string()),
                            )
                            .await?;
                            return Err(error);
                        }
                    }
                    return Ok(());
                }
                let payee = row.body["usdt_payee"]
                    .as_str()
                    .ok_or_else(|| invalid("deal payee is missing"))?;
                // A NEP-141 transfer to an account without storage is rejected
                // by the token itself, so the payee is registered first.
                if chain == TokenChain::Near
                    && !self.near_storage_deposited(rpcs, &token, payee).await?
                {
                    self.near_storage_deposit(rpcs, row, &token, payee).await?;
                    repo::temp_wallets::set_state(
                        &client,
                        &row.trade_id,
                        "awaiting_payment",
                        Some("registered payee token storage; the payout follows"),
                    )
                    .await?;
                    return Ok(());
                }
                let treasury = self.ensure_treasury(&client, chain.id()).await?;
                let material = self.material(row)?;
                let (reference, signed) = self
                    .sign_token_transfer(
                        chain,
                        rpcs,
                        &material,
                        &row.address,
                        &treasury.address,
                        &token,
                        payee,
                        payout,
                        true,
                    )
                    .await?;
                repo::temp_wallets::set_temp_payout_reference(
                    &client,
                    &row.trade_id,
                    &reference,
                    &signed,
                )
                .await?;
                if let Err(error) = self.broadcast_token(chain, rpcs, &signed).await {
                    // Persisted first: the next tick replays the same envelope.
                    tracing::warn!(trade=%row.trade_id, error=%error, "otc.temp.token_payout_broadcast_failed");
                }
                tracing::info!(trade=%row.trade_id, chain=chain.id(), reference, payout, "otc.temp.token_payout_sent");
            }
            "payout_claim" => {
                // Nothing is broadcast before the signed envelope is persisted,
                // so a stale claim has not moved funds and may be retried.
                repo::temp_wallets::set_state(
                    &client,
                    &row.trade_id,
                    "awaiting_payment",
                    Some("recovered a stale payout claim"),
                )
                .await?;
            }
            "payout_submitted" => {
                let reference = row
                    .reference
                    .as_deref()
                    .ok_or_else(|| invalid("payout reference is missing"))?;
                match self
                    .token_confirmed(chain, rpcs, reference, &row.address)
                    .await?
                {
                    None => {
                        let payee = row.body["usdt_payee"].as_str().unwrap_or_default();
                        if self
                            .token_payout_on_chain(chain, rpcs, &row.address, payee, payout)
                            .await
                        {
                            tracing::info!(trade=%row.trade_id, reference, "otc.temp.token_payout_confirmed_by_history");
                            self.token_after_paid(&client, row, chain, rpcs).await?;
                            return Ok(());
                        }
                        if let Some(signed) = &row.payout_signed_transaction {
                            if let Err(error) = self.broadcast_token(chain, rpcs, signed).await {
                                tracing::warn!(trade=%row.trade_id, error=%error, "otc.temp.token_payout_replay_failed");
                            }
                        }
                    }
                    Some(false) => {
                        repo::temp_wallets::set_state(
                            &client,
                            &row.trade_id,
                            "failed",
                            Some("stablecoin payout failed on chain"),
                        )
                        .await?;
                    }
                    Some(true) => {
                        tracing::info!(trade=%row.trade_id, reference, "otc.temp.token_payout_confirmed");
                        self.token_after_paid(&client, row, chain, rpcs).await?;
                    }
                }
            }
            "intents_submitted" => {
                let Some(provider) = &self.near_intents else {
                    return Err(invalid("NEAR Intents is not configured"));
                };
                let deposit = row
                    .deposit_address
                    .as_deref()
                    .ok_or_else(|| invalid("Intents deposit address is missing"))?;
                let status = provider
                    .status_with_memo(deposit, row.deposit_memo.as_deref())
                    .await
                    .map_err(|error| {
                        tracing::warn!(trade=%row.trade_id, error=%error, "otc.temp.intents_status_failed");
                        super::error::Error::RouteUnavailable
                    })?;
                match status.status.to_ascii_uppercase().as_str() {
                    "SUCCESS" => {
                        let delivered = intents_output(&status)
                            .ok_or_else(|| invalid("Intents success has no delivered amount"))?;
                        let payout = amount::integer(
                            row.body["fee_policy"]["net_units"]
                                .as_str()
                                .ok_or_else(|| invalid("deal fee terms are malformed"))?,
                        )?;
                        if delivered < payout {
                            tracing::warn!(trade=%row.trade_id, delivered, payout, "otc.temp.intents_shortfall");
                            return Ok(());
                        }
                        if direct_delivery(&row.body) {
                            // Intents already delivered to the payee: sweep the
                            // withheld fee from the source wallet and finish.
                            self.token_after_paid(&client, row, chain, rpcs).await?;
                        } else {
                            self.submit_intents_output_payout(&client, row, payout)
                                .await?;
                        }
                    }
                    "REFUNDED" => {
                        repo::temp_wallets::set_state(
                            &client,
                            &row.trade_id,
                            "intents_refunded",
                            Some("Intents refunded the deposit; funds are back on the temporary wallet"),
                        )
                        .await?;
                    }
                    "FAILED" => {
                        repo::temp_wallets::set_state(
                            &client,
                            &row.trade_id,
                            "failed",
                            Some("Intents failed the swap; check the temporary wallet balance"),
                        )
                        .await?;
                    }
                    "PENDING" => {
                        repo::temp_wallets::stall_expired_intents(&client, &row.trade_id).await?;
                    }
                    _ => {}
                }
            }
            "intents_payout_claim" => {
                repo::temp_wallets::set_state(
                    &client,
                    &row.trade_id,
                    "intents_submitted",
                    Some("recovered a stale cross-network payout claim"),
                )
                .await?;
            }
            "intents_payout_submitted" => {
                let output_chain = row.body["stablecoin_network"]
                    .as_str()
                    .ok_or_else(|| invalid("deal output network is missing"))?;
                let output_wallet = row.body["temp_wallets"]
                    .as_array()
                    .and_then(|wallets| wallets.iter().find(|wallet| wallet["role"] == "usd_out"))
                    .and_then(|wallet| wallet["address"].as_str())
                    .ok_or_else(|| invalid("cross-network USD temporary wallet is missing"))?;
                let reference = row
                    .reference
                    .as_deref()
                    .ok_or_else(|| invalid("cross-network payout reference is missing"))?;
                if let Some(out_chain) = TokenChain::parse(output_chain) {
                    let out_rpcs =
                        self.cfg
                            .p2p_chain_endpoints(out_chain.id())
                            .ok_or_else(|| {
                                invalid("temporary-wallet RPC endpoints are not configured")
                            })?;
                    match self
                        .token_confirmed(out_chain, out_rpcs, reference, output_wallet)
                        .await?
                    {
                        None => {
                            if let Some(raw) = &row.output_signed_transaction {
                                if let Err(error) =
                                    self.broadcast_token(out_chain, out_rpcs, raw).await
                                {
                                    tracing::warn!(trade=%row.trade_id, error=%error, "otc.temp.token_payout_replay_failed");
                                }
                            }
                            return Ok(());
                        }
                        Some(false) => {
                            repo::temp_wallets::reset_intents_payout(
                                &client,
                                &row.trade_id,
                                "cross-network temp payout reverted; safe to retry",
                            )
                            .await?;
                            return Ok(());
                        }
                        Some(true) => {
                            self.token_after_paid(&client, row, chain, rpcs).await?;
                        }
                    }
                } else {
                    let net = self.output_temp_net(row)?;
                    let receipt = self
                        .evm_agree(&net, "eth_getTransactionReceipt", json!([reference]))
                        .await?;
                    if receipt.is_null() {
                        if let Some(raw) = &row.output_signed_transaction {
                            self.evm_send_raw(&net, raw).await?;
                        }
                        return Ok(());
                    }
                    if super::chain::number(&receipt["status"])? != 1 {
                        repo::temp_wallets::reset_intents_payout(
                            &client,
                            &row.trade_id,
                            "cross-network temp payout reverted; safe to retry",
                        )
                        .await?;
                        return Ok(());
                    }
                    self.token_after_paid(&client, row, chain, rpcs).await?;
                }
            }
            "fee_submitted" => {
                let reference = row
                    .fee_reference
                    .as_deref()
                    .ok_or_else(|| invalid("fee reference is missing"))?;
                match self
                    .token_confirmed(chain, rpcs, reference, &row.address)
                    .await?
                {
                    None => {
                        if let Some(signed) = &row.fee_signed_transaction {
                            if let Err(error) = self.broadcast_token(chain, rpcs, signed).await {
                                tracing::warn!(trade=%row.trade_id, error=%error, "otc.temp.token_fee_replay_failed");
                            }
                        }
                    }
                    Some(false) => {
                        repo::temp_wallets::set_state(
                            &client,
                            &row.trade_id,
                            "fee_retained",
                            Some("service-fee sweep failed; the fee stays on the temporary wallet"),
                        )
                        .await?;
                    }
                    Some(true) => {
                        self.recycle(&client, row).await?;
                        repo::temp_wallets::set_state(&client, &row.trade_id, "settled", None)
                            .await?;
                        self.retire_reserved_roles(&client, &row.trade_id).await?;
                        repo::p2p::finish_trade(&client, &row.trade_id).await?;
                        tracing::info!(trade=%row.trade_id, chain=chain.id(), "otc.temp.token_settled");
                    }
                }
            }
            "settled" | "fee_retained" => {
                // Retry the idempotent trade and offer finalization when a
                // previous completion attempt failed after recording the state.
                self.retire_reserved_roles(&client, &row.trade_id).await?;
                repo::p2p::finish_trade(&client, &row.trade_id).await?;
            }
            _ => {}
        }
        Ok(())
    }

    /// The net reached the payee: record the service fee, sweep what the deal
    /// wallet still holds to the treasury, then recycle once the sweep
    /// confirms. A sweep that cannot be prepared leaves the fee on the
    /// temporary wallet for operations instead of failing the deal.
    async fn token_after_paid(
        &self,
        client: &deadpool_postgres::Client,
        row: &repo::temp_wallets::SettlementRow,
        chain: TokenChain,
        rpcs: &[String],
    ) -> Result<()> {
        repo::p2p::collect_fee(client, &row.trade_id).await?;
        let token = token_contract(&row.body)?.to_string();
        let treasury = self.ensure_treasury(client, chain.id()).await?;
        let balance = self
            .token_custody_balance(chain, rpcs, &row.address, &token)
            .await?;
        if !fee_sweep_required(balance) {
            repo::temp_wallets::return_to_pool(client, &row.wallet_id).await?;
            repo::temp_wallets::set_state(client, &row.trade_id, "settled", None).await?;
            self.retire_reserved_roles(client, &row.trade_id).await?;
            repo::p2p::finish_trade(client, &row.trade_id).await?;
            tracing::info!(trade=%row.trade_id, balance, "otc.temp.token_dust_slot_reused");
            return Ok(());
        }
        let sweep = sweep_amount(balance);
        let material = self.material(row)?;
        let signed = self
            .sign_token_transfer(
                chain,
                rpcs,
                &material,
                &row.address,
                &treasury.address,
                &token,
                &treasury.address,
                sweep,
                true,
            )
            .await;
        let (reference, signed) = match signed {
            Ok(pair) => pair,
            Err(error) => {
                repo::temp_wallets::set_state(
                    client,
                    &row.trade_id,
                    "fee_retained",
                    Some(&error.to_string()),
                )
                .await?;
                self.retire_reserved_roles(client, &row.trade_id).await?;
                repo::p2p::finish_trade(client, &row.trade_id).await?;
                return Ok(());
            }
        };
        if repo::temp_wallets::set_fee_reference(client, &row.trade_id, &reference, &signed).await?
        {
            if let Err(error) = self.broadcast_token(chain, rpcs, &signed).await {
                tracing::warn!(trade=%row.trade_id, error=%error, "otc.temp.token_fee_broadcast_failed");
            }
        }
        Ok(())
    }

    async fn token_custody_balance(
        &self,
        chain: TokenChain,
        rpcs: &[String],
        owner: &str,
        token: &str,
    ) -> Result<u128> {
        match chain {
            TokenChain::Solana => self.solana_token_balance(rpcs, owner, token).await,
            TokenChain::Near => self.near_token_balance(rpcs, token, owner).await,
            TokenChain::Ton => self.ton_token_balance(rpcs, owner, token).await,
        }
    }

    async fn token_native_balance(
        &self,
        chain: TokenChain,
        rpcs: &[String],
        owner: &str,
    ) -> Result<u128> {
        match chain {
            TokenChain::Solana => self.solana_native_balance(rpcs, owner).await,
            TokenChain::Near => self.near_native_balance(rpcs, owner).await,
            TokenChain::Ton => self.ton_native_balance(rpcs, owner).await,
        }
    }

    /// Moves the chain's native gas reserve from the treasury to a deal wallet.
    async fn token_gas(
        &self,
        chain: TokenChain,
        rpcs: &[String],
        treasury: &repo::temp_wallets::TreasuryWallet,
        address: &str,
        amount: u128,
    ) -> Result<(String, Vec<u8>)> {
        if amount == 0 {
            return Err(invalid("native gas funding amount must be positive"));
        }
        let material = self.treasury_material(treasury)?;
        match chain {
            TokenChain::Solana => {
                let recent_blockhash = self.solana_recent_blockhash(rpcs).await?;
                let signed =
                    material.sign_sol_transfer(&super::temp_wallet::solana::SolTransfer {
                        from: base58_32(&treasury.address)?,
                        to: base58_32(address)?,
                        lamports: u64::try_from(amount)
                            .map_err(|_| invalid("SOL gas amount is out of range"))?,
                        recent_blockhash,
                    })?;
                let reference = super::temp_wallet::solana::signature(&signed)?;
                Ok((reference, signed))
            }
            TokenChain::Near => {
                let public = material.public_key()?;
                let public = super::temp_wallet::near::public_key_string(&public)?;
                let nonce = self
                    .near_access_key_nonce(rpcs, &treasury.address, &public)
                    .await?
                    .saturating_add(1);
                let block_hash = self.near_recent_block_hash(rpcs).await?;
                material.sign_near_native_transfer(&super::temp_wallet::near::NearNativeTransfer {
                    to: address.to_string(),
                    amount_yocto: amount,
                    gas: 30_000_000_000_000,
                    nonce,
                    block_hash,
                })
            }
            TokenChain::Ton => {
                let seqno = self.ton_seqno(rpcs, &treasury.address).await?;
                let signed = material.sign_ton_transfer(&super::temp_wallet::ton::TonTransfer {
                    to: address.to_string(),
                    amount: u64::try_from(amount)
                        .map_err(|_| invalid("TON gas amount is out of range"))?,
                    jetton_wallet: None,
                    seqno,
                    now: unix_now(),
                    comment: None,
                })?;
                let reference = super::temp_wallet::ton::message_hash(&signed)?;
                Ok((reference, signed))
            }
        }
    }

    async fn broadcast_token_gas(
        &self,
        client: &deadpool_postgres::Client,
        trade_id: &uuid::Uuid,
        role: &str,
        chain: TokenChain,
        rpcs: &[String],
        treasury: &repo::temp_wallets::TreasuryWallet,
        address: &str,
        amount: u128,
        reference: &str,
        signed: &[u8],
    ) -> Result<()> {
        match self.broadcast_token(chain, rpcs, signed).await {
            Ok(()) => Ok(()),
            Err(error) if chain == TokenChain::Ton && error.to_string().contains("exitcode=33") => {
                match self
                    .ton_message_confirmed(rpcs, reference, &treasury.address)
                    .await?
                {
                    Some(true) => return Ok(()),
                    Some(false) => {
                        repo::temp_wallets::note_gas_error(
                            client,
                            trade_id,
                            role,
                            "TON gas funding transaction failed on chain",
                        )
                        .await?;
                        return Ok(());
                    }
                    None => {}
                }
                // Some TON endpoints report the previous accepted seqno. Keep
                // the replacement durable before broadcasting it so a restart
                // can only replay this exact transfer.
                let material = self.treasury_material(treasury)?;
                let seqno = self
                    .ton_seqno(rpcs, &treasury.address)
                    .await?
                    .saturating_add(1);
                let retry = material.sign_ton_transfer(&super::temp_wallet::ton::TonTransfer {
                    to: address.to_string(),
                    amount: u64::try_from(amount)
                        .map_err(|_| invalid("TON gas amount is out of range"))?,
                    jetton_wallet: None,
                    seqno,
                    now: unix_now(),
                    comment: None,
                })?;
                let retry_reference = super::temp_wallet::ton::message_hash(&retry)?;
                if !repo::temp_wallets::replace_gas_signed(
                    client,
                    trade_id,
                    role,
                    reference,
                    &retry_reference,
                    &retry,
                )
                .await?
                {
                    return Ok(());
                }
                self.broadcast_token(chain, rpcs, &retry).await
            }
            Err(error) => Err(error),
        }
    }

    /// Registers a payee with a NEP-141 token so a transfer to it cannot be
    /// rejected for missing storage.
    async fn near_storage_deposit(
        &self,
        rpcs: &[String],
        row: &repo::temp_wallets::SettlementRow,
        token: &str,
        payee: &str,
    ) -> Result<()> {
        let material = self.material(row)?;
        let public = material.public_key()?;
        let public = super::temp_wallet::near::public_key_string(&public)?;
        let nonce = self
            .near_access_key_nonce(rpcs, &row.address, &public)
            .await?
            .saturating_add(1);
        let block_hash = self.near_recent_block_hash(rpcs).await?;
        let signed =
            material.sign_near_storage_deposit(&super::temp_wallet::near::NearStorageDeposit {
                contract: token.to_string(),
                account_id: payee.to_string(),
                amount_yocto: NEAR_STORAGE_DEPOSIT_YOCTO,
                gas: 30_000_000_000_000,
                nonce,
                block_hash,
            })?;
        self.near_send_transaction(rpcs, &signed).await?;
        tracing::info!(trade=%row.trade_id, payee, "otc.temp.near_storage_deposited");
        Ok(())
    }

    /// Signs a stablecoin transfer from the deal wallet to `recipient` and
    /// returns its on-chain reference together with the exact envelope.
    #[allow(clippy::too_many_arguments)]
    async fn sign_token_transfer(
        &self,
        chain: TokenChain,
        rpcs: &[String],
        material: &WalletMaterial,
        address: &str,
        recipient_owner: &str,
        token: &str,
        recipient: &str,
        amount: u128,
        create_recipient_account: bool,
    ) -> Result<(String, Vec<u8>)> {
        match chain {
            TokenChain::Solana => {
                let owner = base58_32(address)?;
                let mint = base58_32(token)?;
                let destination_owner = base58_32(recipient_owner)?;
                let recent_blockhash = self.solana_recent_blockhash(rpcs).await?;
                let signed =
                    material.sign_spl_transfer(&super::temp_wallet::solana::SplTransfer {
                        source_token_account: super::temp_wallet::solana::associated_token_address(
                            &owner, &mint,
                        ),
                        recipient_token_account:
                            super::temp_wallet::solana::associated_token_address(
                                &destination_owner,
                                &mint,
                            ),
                        owner,
                        recipient_owner: destination_owner,
                        mint,
                        create_recipient_account,
                        amount: u64::try_from(amount)
                            .map_err(|_| invalid("SPL amount is out of range"))?,
                        recent_blockhash,
                    })?;
                let reference = super::temp_wallet::solana::signature(&signed)?;
                Ok((reference, signed))
            }
            TokenChain::Near => {
                let public = material.public_key()?;
                let public = super::temp_wallet::near::public_key_string(&public)?;
                let nonce = self
                    .near_access_key_nonce(rpcs, address, &public)
                    .await?
                    .saturating_add(1);
                let block_hash = self.near_recent_block_hash(rpcs).await?;
                material.sign_near_ft_transfer_with_hash(&super::temp_wallet::near::FtTransfer {
                    receiver_id: token.to_string(),
                    recipient_id: recipient.to_string(),
                    amount,
                    gas: 30_000_000_000_000,
                    nonce,
                    block_hash,
                    memo: None,
                })
            }
            TokenChain::Ton => {
                let jetton_wallet = self
                    .ton_jetton_wallet(&rpcs[0], address, token)
                    .await?
                    .ok_or_else(|| {
                        invalid("the temporary wallet holds no jetton wallet for this token")
                    })?;
                let seqno = self.ton_seqno(rpcs, address).await?;
                let signed = material.sign_ton_transfer(&super::temp_wallet::ton::TonTransfer {
                    to: recipient.to_string(),
                    amount: u64::try_from(amount)
                        .map_err(|_| invalid("jetton amount is out of range"))?,
                    jetton_wallet: Some(jetton_wallet),
                    seqno,
                    now: unix_now(),
                    comment: None,
                })?;
                let reference = super::temp_wallet::ton::message_hash(&signed)?;
                Ok((reference, signed))
            }
        }
    }

    async fn broadcast_token(
        &self,
        chain: TokenChain,
        rpcs: &[String],
        signed: &[u8],
    ) -> Result<()> {
        match chain {
            TokenChain::Solana => {
                self.solana_send_transaction(rpcs, signed).await?;
            }
            TokenChain::Near => {
                self.near_send_transaction(rpcs, signed).await?;
            }
            TokenChain::Ton => {
                self.ton_send_boc(rpcs, signed).await?;
            }
        }
        Ok(())
    }

    async fn token_confirmed(
        &self,
        chain: TokenChain,
        rpcs: &[String],
        reference: &str,
        owner: &str,
    ) -> Result<Option<bool>> {
        match chain {
            TokenChain::Solana => self.solana_signature_confirmed(rpcs, reference).await,
            TokenChain::Near => {
                self.near_transaction_confirmed(rpcs, reference, owner)
                    .await
            }
            TokenChain::Ton => self.ton_message_confirmed(rpcs, reference, owner).await,
        }
    }

    /// True once the payout is provably on chain. TON indexers do not always
    /// resolve an external message by the hash stored in the settlement row, and
    /// the chain answers a replay of that stale envelope with `exitcode=33`, so
    /// the wallet's own jetton transfer history is the confirmation of record.
    async fn token_payout_on_chain(
        &self,
        chain: TokenChain,
        rpcs: &[String],
        wallet: &str,
        payee: &str,
        payout: u128,
    ) -> bool {
        if chain != TokenChain::Ton || payee.is_empty() || payout == 0 {
            return false;
        }
        match self
            .ton_jetton_payout_seen(rpcs, wallet, payee, payout)
            .await
        {
            Ok(seen) => seen,
            Err(error) => {
                tracing::warn!(error=%error, "otc.temp.payout_history_check_failed");
                false
            }
        }
    }

    /// Makes sure a deal wallet holds the native reserve its own payout needs.
    /// Returns `false` while a treasury top-up is in flight.
    async fn ensure_token_native_gas(
        &self,
        client: &deadpool_postgres::Client,
        row: &repo::temp_wallets::SettlementRow,
        chain: TokenChain,
        rpcs: &[String],
    ) -> Result<bool> {
        let required = self.token_native_requirement(chain, rpcs).await?;
        let native = self.token_native_balance(chain, rpcs, &row.address).await?;
        if native >= required {
            return Ok(true);
        }
        let funding = repo::temp_wallets::gas_funding(client, &row.trade_id, &row.role).await?;
        if let Some((_, reference)) = funding.as_ref().filter(|(state, _)| state == "submitted") {
            let reference = reference
                .as_deref()
                .ok_or_else(|| invalid("gas funding reference is missing"))?;
            let treasury = self.ensure_treasury(client, chain.id()).await?;
            match self
                .token_confirmed(chain, rpcs, reference, &treasury.address)
                .await?
            {
                Some(true) => return Ok(false),
                Some(false) => {
                    repo::temp_wallets::note_gas_error(
                        client,
                        &row.trade_id,
                        &row.role,
                        "native gas funding transaction failed on chain",
                    )
                    .await?;
                    return Ok(false);
                }
                None => {}
            }
            let signed = repo::temp_wallets::gas_signed(client, &row.trade_id, &row.role)
                .await?
                .ok_or_else(|| invalid("persisted gas funding transaction is missing"))?;
            if chain == TokenChain::Solana
                && self
                    .solana_transaction_expired(
                        rpcs,
                        reference,
                        &super::temp_wallet::solana::recent_blockhash(&signed)?,
                    )
                    .await?
            {
                repo::temp_wallets::note_gas_error(
                    client,
                    &row.trade_id,
                    &row.role,
                    "Solana gas funding transaction expired without confirmation",
                )
                .await?;
                return Ok(false);
            }
            if let Err(error) = self
                .broadcast_token_gas(
                    client,
                    &row.trade_id,
                    &row.role,
                    chain,
                    rpcs,
                    &treasury,
                    &row.address,
                    required.saturating_sub(native),
                    reference,
                    &signed,
                )
                .await
            {
                repo::temp_wallets::note_gas_broadcast_error(
                    client,
                    &row.trade_id,
                    &row.role,
                    &error.to_string(),
                )
                .await?;
                tracing::warn!(trade=%row.trade_id, chain=chain.id(), error=%error, "otc.temp.token_gas_replay_failed");
            }
            return Ok(false);
        }
        if !repo::temp_wallets::claim_gas(client, &row.trade_id, &row.role, &row.address).await? {
            return Ok(false);
        }
        // Ask the treasury for exactly the missing amount, priced from the chain
        // (Solana rent and ATA creation included), never a fixed constant.
        let shortfall = required.saturating_sub(native);
        let treasury = self.ensure_treasury(client, chain.id()).await?;
        let (reference, signed) = match self
            .token_gas(chain, rpcs, &treasury, &row.address, shortfall)
            .await
        {
            Ok(signed) => signed,
            Err(error) => {
                repo::temp_wallets::note_gas_error(
                    client,
                    &row.trade_id,
                    &row.role,
                    &error.to_string(),
                )
                .await?;
                return Err(error);
            }
        };
        if !repo::temp_wallets::set_gas_signed(
            client,
            &row.trade_id,
            &row.role,
            &reference,
            &signed,
        )
        .await?
        {
            return Ok(false);
        }
        if let Err(error) = self
            .broadcast_token_gas(
                client,
                &row.trade_id,
                &row.role,
                chain,
                rpcs,
                &treasury,
                &row.address,
                shortfall,
                &reference,
                &signed,
            )
            .await
        {
            repo::temp_wallets::note_gas_broadcast_error(
                client,
                &row.trade_id,
                &row.role,
                &error.to_string(),
            )
            .await?;
            tracing::warn!(trade=%row.trade_id, chain=chain.id(), error=%error, "otc.temp.token_gas_broadcast_failed");
        }
        tracing::info!(trade=%row.trade_id, chain=chain.id(), required, shortfall, reference, "otc.temp.token_gas_funding_submitted");
        Ok(false)
    }

    /// Native gas a deal wallet must hold before it signs. Solana is priced from
    /// the live rent-exempt minimums: the wallet keeps its own rent-exempt
    /// balance and a payout may also create an associated token account (the
    /// Intents deposit address or the payee's ATA), whose rent the sender pays.
    async fn token_native_requirement(&self, chain: TokenChain, rpcs: &[String]) -> Result<u128> {
        let reserve = chain.gas_reserve();
        if chain != TokenChain::Solana {
            return Ok(reserve);
        }
        let account_rent = self.solana_rent_exempt(rpcs, 0).await?;
        let ata_rent = self
            .solana_rent_exempt(rpcs, SOLANA_TOKEN_ACCOUNT_BYTES)
            .await?;
        Ok(account_rent
            .saturating_add(ata_rent)
            .saturating_add(SOLANA_FEE_BUFFER_LAMPORTS)
            .max(reserve))
    }

    /// Returns a deposit once its deal closes without a payout. The envelope is
    /// signed by the deal wallet itself and persisted before broadcast; a wallet
    /// with a persisted payout envelope is never refunded, so a refund cannot
    /// race a payout.
    async fn refund_tick(&self) -> Result<()> {
        if !self.cfg.temp_wallets {
            return Ok(());
        }
        let client = self.pool.get().await?;
        let rows = repo::temp_wallets::refundable_settlements(&client).await?;
        drop(client);
        for row in rows {
            if let Err(error) = self.refund_settlement(&row).await {
                tracing::warn!(trade=%row.trade_id, error=%error, "otc.temp.refund_failed");
                let client = self.pool.get().await?;
                repo::temp_wallets::note_error(&client, &row.trade_id, &error.to_string()).await?;
            }
        }
        Ok(())
    }

    async fn refund_settlement(&self, row: &repo::temp_wallets::SettlementRow) -> Result<()> {
        let client = self.pool.get().await?;
        let chain = TokenChain::parse(&row.chain);
        let rpcs = chain
            .map(|chain| self.cfg.p2p_chain_endpoints(chain.id()))
            .unwrap_or(None);
        match row.state.as_str() {
            "refund_claim" => {
                // Nothing is broadcast before the envelope is persisted.
                repo::temp_wallets::set_state(
                    &client,
                    &row.trade_id,
                    "awaiting_payment",
                    Some("recovered a stale refund claim"),
                )
                .await?;
            }
            "awaiting_payment" => {
                if !repo::temp_wallets::claim_refund(&client, &row.trade_id).await? {
                    return Ok(());
                }
                let payer = row.body["usdt_payer"]
                    .as_str()
                    .ok_or_else(|| invalid("deal payer is missing"))?;
                let balance = self.refund_balance(row, chain, rpcs).await?;
                if balance == 0 {
                    self.release_refunded(
                        &client,
                        row,
                        "the temporary wallet holds nothing to return",
                    )
                    .await?;
                    tracing::info!(trade=%row.trade_id, "otc.temp.refund_empty");
                    return Ok(());
                }
                if !self.refund_gas(&client, row, chain, rpcs).await? {
                    repo::temp_wallets::set_state(
                        &client,
                        &row.trade_id,
                        "awaiting_payment",
                        Some("temporary wallet gas funding is in progress"),
                    )
                    .await?;
                    return Ok(());
                }
                let (reference, signed) =
                    self.sign_refund(row, chain, rpcs, payer, balance).await?;
                repo::temp_wallets::set_refund_reference(
                    &client,
                    &row.trade_id,
                    &reference,
                    &signed,
                )
                .await?;
                if let Err(error) = self.broadcast_refund(row, chain, rpcs, &signed).await {
                    tracing::warn!(trade=%row.trade_id, error=%error, "otc.temp.refund_broadcast_failed");
                }
                tracing::info!(trade=%row.trade_id, reference, balance, "otc.temp.refund_sent");
            }
            "refund_submitted" => {
                let reference = row
                    .reference
                    .as_deref()
                    .ok_or_else(|| invalid("refund reference is missing"))?;
                match self.refund_confirmed(row, chain, rpcs, reference).await? {
                    None => {
                        if let Some(signed) = &row.payout_signed_transaction {
                            if let Err(error) =
                                self.broadcast_refund(row, chain, rpcs, signed).await
                            {
                                tracing::warn!(trade=%row.trade_id, error=%error, "otc.temp.refund_replay_failed");
                            }
                        }
                    }
                    Some(false) => {
                        repo::temp_wallets::set_state(
                            &client,
                            &row.trade_id,
                            "failed",
                            Some("refund transfer failed on chain"),
                        )
                        .await?;
                    }
                    Some(true) => {
                        self.release_refunded(&client, row, "the deposit went back to the payer")
                            .await?;
                        tracing::info!(trade=%row.trade_id, "otc.temp.refunded");
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    async fn release_refunded(
        &self,
        client: &deadpool_postgres::Client,
        row: &repo::temp_wallets::SettlementRow,
        note: &str,
    ) -> Result<()> {
        repo::temp_wallets::set_state(client, &row.trade_id, "refunded", Some(note)).await?;
        self.recycle(client, row).await?;
        self.retire_reserved_roles(client, &row.trade_id).await
    }

    async fn refund_balance(
        &self,
        row: &repo::temp_wallets::SettlementRow,
        chain: Option<TokenChain>,
        rpcs: Option<&[String]>,
    ) -> Result<u128> {
        match chain {
            Some(chain) => {
                let rpcs = rpcs
                    .ok_or_else(|| invalid("temporary-wallet RPC endpoints are not configured"))?;
                let token = token_contract(&row.body)?;
                self.token_custody_balance(chain, rpcs, &row.address, token)
                    .await
            }
            None => {
                let net = self.temp_net(&row.chain, &row.body)?;
                self.erc20_balance_of(&net, &row.address, &json!("latest"))
                    .await
            }
        }
    }

    async fn refund_gas(
        &self,
        client: &deadpool_postgres::Client,
        row: &repo::temp_wallets::SettlementRow,
        chain: Option<TokenChain>,
        rpcs: Option<&[String]>,
    ) -> Result<bool> {
        match chain {
            Some(chain) => {
                let rpcs = rpcs
                    .ok_or_else(|| invalid("temporary-wallet RPC endpoints are not configured"))?;
                self.ensure_token_native_gas(client, row, chain, rpcs).await
            }
            None => {
                let net = self.temp_net(&row.chain, &row.body)?;
                self.ensure_temp_gas(
                    client,
                    &row.trade_id,
                    &row.role,
                    &row.chain,
                    &net,
                    &row.address,
                )
                .await
            }
        }
    }

    async fn sign_refund(
        &self,
        row: &repo::temp_wallets::SettlementRow,
        chain: Option<TokenChain>,
        rpcs: Option<&[String]>,
        payer: &str,
        balance: u128,
    ) -> Result<(String, Vec<u8>)> {
        let material = self.material(row)?;
        match chain {
            Some(chain) => {
                let rpcs = rpcs
                    .ok_or_else(|| invalid("temporary-wallet RPC endpoints are not configured"))?;
                let token = token_contract(&row.body)?;
                self.sign_token_transfer(
                    chain,
                    rpcs,
                    &material,
                    &row.address,
                    payer,
                    token,
                    payer,
                    balance,
                    true,
                )
                .await
            }
            None => {
                let net = self.temp_net(&row.chain, &row.body)?;
                let signed = self
                    .evm_sign_temp_token_transfer(
                        &material,
                        &net,
                        temp_token(&row.body)?,
                        payer,
                        balance,
                    )
                    .await?;
                Ok((super::chain::evm_transaction_hash(&signed), signed))
            }
        }
    }

    async fn broadcast_refund(
        &self,
        row: &repo::temp_wallets::SettlementRow,
        chain: Option<TokenChain>,
        rpcs: Option<&[String]>,
        signed: &[u8],
    ) -> Result<()> {
        match chain {
            Some(chain) => {
                let rpcs = rpcs
                    .ok_or_else(|| invalid("temporary-wallet RPC endpoints are not configured"))?;
                self.broadcast_token(chain, rpcs, signed).await
            }
            None => {
                let net = self.temp_net(&row.chain, &row.body)?;
                self.evm_send_raw(&net, signed).await.map(|_| ())
            }
        }
    }

    async fn refund_confirmed(
        &self,
        row: &repo::temp_wallets::SettlementRow,
        chain: Option<TokenChain>,
        rpcs: Option<&[String]>,
        reference: &str,
    ) -> Result<Option<bool>> {
        match chain {
            Some(chain) => {
                let rpcs = rpcs
                    .ok_or_else(|| invalid("temporary-wallet RPC endpoints are not configured"))?;
                self.token_confirmed(chain, rpcs, reference, &row.address)
                    .await
            }
            None => {
                let net = self.temp_net(&row.chain, &row.body)?;
                let receipt = self
                    .evm_agree(&net, "eth_getTransactionReceipt", json!([reference]))
                    .await?;
                if receipt.is_null() {
                    return Ok(None);
                }
                Ok(Some(super::chain::number(&receipt["status"])? == 1))
            }
        }
    }

    async fn solana_settle(&self, row: &repo::temp_wallets::SettlementRow) -> Result<()> {
        self.token_custody_settle(row, TokenChain::Solana).await
    }

    async fn near_settle(&self, row: &repo::temp_wallets::SettlementRow) -> Result<()> {
        self.token_custody_settle(row, TokenChain::Near).await
    }

    async fn ton_settle(&self, row: &repo::temp_wallets::SettlementRow) -> Result<()> {
        self.token_custody_settle(row, TokenChain::Ton).await
    }

    /// The booked EVER amount and recipient of a deal's payout.
    fn ever_payout_terms(row: &repo::temp_wallets::EverPayoutRow) -> Result<(u128, String)> {
        let units = amount::integer(
            row.body["ever_units"]
                .as_str()
                .ok_or_else(|| invalid("deal EVER terms are missing"))?,
        )?;
        if units == 0 {
            return Err(invalid("deal EVER amount must be positive"));
        }
        let payee = row.body["ever_payee"]
            .as_str()
            .ok_or_else(|| invalid("deal EVER payee is missing"))?
            .to_string();
        Ok((units, payee))
    }

    async fn ever_settlement_tick(&self) -> Result<()> {
        if !self.cfg.temp_wallets {
            return Ok(());
        }
        let client = self.pool.get().await?;
        let rows = repo::temp_wallets::due_ever_payouts(&client).await?;
        drop(client);
        for row in rows {
            if let Err(error) = self.settle_ever(&row).await {
                tracing::warn!(trade=%row.trade_id, error=%error, "otc.temp.ever_failed");
                let client = self.pool.get().await?;
                repo::temp_wallets::note_ever_error(&client, &row.trade_id, &error.to_string())
                    .await?;
            }
        }
        Ok(())
    }

    async fn settle_ever(&self, row: &repo::temp_wallets::EverPayoutRow) -> Result<()> {
        let client = self.pool.get().await?;
        if row.ever_state.as_deref() == Some("submitted") {
            let reference = row
                .ever_reference
                .as_deref()
                .ok_or_else(|| invalid("EVER payout reference is missing"))?;
            let data = self
                .ever_agree(
                    "query($id:String!){transactions(filter:{in_msg:{eq:$id}},limit:1){id aborted compute{success}}}",
                    json!({"id": reference}),
                )
                .await?;
            let Some(transaction) = data["transactions"]
                .as_array()
                .and_then(|rows| rows.first())
            else {
                // A message that never reached the chain expires, and replaying
                // it would keep failing forever. Sign a fresh one instead.
                if row.ever_attempts >= 12 {
                    let (units, payee) = Self::ever_payout_terms(row)?;
                    let material = self.material_for(
                        &row.chain,
                        row.derivation_index,
                        &row.salt,
                        &row.key_ciphertext,
                    )?;
                    let (fresh, boc) = self.ever_sign_temp_transfer(&material, &payee, units)?;
                    if !repo::temp_wallets::resign_ever(
                        &client,
                        &row.trade_id,
                        &fresh,
                        boc.as_bytes(),
                    )
                    .await?
                    {
                        return Ok(());
                    }
                    self.ever_send_boc(&boc).await?;
                    tracing::info!(trade=%row.trade_id, reference=%fresh, "otc.temp.ever_resubmitted");
                    return Ok(());
                }
                if let Some(signed) = row.ever_signed_message.as_deref() {
                    let boc = std::str::from_utf8(signed)
                        .map_err(|_| invalid("persisted EVER message is malformed"))?;
                    // The exact signed message is durable before this call;
                    // replaying it is safe if the first RPC response was lost.
                    self.ever_send_boc(boc).await?;
                }
                repo::temp_wallets::note_ever_error(
                    &client,
                    &row.trade_id,
                    "EVER payout message is not included yet",
                )
                .await?;
                return Ok(());
            };
            if transaction["aborted"] == true || transaction["compute"]["success"] != true {
                repo::temp_wallets::set_ever_state(
                    &client,
                    &row.trade_id,
                    "failed",
                    None,
                    Some("EVER payout transaction aborted"),
                )
                .await?;
                return Ok(());
            }
            // The buyer receives EVER first. The USD worker only releases the
            // withheld seller stablecoin once this row is marked paid, so a
            // seller can never be paid before the buyer has the asset.
            repo::temp_wallets::set_ever_state(&client, &row.trade_id, "paid", None, None).await?;
            repo::temp_wallets::delete_role(&client, &row.trade_id, "ever").await?;
            // Legacy rows already had their USD net delivered. New rows stay in
            // awaiting_payment until the USD worker forwards the withheld net.
            if matches!(
                repo::temp_wallets::settlement_state(&client, &row.trade_id)
                    .await?
                    .as_deref(),
                Some("settled" | "fee_retained")
            ) {
                repo::p2p::finish_trade(&client, &row.trade_id).await?;
            }
            tracing::info!(trade=%row.trade_id, reference, "otc.temp.ever_paid");
            return Ok(());
        }
        if !repo::temp_wallets::claim_ever_payout(&client, &row.trade_id).await? {
            return Ok(());
        }
        let (units, payee) = Self::ever_payout_terms(row)?;
        let balance = super::chain::number(&self.ever_account(&row.address).await?["balance"])?;
        // The deposit carries the booked amount plus `p2p_ever_fee_reserve`,
        // minus the receiving transaction's own fee. Only the outgoing cost has
        // to be covered from what actually arrived.
        let needed = units
            .checked_add(EVER_PAYOUT_FEE_ALLOWANCE_UNITS)
            .ok_or_else(|| invalid("EVER payout amount overflow"))?;
        if balance < needed {
            repo::temp_wallets::set_ever_state(
                &client,
                &row.trade_id,
                "pending",
                None,
                Some("temporary EVER wallet is not funded enough for payout"),
            )
            .await?;
            return Ok(());
        }
        let material = self.material_for(
            &row.chain,
            row.derivation_index,
            &row.salt,
            &row.key_ciphertext,
        )?;
        let (reference, boc) = self.ever_sign_temp_transfer(&material, &payee, units)?;
        if !repo::temp_wallets::set_ever_signed(&client, &row.trade_id, &reference, boc.as_bytes())
            .await?
        {
            return Ok(());
        }
        self.ever_send_boc(&boc).await?;
        tracing::info!(trade=%row.trade_id, reference, attempts=%row.ever_attempts, "otc.temp.ever_submitted");
        Ok(())
    }

    fn treasury_material(
        &self,
        treasury: &repo::temp_wallets::TreasuryWallet,
    ) -> Result<WalletMaterial> {
        let seed = temp_wallet::open(&self.secrets_key, &treasury.salt, &treasury.key_ciphertext)?;
        let chain = temp_wallet::Chain::parse(&treasury.chain)?;
        let index = u32::try_from(treasury.derivation_index)
            .map_err(|_| invalid("treasury wallet derivation index is invalid"))?;
        WalletMaterial::from_seed(chain, &seed[..], index, treasury.raw)
    }

    /// A terminal USD payout retires the roles that were reserved at Accept
    /// but never funded. The `ever` row is not retired here: the EVER worker
    /// forwards the buyer's EVER first and deletes that wallet once the payout
    /// is verified, before this USD leg is released (spec §6.1 step 11,
    /// §7 rule 4).
    async fn retire_reserved_roles(
        &self,
        client: &deadpool_postgres::Client,
        trade_id: &uuid::Uuid,
    ) -> Result<()> {
        repo::temp_wallets::delete_role(client, trade_id, "usd_out").await
    }

    /// The net reached the payee: record the fee as collected, sweep the desk's
    /// funds, then recycle the wallet once the sweep settles.
    async fn after_paid(
        &self,
        client: &deadpool_postgres::Client,
        row: &repo::temp_wallets::SettlementRow,
    ) -> Result<()> {
        repo::p2p::collect_fee(client, &row.trade_id).await?;
        let treasury = self.ensure_treasury(client, &row.chain).await?;
        let recipient = treasury.address;
        let net = self.temp_net(&row.chain, &row.body)?;
        let material = self.material(row)?;
        // A cross-network route may consume part of the withheld fee; sweep what
        // is actually left instead of leaving dust that ops has to recover. A
        // reserve payout fronted the net, so the withheld deposit is desk funds
        // and the whole balance is swept.
        let balance = self
            .erc20_balance_of(&net, &row.address, &json!("latest"))
            .await?;
        if !fee_sweep_required(balance) {
            repo::temp_wallets::return_to_pool(client, &row.wallet_id).await?;
            repo::temp_wallets::set_state(client, &row.trade_id, "settled", None).await?;
            self.retire_reserved_roles(client, &row.trade_id).await?;
            repo::p2p::finish_trade(client, &row.trade_id).await?;
            tracing::info!(trade=%row.trade_id, balance, "otc.temp.dust_slot_reused");
            return Ok(());
        }
        // Once accumulated fees reach $1, sweep the entire remaining token
        // balance. On cross-network settlements the Intents input itself can
        // consume part of the withheld fee, so the current balance is the
        // authoritative amount owned by the platform.
        let sweep = sweep_amount(balance);
        if sweep == 0 {
            repo::temp_wallets::set_state(
                client,
                &row.trade_id,
                "fee_retained",
                Some("nothing is left on the temporary wallet for the service fee"),
            )
            .await?;
            self.retire_reserved_roles(client, &row.trade_id).await?;
            repo::p2p::finish_trade(client, &row.trade_id).await?;
            return Ok(());
        }
        let signed = match self
            .evm_sign_temp_token_transfer(
                &material,
                &net,
                temp_token(&row.body)?,
                &recipient,
                sweep,
            )
            .await
        {
            Ok(signed) => signed,
            Err(error) => {
                // The net is already delivered; retain the fee for ops if the
                // treasury sweep cannot be prepared safely.
                repo::temp_wallets::set_state(
                    client,
                    &row.trade_id,
                    "fee_retained",
                    Some(&error.to_string()),
                )
                .await?;
                self.retire_reserved_roles(client, &row.trade_id).await?;
                repo::p2p::finish_trade(client, &row.trade_id).await?;
                return Ok(());
            }
        };
        let reference = super::chain::evm_transaction_hash(&signed);
        if repo::temp_wallets::set_fee_reference(client, &row.trade_id, &reference, &signed).await?
        {
            self.evm_send_raw(&net, &signed).await?;
        }
        Ok(())
    }

    /// `create_based_on`: same seed, next index, fresh salt and ciphertext. The
    /// child is kept in the reusable pool until a future deal attaches it.
    async fn recycle(
        &self,
        client: &deadpool_postgres::Client,
        row: &repo::temp_wallets::SettlementRow,
    ) -> Result<()> {
        let child = self.material(row)?.derive_next()?;
        let sealed = temp_wallet::seal(&self.secrets_key, child.seed())?;
        repo::temp_wallets::insert(
            client,
            &uuid::Uuid::new_v4(),
            None,
            row.role.as_str(),
            &row.chain,
            &child.address()?,
            child.derivation_index(),
            &sealed.salt,
            &sealed.ciphertext,
            Some(&row.wallet_id),
            false,
        )
        .await?;
        repo::temp_wallets::set_status(client, &row.wallet_id, "recycled").await
    }
}

/// Stablecoin custody chains that have a maintained SDK signer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TokenChain {
    Solana,
    Near,
    Ton,
}

impl TokenChain {
    fn parse(id: &str) -> Option<Self> {
        match id {
            "solana" => Some(Self::Solana),
            "near" => Some(Self::Near),
            "ton" => Some(Self::Ton),
            _ => None,
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Solana => "solana",
            Self::Near => "near",
            Self::Ton => "ton",
        }
    }

    /// Native gas a deal wallet needs before it can sign its own payout.
    fn gas_reserve(self) -> u128 {
        match self {
            // A Solana temp wallet must also fund ATA creation for the NEAR
            // Intents deposit address, whose rent is ~0.00204 SOL.
            Self::Solana => 3_000_000,
            // Lowered gas reserve (~0.0001 NEAR).
            Self::Near => 100_000_000_000_000_000_000,
            // Reserve for a TON wallet/jetton transfer (~0.5 TON).
            Self::Ton => 500_000_000,
        }
    }
}

fn gas_topup_assets(chain: &str) -> Result<(Asset, Asset)> {
    if super::config::evm_chain_id(chain).is_none() {
        return Err(invalid("gas top-up assets require an EVM network"));
    }
    let native_symbol = match chain {
        "polygon-pos" => "WMATIC",
        "avalanche-c" => "WAVAX",
        _ => "WETH",
    };
    let usdt = Asset::new("USDT", Some(chain))
        .map_err(|_| invalid("cannot build chain-specific USDT asset for gas top-up"))?;
    let native = Asset::new(native_symbol, Some(chain))
        .map_err(|_| invalid("cannot build native asset for gas top-up"))?;
    Ok((usdt, native))
}

/// Usual NEP-141 storage cost for one account (0.00125 NEAR).
const NEAR_STORAGE_DEPOSIT_YOCTO: u128 = 1_250_000_000_000_000_000_000;

/// Data bytes in an SPL token account, i.e. the rent a deal wallet pays when it
/// creates the associated token account of a payout recipient or Intents
/// deposit address.
const SOLANA_TOKEN_ACCOUNT_BYTES: usize = 165;
/// Signature fee plus headroom for the payout's compute budget.
const SOLANA_FEE_BUFFER_LAMPORTS: u128 = 10_000;

fn unix_now() -> u32 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as u32)
        .unwrap_or(0)
}

fn base58_32(value: &str) -> Result<[u8; 32]> {
    bs58::decode(value)
        .into_vec()
        .map_err(|_| invalid("temporary wallet address is not base58"))?
        .try_into()
        .map_err(|_| invalid("temporary wallet address has the wrong length"))
}

/// The stablecoin contract the temporary wallet was funded with.
fn token_contract(body: &Value) -> Result<&str> {
    // The custody wallet transacts in the token it actually holds. For
    // cross-network deals `usdt_contract` names the final stablecoin, not the
    // source mint, so the temporary wallet's own token must win.
    body["temp_wallet"]["token"]
        .as_str()
        .or_else(|| body["usdt_contract"].as_str())
        .or_else(|| body["output_contract"].as_str())
        .or_else(|| body["stablecoin_contract"].as_str())
        .ok_or_else(|| invalid("temporary wallet token is missing"))
}

/// The source ERC-20 contract of the temporary wallet.
fn temp_token(body: &Value) -> Result<&str> {
    body["temp_wallet"]["token"]
        .as_str()
        .or_else(|| body["stablecoin_contract"].as_str())
        .or_else(|| body["usdt_contract"].as_str())
        .ok_or_else(|| invalid("temporary wallet token is missing"))
}

/// Returns the withheld fee; the net must be positive and never exceed gross.
fn fee_split(gross: u128, payout: u128) -> Result<u128> {
    if payout == 0 || payout > gross {
        return Err(invalid("deal fee terms are inconsistent"));
    }
    Ok(gross - payout)
}

/// Whether the deal routes Intents output straight to the payee. Older deals
/// predate the field and keep the custodial output-wallet route.
fn direct_delivery(body: &Value) -> bool {
    body["intents_delivery"].as_str() == Some("direct")
}

/// Units swept to the fee/treasury recipient once the net is delivered.
///
/// A direct or Intents payout leaves the withheld fee on the temporary wallet,
/// so only the fee is swept. A reserve payout fronted the net from platform
/// inventory, so the whole withheld deposit belongs to the desk and is swept.
fn sweep_amount(balance: u128) -> u128 {
    balance
}

fn fee_sweep_required(balance: u128) -> bool {
    balance >= FEE_SWEEP_THRESHOLD_UNITS
}

/// Reads the delivered atomic amount from a 1Click status payload.
fn intents_output(status: &NearSwapStatus) -> Option<u128> {
    let details = status.raw.get("swapDetails").unwrap_or(&Value::Null);
    let value = status
        .output_amount
        .clone()
        .or_else(|| {
            crate::route_engine::first_string(details, &["amountOut", "amount_out", "outputAmount"])
        })
        .or_else(|| {
            crate::route_engine::first_string(
                &status.raw,
                &["amountOut", "amount_out", "outputAmount"],
            )
        })
        .or_else(|| {
            crate::route_engine::first_string(
                details,
                &["amountOutFormatted", "amount_out_formatted"],
            )
        })?;
    if value.contains('.') {
        amount::units(&value, 6).ok()
    } else {
        value.parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        direct_delivery, fee_split, fee_sweep_required, gas_topup_assets, intents_output,
        sweep_amount,
    };
    use crate::route_engine::NearSwapStatus;
    use serde_json::json;

    #[test]
    fn sweep_moves_the_full_accumulated_treasury_balance() {
        assert_eq!(sweep_amount(100_000_000), 100_000_000);
        assert_eq!(sweep_amount(2_000_000), 2_000_000);
        assert_eq!(sweep_amount(0), 0);
    }

    #[test]
    fn dust_below_one_usd_keeps_the_same_wallet_slot_available() {
        assert!(!fee_sweep_required(999_999));
        assert!(fee_sweep_required(1_000_000));
    }

    #[test]
    fn fee_is_withheld_from_the_gross_deposit() {
        assert_eq!(fee_split(103_000_000, 100_000_000).unwrap(), 3_000_000);
        assert_eq!(fee_split(30_900_000, 30_000_000).unwrap(), 900_000);
        assert!(fee_split(1_000, 0).is_err());
        assert!(fee_split(1_000, 1_001).is_err());
    }

    #[test]
    fn direct_delivery_is_opt_in_and_legacy_deals_stay_custodial() {
        assert!(direct_delivery(&json!({"intents_delivery": "direct"})));
        assert!(!direct_delivery(&json!({"intents_delivery": "custodial"})));
        // Deals that predate the field keep the output-wallet route.
        assert!(!direct_delivery(&json!({})));
    }

    #[test]
    fn treasury_gas_topups_use_chain_specific_stablecoin_and_native_assets() {
        for (chain, native) in [
            ("ethereum", "WETH"),
            ("base", "WETH"),
            ("polygon-pos", "WMATIC"),
            ("avalanche-c", "WAVAX"),
        ] {
            let (usdt, gas) = gas_topup_assets(chain).unwrap();
            assert_eq!(usdt.to_string(), format!("USDT@{chain}"));
            assert_eq!(gas.to_string(), format!("{native}@{chain}"));
        }
        assert!(gas_topup_assets("solana").is_err());
    }

    #[test]
    fn intents_output_reads_atomic_and_formatted_amounts() {
        let atomic = NearSwapStatus {
            status: "SUCCESS".into(),
            output_amount: Some("29000000".into()),
            raw: json!({}),
        };
        assert_eq!(intents_output(&atomic), Some(29_000_000));
        let formatted = NearSwapStatus {
            status: "SUCCESS".into(),
            output_amount: None,
            raw: json!({"swapDetails":{"amountOutFormatted":"29.0"}}),
        };
        assert_eq!(intents_output(&formatted), Some(29_000_000));
        let details = NearSwapStatus {
            status: "SUCCESS".into(),
            output_amount: None,
            raw: json!({"swapDetails":{"amountOut":"29000000"}}),
        };
        assert_eq!(intents_output(&details), Some(29_000_000));
    }
}
