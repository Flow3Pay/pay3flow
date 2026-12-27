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
    error::{invalid, Error, Result},
    p2p::{intents_memo, intents_output},
    repo,
    temp_wallet::{self, WalletMaterial},
    Service,
};
use crate::route_engine::{
    Amount, Asset, NearPairUnavailable, NearQuote, NearQuoteHttpError, NearQuoteRequest,
};
use serde_json::{json, Value};

mod pool;

const FEE_SWEEP_THRESHOLD_UNITS: u128 = 1_000_000;
/// An EverWallet `sendTransaction` costs a few thousand nEver. The payer's
/// `p2p_ever_fee_reserve` is added to the deposit, but the receiving
/// transaction charges its own fee from that value, so the temporary wallet
/// never holds the reserve in full and must not be asked for it again.
const EVER_PAYOUT_FEE_ALLOWANCE_UNITS: u128 = 2_000_000;

fn ever_required_balance(units: u128) -> Result<u128> {
    units
        .checked_add(EVER_PAYOUT_FEE_ALLOWANCE_UNITS)
        .ok_or_else(|| invalid("EVER payout amount overflow"))
}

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
                        let required = match self
                            .token_native_requirement(TokenChain::Solana, &rpcs)
                            .await
                        {
                            Ok(required) => required.saturating_mul(2),
                            Err(error) => {
                                status.insert(
                                    chain.to_string(),
                                    json!({
                                        "ready": false, "treasury_address": treasury.address,
                                        "reason": format!("Solana rent lookup failed: {error}"),
                                    }),
                                );
                                continue;
                            }
                        };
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
                        let required = pool::TON_TREASURY_MINIMUM;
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
            let ready = client.query_one(
                "SELECT count(*) FROM otc_temp_wallets WHERE chain=$1 AND status='active' AND pool_state='ready'",
                &[chain],
            ).await;
            match ready {
                Ok(row) => {
                    let count: i64 = row.get(0);
                    entry.insert("ready_wallets".into(), json!(count));
                    if count == 0
                        && TokenChain::parse(chain).is_some()
                        && entry.get("ready") == Some(&Value::Bool(true))
                    {
                        entry.insert("ready".into(), json!(false));
                        entry.insert(
                            "reason".into(),
                            json!("no verified temporary wallet is available yet"),
                        );
                    }
                }
                Err(_) => {
                    entry.insert("ready".into(), json!(false));
                    entry.insert("reason".into(), json!("temporary wallet pool unavailable"));
                }
            }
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
            "note": "The treasury wallet pays temporary-wallet gas. Readiness checks a chain-specific native balance threshold for the deal-wallet reserve and the treasury's own fees, then reports whether the treasury is also the configured fee recipient. Token inventory and quote availability are checked separately.",
        })
    }

    pub(crate) async fn temp_settlement_tick(&self) -> Result<()> {
        if !self.cfg.temp_wallets {
            return Ok(());
        }
        let mut worker = self.pool.get().await?;
        let lock = worker.transaction().await?;
        if !repo::temp_wallets::lock_settlement_worker(&lock).await? {
            return Ok(());
        }
        let client = self.pool.get().await?;
        // Provision durable treasuries for every network whose temp-wallet
        // signer and independent RPC pair are configured. These rows are
        // operator-funded and never recycled or deleted.
        for chain in self.cfg.temp_wallet_networks() {
            if let Err(error) = self.ensure_treasury(&client, &chain).await {
                tracing::warn!(%chain, %error, "otc.temp.treasury_provision_failed");
            }
        }
        drop(client);
        self.reconcile_submitted_gas().await?;
        // Top up treasury gas before processing settlements so deal wallets can
        // always be funded.
        if let Err(error) = self.treasury_gas_topup_tick().await {
            tracing::warn!(error=%error, "otc.temp.gas_topup_tick_failed");
        }
        let client = self.pool.get().await?;
        let rows = repo::temp_wallets::due_settlements(&client).await?;
        drop(client);
        for row in rows {
            let result = self.settle_temp(&row).await;
            let client = self.pool.get().await?;
            repo::temp_wallets::mark_polled(&client, &row.trade_id).await?;
            if let Err(error) = result {
                tracing::warn!(trade=%row.trade_id, error=%error, "otc.temp.settlement_failed");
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
        if let Err(error) = self.temp_pool_tick().await {
            tracing::warn!(%error, "otc.temp.pool_failed");
        }
        lock.rollback().await?;
        Ok(())
    }

    fn temp_net(&self, chain: &str, body: &Value) -> Result<super::chain::EvmNet> {
        self.temp_evm_net(chain, temp_token(body)?)
    }

    fn temp_evm_net(&self, chain: &str, token: &str) -> Result<super::chain::EvmNet> {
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
            usdt: token.to_string(),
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

    pub(super) async fn reconcile_submitted_gas(&self) -> Result<()> {
        let client = self.pool.get().await?;
        for funding in repo::temp_wallets::gas_to_reconcile(&client).await? {
            if let Err(error) = self.reconcile_gas_transfer(&client, &funding).await {
                tracing::warn!(trade=%funding.trade_id, role=%funding.role, %error, "otc.temp.gas_reconciliation_failed");
            }
        }
        Ok(())
    }

    async fn reconcile_gas_transfer(
        &self,
        client: &deadpool_postgres::Client,
        funding: &repo::temp_wallets::SubmittedGas,
    ) -> Result<()> {
        let chain = funding
            .chain
            .as_deref()
            .ok_or_else(|| invalid("gas network is missing"))?;
        let reference = funding
            .reference
            .as_deref()
            .ok_or_else(|| invalid("gas reference is missing"))?;
        let signed = funding
            .signed
            .as_deref()
            .ok_or_else(|| invalid("signed gas transaction is missing"))?;
        let result = if let Some(token_chain) = TokenChain::parse(chain) {
            let rpcs = self
                .cfg
                .p2p_chain_endpoints(chain)
                .ok_or_else(|| invalid("gas network endpoints are missing"))?;
            let sender = match &funding.sender {
                Some(sender) => sender.clone(),
                None => {
                    repo::temp_wallets::treasury(client, chain)
                        .await?
                        .ok_or_else(|| invalid("gas treasury is missing"))?
                        .address
                }
            };
            let result = if token_chain == TokenChain::Ton {
                self.ton_message_confirmed(
                    rpcs,
                    reference,
                    &sender,
                    Some(signed),
                    Some(&funding.address),
                )
                .await?
            } else {
                self.token_confirmed(token_chain, rpcs, reference, &sender, Some(signed))
                    .await?
            };
            if result.is_none() {
                if self
                    .token_transaction_expired(token_chain, rpcs, reference, &sender, signed)
                    .await?
                {
                    return repo::temp_wallets::note_gas_error(
                        client,
                        &funding.trade_id,
                        &funding.role,
                        Some(reference),
                        "native gas funding expired before execution",
                    )
                    .await;
                }
                if !funding.overdue {
                    self.note_gas_broadcast(
                        client,
                        &funding.trade_id,
                        &funding.role,
                        reference,
                        self.broadcast_token(token_chain, rpcs, signed).await,
                    )
                    .await?;
                }
            }
            result
        } else {
            let net = self.temp_evm_net(chain, self.cfg.p2p_usdt())?;
            let result = self.evm_finalized_receipt(&net, reference).await?;
            if result.is_none() && !funding.overdue {
                self.note_gas_broadcast(
                    client,
                    &funding.trade_id,
                    &funding.role,
                    reference,
                    self.evm_send_raw(&net, signed).await.map(|_| ()),
                )
                .await?;
            }
            result
        };
        match result {
            Some(true) => {
                repo::temp_wallets::complete_gas(
                    client,
                    &funding.trade_id,
                    &funding.role,
                    reference,
                )
                .await
            }
            Some(false) => {
                repo::temp_wallets::note_gas_error(
                    client,
                    &funding.trade_id,
                    &funding.role,
                    Some(reference),
                    "native gas funding failed on chain",
                )
                .await
            }
            None => Ok(()),
        }
    }

    async fn funded_evm_transfer(
        &self,
        client: &deadpool_postgres::Client,
        row: &repo::temp_wallets::SettlementRow,
        material: &WalletMaterial,
        net: &super::chain::EvmNet,
        to: &str,
        amount: u128,
    ) -> Result<Option<Vec<u8>>> {
        let funding =
            repo::temp_wallets::gas_funding_state(client, &row.trade_id, &row.role).await?;
        if funding.as_deref() == Some("submitted") {
            return Ok(None);
        }
        let (signed, gas_cost) = self
            .evm_sign_temp_token_transfer(material, net, &net.usdt, to, amount)
            .await?;
        let required = amount::units(&self.cfg.temp_gas_reserve, 18)?.max(gas_cost);
        let ready = self
            .ensure_temp_gas(client, row, net, funding.as_deref(), required)
            .await?;
        Ok(ready.then_some(signed))
    }

    /// Makes sure a deal wallet can pay its own transaction. Gas comes from
    /// the permanent treasury through a signed envelope that is persisted
    /// before broadcast, so an ambiguous RPC response replays the same
    /// transfer instead of signing a second one. Returns `true` once the
    /// wallet can cover the signed transfer's fee cap and configured minimum.
    async fn ensure_temp_gas(
        &self,
        client: &deadpool_postgres::Client,
        row: &repo::temp_wallets::SettlementRow,
        net: &super::chain::EvmNet,
        funding: Option<&str>,
        required: u128,
    ) -> Result<bool> {
        let (trade_id, role, chain, address) = (&row.trade_id, &row.role, &row.chain, &row.address);
        let balance = super::chain::number(
            &self
                .evm_agree(net, "eth_getBalance", json!([address, "latest"]))
                .await?,
        )?;
        let Some(shortfall) = gas_shortfall(funding, balance, required)? else {
            return Ok(true);
        };
        if repo::temp_wallets::pending_treasury_send(client, chain).await? {
            return Ok(false);
        }
        let treasury = self.ensure_treasury(client, chain).await?;
        if !repo::temp_wallets::claim_gas(client, trade_id, role, address).await? {
            return Ok(false);
        }
        let signing = async {
            let material = self.treasury_material(&treasury)?;
            self.evm_sign_temp_native_transfer(&material, net, address, shortfall)
                .await
        };
        let signed = match signing.await {
            Ok(signed) => signed,
            Err(error) => {
                repo::temp_wallets::note_gas_error(
                    client,
                    trade_id,
                    role,
                    None,
                    &error.to_string(),
                )
                .await?;
                return Err(error);
            }
        };
        let reference = super::chain::evm_transaction_hash(&signed);
        if !repo::temp_wallets::set_gas_signed(
            client,
            trade_id,
            role,
            &reference,
            &signed,
            chain,
            &treasury.address,
        )
        .await?
        {
            return Ok(false);
        }
        self.note_gas_broadcast(
            client,
            trade_id,
            role,
            &reference,
            self.evm_send_raw(net, &signed).await.map(|_| ()),
        )
        .await?;
        tracing::info!(trade=%trade_id, treasury=%treasury.address, to=%address, amount=shortfall, reference, "otc.temp.gas_funding_submitted");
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
                if repo::temp_wallets::gas_funding_state(&client, &row.trade_id, &row.role)
                    .await?
                    .as_deref()
                    == Some("submitted")
                {
                    return Ok(());
                }
                if !repo::temp_wallets::claim_awaiting(&client, &row.trade_id).await? {
                    return Ok(());
                }
                let balance = self.erc20_balance_of(&net, &row.address, &latest).await?;
                let fees = repo::temp_pool::dust(&client, &row.wallet_id).await?;
                if balance < gross
                    || fees.is_some_and(|dust| balance != gross.saturating_add(dust as u128))
                {
                    return Err(invalid(
                        "verified payment does not match the booked wallet balance",
                    ));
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
                    self.send_evm_temp_payout(&client, row, &material, &net, payee, payout)
                        .await
                };
                finish_payout_attempt(&client, &row.trade_id, result).await?;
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
                let receipt = self.evm_finalized_receipt(&net, reference).await?;
                let Some(success) = receipt else {
                    if let Some(raw) = &row.payout_signed_transaction {
                        if let Err(error) = self.evm_send_raw(&net, raw).await {
                            tracing::debug!(trade=%row.trade_id, %error, "otc.temp.evm_payout_replay_failed");
                        }
                    }
                    repo::temp_wallets::stall_unconfirmed(
                        &client,
                        row,
                        "EVM payout remains unconfirmed; reconcile the persisted transaction",
                    )
                    .await?;
                    return Ok(());
                };
                if !success {
                    repo::temp_wallets::set_state(
                        &client,
                        &row.trade_id,
                        "failed",
                        Some("stablecoin payout reverted"),
                    )
                    .await?;
                    return Ok(());
                }
                repo::temp_wallets::mark_payout_confirmed(&client, row).await?;
            }
            "intents_submitted" => {
                if self.poll_intents_settlement(&client, row, payout).await? {
                    repo::temp_wallets::mark_payout_confirmed(&client, row).await?;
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
                if self.confirm_intents_output_payout(&client, row).await? {
                    repo::temp_wallets::mark_payout_confirmed(&client, row).await?;
                }
            }
            "payout_confirmed" => self.after_paid(&client, row).await?,
            "fee_submitted" => {
                let reference = row
                    .fee_reference
                    .as_deref()
                    .ok_or_else(|| invalid("fee reference is missing"))?;
                let receipt = self.evm_finalized_receipt(&net, reference).await?;
                let Some(success) = receipt else {
                    if let Some(raw) = &row.fee_signed_transaction {
                        if let Err(error) = self.evm_send_raw(&net, raw).await {
                            tracing::debug!(trade=%row.trade_id, %error, "otc.temp.evm_fee_replay_failed");
                        }
                    }
                    repo::temp_wallets::stall_unconfirmed(
                        &client,
                        row,
                        "EVM fee sweep remains unconfirmed; reconcile the persisted transaction",
                    )
                    .await?;
                    return Ok(());
                };
                if !success {
                    repo::temp_wallets::set_state(
                        &client,
                        &row.trade_id,
                        "fee_retained",
                        Some("service-fee sweep reverted; fee stays on the temporary wallet"),
                    )
                    .await?;
                    return Ok(());
                }
                repo::temp_pool::close(&client, &row.trade_id, &row.role).await?;
                self.retire_reserved_roles(&client, &row.trade_id).await?;
                repo::temp_wallets::set_state(&client, &row.trade_id, "settled", None).await?;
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

    /// Acceptance and settlement must quote the same net amount, token IDs,
    /// destination wallet and source-chain refund address.
    pub(super) async fn temp_intents_quote(
        &self,
        body: &Value,
        chain: &str,
        refund_to: &str,
        payout: u128,
        dry: bool,
    ) -> Result<(NearQuote, u128)> {
        let provider = self.near_intents.as_ref().ok_or(Error::RouteUnavailable)?;
        let output_network = body["stablecoin_network"]
            .as_str()
            .ok_or_else(|| invalid("deal network is missing"))?;
        let symbol = body["stablecoin"].as_str().unwrap_or("USDT");
        let from = Asset::new(symbol, Some(chain))?;
        let to = Asset::new(symbol, Some(output_network))?;
        let quote = provider
            .request_quote(NearQuoteRequest {
                from,
                amount: Amount::new(amount::decimal(payout, 6), to.clone())?,
                to,
                origin_asset_id: body["temp_wallet"]["asset_id"].as_str().map(str::to_string),
                destination_asset_id: body["stablecoin_asset_id"].as_str().map(str::to_string),
                recipient: intents_recipient(body)?.to_string(),
                refund_to: refund_to.to_string(),
                slippage_bps: 100,
                app_fees: Vec::new(),
                dry,
            })
            .await
            .map_err(|error| {
                tracing::debug!(%chain, %output_network, dry, %error, "otc.temp.intents_quote_failed");
                if error.is::<NearPairUnavailable>() {
                    Error::IntentsPairUnavailable
                } else if error.downcast_ref::<NearQuoteHttpError>().is_some_and(|e|
                    e.status.is_server_error() || matches!(e.status.as_u16(), 408 | 429))
                    || error.downcast_ref::<reqwest::Error>().is_some_and(|e| e.is_timeout() || e.is_connect() || e.is_request())
                {
                    Error::IntentsQuoteUnavailable
                } else {
                    Error::RouteUnavailable
                }
            })?;
        if !quote.available {
            return Err(Error::RouteUnavailable);
        }
        if amount::units(&quote.output.value, 6)? != payout {
            return Err(Error::Conflict(
                "the cross-network quote does not deliver the exact deal amount".into(),
            ));
        }
        let source_units = amount::units(&quote.input.value, 6)?;
        Ok((quote, source_units))
    }

    async fn intents_source_balance(
        &self,
        body: &Value,
        chain: &str,
        address: &str,
    ) -> Result<u128> {
        if let Some(chain) = TokenChain::parse(chain) {
            let rpcs = self
                .cfg
                .p2p_chain_endpoints(chain.id())
                .ok_or_else(|| invalid("temporary-wallet RPC endpoints are not configured"))?;
            self.token_custody_balance(chain, rpcs, address, token_contract(body)?)
                .await
        } else {
            let net = self.temp_net(chain, body)?;
            self.erc20_balance_of(&net, address, &json!("latest")).await
        }
    }

    async fn temp_intents_payout(
        &self,
        client: &deadpool_postgres::Client,
        row: &repo::temp_wallets::SettlementRow,
        material: &WalletMaterial,
        gross: u128,
        payout: u128,
    ) -> Result<Option<String>> {
        let (quote, source_units) = self
            .temp_intents_quote(&row.body, &row.chain, &row.address, payout, false)
            .await?;
        let source_chain = TokenChain::parse(&row.chain);
        if source_units > gross {
            // A live quote may have risen since acceptance. Legacy deposits
            // also predate the route cost. Never sign beyond the actual balance.
            let balance = self
                .intents_source_balance(&row.body, &row.chain, &row.address)
                .await?;
            if source_units > balance
                || repo::temp_pool::dust(client, &row.wallet_id)
                    .await?
                    .is_some()
            {
                tracing::debug!(trade=%row.trade_id, source_units, balance, "otc.temp.intents_over_budget");
                return Err(Error::IntentsQuoteOverBudget);
            }
            tracing::info!(
                trade = %row.trade_id,
                source_units,
                gross,
                balance,
                "otc.temp.intents_route_cost_covered_by_wallet_balance"
            );
        }
        let deposit = quote
            .deposit_address
            .as_deref()
            .filter(|address| !address.trim().is_empty())
            .ok_or(super::error::Error::RouteUnavailable)?;
        let memo = intents_memo(&quote.raw)?;
        let token = temp_token(&row.body)?;
        let (reference, signed) = if let Some(chain) = source_chain {
            let rpcs = self
                .cfg
                .p2p_chain_endpoints(chain.id())
                .ok_or_else(|| invalid("temporary-wallet RPC endpoints are not configured"))?;
            self.sign_token_transfer(
                chain,
                rpcs,
                material,
                &row.address,
                token,
                deposit,
                source_units,
                true,
                memo.as_deref(),
            )
            .await?
        } else {
            if memo.is_some() {
                return Err(invalid("EVM Intents deposits with a memo are unsupported"));
            }
            let net = self.temp_net(&row.chain, &row.body)?;
            let Some(signed) = self
                .funded_evm_transfer(client, row, material, &net, deposit, source_units)
                .await?
            else {
                return Ok(None);
            };
            (super::chain::evm_transaction_hash(&signed), signed)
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
            &signed,
        )
        .await?;
        if let Err(error) = self
            .broadcast_settlement_transfer(
                row,
                source_chain,
                source_chain.and_then(|chain| self.cfg.p2p_chain_endpoints(chain.id())),
                &signed,
            )
            .await
        {
            tracing::warn!(trade=%row.trade_id, %error, "otc.temp.source_deposit_broadcast_failed");
        }
        Ok(Some(reference))
    }

    /// Returns true once Intents has paid the final receiving wallet directly.
    async fn poll_intents_settlement(
        &self,
        client: &deadpool_postgres::Client,
        row: &repo::temp_wallets::SettlementRow,
        payout: u128,
    ) -> Result<bool> {
        let provider = self
            .near_intents
            .as_ref()
            .ok_or(super::error::Error::RouteUnavailable)?;
        let deposit = row
            .deposit_address
            .as_deref()
            .ok_or_else(|| invalid("Intents deposit address is missing"))?;
        let status = match provider
            .status_with_memo(deposit, row.deposit_memo.as_deref())
            .await
        {
            Ok(status) => status,
            Err(error) => {
                // A missing status (including before Intents sees any deposit)
                // must not prevent replay of the original source transaction.
                tracing::debug!(trade=%row.trade_id, %error, "otc.temp.intents_status_failed");
                self.resume_intents_deposit(client, row).await?;
                return Ok(false);
            }
        };
        match status.status.to_ascii_uppercase().as_str() {
            "SUCCESS" => {
                repo::temp_wallets::record_intents_progress(client, &row.trade_id, "SUCCESS")
                    .await?;
                if intents_output(&status).is_none_or(|delivered| delivered < payout) {
                    return Err(invalid(
                        "Intents success has no verifiable booked payout amount",
                    ));
                }
                validate_intents_recipient(&row.body, &status.raw)?;
                if direct_delivery(&row.body) {
                    return Ok(true);
                }
                self.submit_intents_output_payout(client, row, payout)
                    .await?;
            }
            "REFUNDED" => {
                repo::temp_wallets::set_state(
                    client,
                    &row.trade_id,
                    "intents_refunded",
                    Some("Intents refunded the source temporary wallet; reconcile both trade legs"),
                )
                .await?;
            }
            "FAILED" => {
                repo::temp_wallets::set_state(
                    client,
                    &row.trade_id,
                    "failed",
                    Some("Intents failed the swap; reconcile both trade legs"),
                )
                .await?;
            }
            "PROCESSING" | "INCOMPLETE_DEPOSIT" => {
                // 1Click has seen funds. A lagging origin RPC must never
                // invalidate this deposit or trigger a replacement signature.
                repo::temp_wallets::record_intents_progress(
                    client,
                    &row.trade_id,
                    &status.status.to_ascii_uppercase(),
                )
                .await?;
                repo::temp_wallets::stall_expired_intents(client, &row.trade_id).await?;
            }
            _ => self.resume_intents_deposit(client, row).await?,
        }
        Ok(false)
    }

    async fn resume_intents_deposit(
        &self,
        client: &deadpool_postgres::Client,
        row: &repo::temp_wallets::SettlementRow,
    ) -> Result<()> {
        if repo::temp_wallets::stall_expired_intents(client, &row.trade_id).await? {
            return Ok(());
        }
        // A subsequent status outage does not undo evidence of a deposit.
        if repo::temp_wallets::intents_funds_seen(client, &row.trade_id).await? {
            return Ok(());
        }
        // Older rows have only the reference. Keep polling their original quote.
        let (Some(reference), Some(signed)) =
            (&row.deposit_reference, &row.payout_signed_transaction)
        else {
            return Ok(());
        };
        let chain = TokenChain::parse(&row.chain);
        let rpcs = chain.and_then(|chain| self.cfg.p2p_chain_endpoints(chain.id()));
        match self
            .settlement_transfer_confirmed(row, chain, rpcs, reference)
            .await?
        {
            Some(true) => {
                repo::temp_wallets::record_intents_progress(
                    client,
                    &row.trade_id,
                    "DEPOSIT_CONFIRMED",
                )
                .await?;
                // TON uses a local message reference, not a transaction hash.
                if chain != Some(TokenChain::Ton) {
                    if let (Some(provider), Some(address)) =
                        (&self.near_intents, &row.deposit_address)
                    {
                        if let Err(error) = provider
                            .submit_deposit_tx_with_memo(
                                reference,
                                address,
                                row.deposit_memo.as_deref(),
                            )
                            .await
                        {
                            tracing::debug!(trade=%row.trade_id, %error, "otc.temp.deposit_notification_failed");
                        }
                    }
                }
            }
            Some(false) => {
                repo::temp_wallets::set_state(
                    client, &row.trade_id, "failed",
                    Some("Intents source deposit failed on chain; review the temporary wallet balance"),
                ).await?;
            }
            None => {
                if let Some((chain, rpcs)) = chain.zip(rpcs) {
                    if self
                        .token_transaction_expired(chain, rpcs, reference, &row.address, signed)
                        .await?
                    {
                        repo::temp_wallets::reset_intents_deposit(client, &row.trade_id, reference)
                            .await?;
                        return Err(invalid(
                            "Intents deposit expired without execution; a fresh quote is required",
                        ));
                    }
                }
                if let Err(error) = self
                    .broadcast_settlement_transfer(row, chain, rpcs, signed)
                    .await
                {
                    tracing::debug!(trade=%row.trade_id, %error, "otc.temp.source_deposit_replay_failed");
                }
            }
        }
        Ok(())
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
        let token = output_token(&row.body)?.to_string();
        let mut gas_row = row.clone();
        gas_row.chain = output_chain.to_string();
        gas_row.role = "usd_out".to_string();
        gas_row.address = output_wallet.to_string();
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
                repo::temp_wallets::stall_expired_intents(client, &row.trade_id).await?;
                return Ok(());
            }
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
                    &token,
                    payee,
                    payout,
                    true,
                    None,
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
            repo::temp_wallets::stall_expired_intents(client, &row.trade_id).await?;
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
        let Some(signed) = self
            .funded_evm_transfer(client, &gas_row, &material, &net, payee, payout)
            .await?
        else {
            repo::temp_wallets::set_state(
                client,
                &row.trade_id,
                "intents_submitted",
                Some("USD output temporary wallet gas funding is in progress"),
            )
            .await?;
            return Ok(());
        };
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

    async fn confirm_intents_output_payout(
        &self,
        client: &deadpool_postgres::Client,
        row: &repo::temp_wallets::SettlementRow,
    ) -> Result<bool> {
        let output_chain = row.body["stablecoin_network"]
            .as_str()
            .ok_or_else(|| invalid("deal output network is missing"))?;
        let wallet = row.body["temp_wallets"]
            .as_array()
            .and_then(|wallets| wallets.iter().find(|wallet| wallet["role"] == "usd_out"))
            .and_then(|wallet| wallet["address"].as_str())
            .ok_or_else(|| invalid("cross-network USD temporary wallet is missing"))?;
        let reference = row
            .reference
            .as_deref()
            .ok_or_else(|| invalid("cross-network payout reference is missing"))?;
        let signed = row.output_signed_transaction.as_deref();
        let confirmed = if let Some(chain) = TokenChain::parse(output_chain) {
            let rpcs = self
                .cfg
                .p2p_chain_endpoints(chain.id())
                .ok_or_else(|| invalid("temporary-wallet RPC endpoints are not configured"))?;
            let token = output_token(&row.body)?;
            self.confirm_token_payout(chain, rpcs, reference, wallet, token, signed)
                .await?
        } else {
            let net = self.output_temp_net(row)?;
            let receipt = self.evm_finalized_receipt(&net, reference).await?;
            if receipt.is_none() {
                if let Some(raw) = signed {
                    if let Err(error) = self.evm_send_raw(&net, raw).await {
                        tracing::debug!(trade=%row.trade_id, %error, "otc.temp.evm_output_payout_replay_failed");
                    }
                }
            }
            receipt
        };
        if confirmed == Some(false) {
            repo::temp_wallets::reset_intents_payout(
                client,
                &row.trade_id,
                reference,
                "cross-network payout failed or expired without execution; safe to retry",
            )
            .await?;
            return Err(invalid(
                "cross-network payout failed or expired without execution",
            ));
        }
        if confirmed.is_none() {
            repo::temp_wallets::stall_unconfirmed(
                client,
                row,
                "Intents output payout remains unconfirmed; reconcile the persisted transaction",
            )
            .await?;
        }
        Ok(confirmed == Some(true))
    }

    /// Same-network payout directly from the temporary wallet, leaving the
    /// withheld fee on that wallet until the fee sweep. Treasury only funds
    /// native gas; it does not need to front the stablecoin net.
    async fn send_evm_temp_payout(
        &self,
        client: &deadpool_postgres::Client,
        row: &repo::temp_wallets::SettlementRow,
        material: &WalletMaterial,
        net: &super::chain::EvmNet,
        payee: &str,
        payout: u128,
    ) -> Result<Option<String>> {
        let Some(signed) = self
            .funded_evm_transfer(client, row, material, net, payee, payout)
            .await?
        else {
            return Ok(None);
        };
        let reference = super::chain::evm_transaction_hash(&signed);
        repo::temp_wallets::set_temp_payout_reference(client, &row.trade_id, &reference, &signed)
            .await?;
        self.evm_send_raw(net, &signed).await?;
        tracing::info!(trade=%row.trade_id, address=%row.address, payout, "otc.temp.direct_payout_sent");
        Ok(Some(reference))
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
            if !needs_reprovision
                || repo::temp_wallets::pending_treasury_send(client, chain).await?
            {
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
                .resume_gas_topup(&client, &row, &treasury, chain, &net, provider)
                .await;
        }
        if repo::temp_wallets::pending_treasury_send(&client, chain).await? {
            return Ok(());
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
        if intents_memo(&quote.raw)?.is_some() {
            return Err(invalid("EVM gas deposits with a memo are unsupported"));
        }

        let material = self.treasury_material(&treasury)?;
        let (signed, gas_cost) = self
            .evm_sign_temp_token_transfer(&material, &net, &net.usdt, deposit, source_units)
            .await?;
        if balance < gas_cost {
            return Err(invalid(
                "treasury gas is below the cost of the swap deposit",
            ));
        }
        // Persist the signed transfer before it can move treasury funds.
        let topup_id = uuid::Uuid::new_v4();
        if !repo::temp_wallets::insert_gas_topup(&client, &topup_id, chain, &treasury.address)
            .await?
        {
            return Ok(());
        }

        let reference = super::chain::evm_transaction_hash(&signed);

        if !repo::temp_wallets::set_gas_topup_submitted(
            &client,
            &topup_id,
            &reference,
            &signed,
            deposit,
            None,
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
        client: &deadpool_postgres::Client,
        row: &repo::temp_wallets::GasTopupRow,
        treasury: &repo::temp_wallets::TreasuryWallet,
        chain: &str,
        net: &super::chain::EvmNet,
        provider: &crate::route_engine::NearIntentsProvider,
    ) -> Result<()> {
        match row.state.as_str() {
            "claim" => {
                // Row exists but signing never completed; mark as failed so the
                // next tick starts a fresh topup.
                repo::temp_wallets::note_gas_topup_error(
                    client,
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
                let receipt = self.evm_finalized_receipt(net, reference).await?;
                let Some(success) = receipt else {
                    if let Some(raw) = repo::temp_wallets::gas_topup_signed(client, &row.id).await?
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
                };
                if !success {
                    repo::temp_wallets::fail_gas_topup(
                        client,
                        &row.id,
                        "USDT transfer to NEAR Intents reverted on chain",
                    )
                    .await?;
                    return Ok(());
                }
                repo::temp_wallets::set_gas_topup_intents(client, &row.id).await?;
            }
            "intents_submitted" => {
                // Expire rows that have been pending for over two hours.
                if repo::temp_wallets::stall_expired_gas_topup(client, &row.id).await? {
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
                        repo::temp_wallets::set_gas_topup_completed(client, &row.id).await?;
                        tracing::info!(
                            chain,
                            treasury = treasury.address,
                            "otc.temp.gas_topup_completed"
                        );
                    }
                    "REFUNDED" | "FAILED" => {
                        repo::temp_wallets::note_gas_topup_error(
                            client,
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
            let required = self
                .token_native_requirement(TokenChain::Solana, rpcs)
                .await?
                .saturating_mul(2);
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
            let required = TokenChain::Near.gas_reserve().saturating_mul(2);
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
            let required = pool::TON_TREASURY_MINIMUM;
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
                let fees = repo::temp_pool::dust(&client, &row.wallet_id).await?;
                if balance < gross
                    || fees.is_some_and(|dust| balance != gross.saturating_add(dust as u128))
                {
                    return Err(invalid(
                        "verified payment does not match the booked wallet balance",
                    ));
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
                    let result = self
                        .temp_intents_payout(&client, row, &material, gross, payout)
                        .await;
                    return finish_payout_attempt(&client, &row.trade_id, result).await;
                }
                let payee = row.body["usdt_payee"]
                    .as_str()
                    .ok_or_else(|| invalid("deal payee is missing"))?;
                let material = self.material(row)?;
                let (reference, signed) = self
                    .sign_token_transfer(
                        chain,
                        rpcs,
                        &material,
                        &row.address,
                        &token,
                        payee,
                        payout,
                        true,
                        None,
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
                if chain == TokenChain::Solana {
                    let payee = row.body["usdt_payee"]
                        .as_str()
                        .ok_or_else(|| invalid("deal payee is missing"))?;
                    let matches = if let Some(signed) = &row.payout_signed_transaction {
                        super::temp_wallet::solana::matches_spl_transfer(
                            signed,
                            &base58_32(&row.address)?,
                            &base58_32(payee)?,
                            &base58_32(&token)?,
                            payout,
                        )?
                    } else {
                        false
                    };
                    if !matches {
                        repo::temp_wallets::set_state(
                            &client,
                            &row.trade_id,
                            "stalled",
                            Some("signed Solana payout does not match the booked payee or amount; reconciliation required"),
                        ).await?;
                        return Ok(());
                    }
                }
                match self
                    .confirm_token_payout(
                        chain,
                        rpcs,
                        reference,
                        &row.address,
                        &token,
                        row.payout_signed_transaction.as_deref(),
                    )
                    .await?
                {
                    None => repo::temp_wallets::stall_unconfirmed(&client, row, "Stablecoin payout remains unconfirmed; reconcile the persisted transaction").await?,
                    Some(false) => {
                        repo::temp_wallets::reset_temp_payout(&client, &row.trade_id, reference)
                            .await?;
                        return Err(invalid(
                            "stablecoin payout failed or expired without execution",
                        ));
                    }
                    Some(true) => {
                        tracing::info!(trade=%row.trade_id, reference, "otc.temp.token_payout_confirmed");
                        repo::temp_wallets::mark_payout_confirmed(&client, row).await?;
                    }
                }
            }
            "intents_submitted" => {
                if self.poll_intents_settlement(&client, row, payout).await? {
                    repo::temp_wallets::mark_payout_confirmed(&client, row).await?;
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
                if self.confirm_intents_output_payout(&client, row).await? {
                    repo::temp_wallets::mark_payout_confirmed(&client, row).await?;
                }
            }
            "payout_confirmed" => self.token_after_paid(&client, row, chain, rpcs).await?,
            "fee_submitted" => {
                let reference = row
                    .fee_reference
                    .as_deref()
                    .ok_or_else(|| invalid("fee reference is missing"))?;
                match self
                    .confirm_token_payout(
                        chain,
                        rpcs,
                        reference,
                        &row.address,
                        &token,
                        row.fee_signed_transaction.as_deref(),
                    )
                    .await?
                {
                    None => repo::temp_wallets::stall_unconfirmed(&client, row, "Stablecoin fee sweep remains unconfirmed; reconcile the persisted transaction").await?,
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
                        repo::temp_pool::close(&client, &row.trade_id, &row.role).await?;
                        self.retire_reserved_roles(&client, &row.trade_id).await?;
                        repo::temp_wallets::set_state(&client, &row.trade_id, "settled", None)
                            .await?;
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
        repo::p2p::finish_trade(client, &row.trade_id).await?;
        let token = token_contract(&row.body)?.to_string();
        let treasury = self.ensure_treasury(client, chain.id()).await?;
        let balance = self
            .token_custody_balance(chain, rpcs, &row.address, &token)
            .await?;
        check_remaining_fees(client, row, balance).await?;
        if !fee_sweep_required(balance) {
            self.retire_reserved_roles(client, &row.trade_id).await?;
            repo::temp_wallets::return_to_pool(
                client,
                &row.wallet_id,
                &row.trade_id,
                temp_token(&row.body)?,
                balance as i64,
            )
            .await?;
            tracing::info!(trade=%row.trade_id, balance, "otc.temp.token_dust_slot_reused");
            return Ok(());
        }
        if !self
            .ensure_token_native_gas(client, row, chain, rpcs)
            .await?
        {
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
                &token,
                &treasury.address,
                sweep,
                true,
                None,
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
                let (recent_blockhash, last_valid_height) =
                    self.solana_recent_blockhash(rpcs).await?;
                let signed =
                    material.sign_sol_transfer(&super::temp_wallet::solana::SolTransfer {
                        from: base58_32(&treasury.address)?,
                        to: base58_32(address)?,
                        lamports: u64::try_from(amount)
                            .map_err(|_| invalid("SOL gas amount is out of range"))?,
                        recent_blockhash,
                    })?;
                let reference = super::temp_wallet::solana::signature(&signed)?;
                Ok((
                    reference,
                    super::temp_wallet::solana::with_expiry(&signed, last_valid_height),
                ))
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

    /// Signs a stablecoin transfer from the deal wallet to `recipient` and
    /// returns its on-chain reference together with the exact envelope.
    #[allow(clippy::too_many_arguments)]
    async fn sign_token_transfer(
        &self,
        chain: TokenChain,
        rpcs: &[String],
        material: &WalletMaterial,
        address: &str,
        token: &str,
        recipient: &str,
        amount: u128,
        create_recipient_account: bool,
        memo: Option<&str>,
    ) -> Result<(String, Vec<u8>)> {
        match chain {
            TokenChain::Solana => {
                let owner = base58_32(address)?;
                let mint = base58_32(token)?;
                let destination_owner = base58_32(recipient)?;
                let (recent_blockhash, last_valid_height) =
                    self.solana_recent_blockhash(rpcs).await?;
                let signed =
                    material.sign_spl_transfer(&super::temp_wallet::solana::SplTransfer {
                        owner,
                        recipient_owner: destination_owner,
                        memo,
                        mint,
                        create_recipient_account,
                        amount: u64::try_from(amount)
                            .map_err(|_| invalid("SPL amount is out of range"))?,
                        recent_blockhash,
                    })?;
                let reference = super::temp_wallet::solana::signature(&signed)?;
                Ok((
                    reference,
                    super::temp_wallet::solana::with_expiry(&signed, last_valid_height),
                ))
            }
            TokenChain::Near => {
                let public = material.public_key()?;
                let public = super::temp_wallet::near::public_key_string(&public)?;
                let nonce = self
                    .near_access_key_nonce(rpcs, address, &public)
                    .await?
                    .saturating_add(1);
                let block_hash = self.near_recent_block_hash(rpcs).await?;
                let storage_deposit = if self.near_storage_deposited(rpcs, token, recipient).await?
                {
                    None
                } else {
                    Some(self.near_storage_minimum(rpcs, token).await?)
                };
                material.sign_near_ft_transfer_with_hash(&super::temp_wallet::near::FtTransfer {
                    receiver_id: token.to_string(),
                    recipient_id: recipient.to_string(),
                    amount,
                    gas: 30_000_000_000_000,
                    nonce,
                    block_hash,
                    memo: memo.map(str::to_string),
                    storage_deposit,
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
                    comment: memo.map(str::to_string),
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
                let (signed, _) = super::temp_wallet::solana::stored_transaction(signed)?;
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
        signed: Option<&[u8]>,
    ) -> Result<Option<bool>> {
        match chain {
            TokenChain::Solana => self.solana_signature_confirmed(rpcs, reference).await,
            TokenChain::Near => {
                self.near_transaction_confirmed(rpcs, reference, owner)
                    .await
            }
            TokenChain::Ton => {
                self.ton_message_confirmed(rpcs, reference, owner, signed, None)
                    .await
            }
        }
    }

    async fn confirm_token_payout(
        &self,
        chain: TokenChain,
        rpcs: &[String],
        reference: &str,
        owner: &str,
        token: &str,
        signed: Option<&[u8]>,
    ) -> Result<Option<bool>> {
        let receipt = self
            .token_confirmed(chain, rpcs, reference, owner, signed)
            .await?;
        if chain == TokenChain::Ton && receipt == Some(true) {
            return self
                .ton_jetton_transfer_confirmed(rpcs, reference, owner, token, signed)
                .await;
        }
        if receipt.is_some() {
            return Ok(receipt);
        }
        if let Some(signed) = signed {
            if self
                .token_transaction_expired(chain, rpcs, reference, owner, signed)
                .await?
            {
                return Ok(Some(false));
            }
            if let Err(error) = self.broadcast_token(chain, rpcs, signed).await {
                tracing::debug!(%reference, %error, "otc.temp.token_payout_replay_failed");
            }
        }
        Ok(None)
    }

    async fn ton_jetton_transfer_confirmed(
        &self,
        rpcs: &[String],
        reference: &str,
        owner: &str,
        token: &str,
        signed: Option<&[u8]>,
    ) -> Result<Option<bool>> {
        let signed = signed.ok_or_else(|| invalid("persisted TON jetton transfer is missing"))?;
        let (recipient, units) = super::temp_wallet::ton::jetton_transfer(signed)?;
        let leg = super::model::Leg {
            chain: "ton".into(),
            amount: units.clone(),
            transfer_amount: units,
            sender: owner.into(),
            recipient,
        };
        let evidence = self
            .ton_evidence_for_message(reference, &leg, token, rpcs, Some(signed))
            .await?;
        Ok(evidence
            .filter(|evidence| evidence.finalized)
            .map(|evidence| evidence.successful))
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
        let trade = &row.trade_id;
        let role = &row.role;
        let funding = repo::temp_wallets::gas_funding_state(client, trade, role).await?;
        if funding.as_deref() == Some("submitted") {
            return Ok(false);
        }
        let mut required = self.token_native_requirement(chain, rpcs).await?;
        // Recover pre-queue TON deposits too. A first send deploys V4R2.
        if chain == TokenChain::Ton && self.ton_seqno(rpcs, &row.address).await? == 0 {
            required = pool::TON_ACTIVATION;
        }
        if chain == TokenChain::Near {
            let token = if row.role == "usd_out" {
                output_token(&row.body)?
            } else {
                temp_token(&row.body)?
            };
            required = required.saturating_add(self.near_storage_minimum(rpcs, token).await?);
        }
        let native = self.token_native_balance(chain, rpcs, &row.address).await?;
        let Some(shortfall) = gas_shortfall(funding.as_deref(), native, required)? else {
            return Ok(true);
        };
        if chain != TokenChain::Solana
            && repo::temp_wallets::pending_treasury_send(client, chain.id()).await?
        {
            return Ok(false);
        }
        let treasury = self.ensure_treasury(client, chain.id()).await?;
        if !repo::temp_wallets::claim_gas(client, trade, role, &row.address).await? {
            return Ok(false);
        }
        let (reference, signed) = match self
            .token_gas(chain, rpcs, &treasury, &row.address, shortfall)
            .await
        {
            Ok(signed) => signed,
            Err(error) => {
                repo::temp_wallets::note_gas_error(client, trade, role, None, &error.to_string())
                    .await?;
                return Err(error);
            }
        };
        if repo::temp_wallets::set_gas_signed(
            client,
            trade,
            role,
            &reference,
            &signed,
            chain.id(),
            &treasury.address,
        )
        .await?
        {
            self.note_gas_broadcast(
                client,
                trade,
                role,
                &reference,
                self.broadcast_token(chain, rpcs, &signed).await,
            )
            .await?;
            tracing::info!(trade=%trade, chain=chain.id(), required, shortfall, reference, "otc.temp.token_gas_funding_submitted");
        }
        Ok(false)
    }

    async fn note_gas_broadcast(
        &self,
        client: &deadpool_postgres::Client,
        trade: &uuid::Uuid,
        role: &str,
        reference: &str,
        outcome: Result<()>,
    ) -> Result<()> {
        if let Err(error) = outcome {
            repo::temp_wallets::note_gas_broadcast_error(
                client,
                trade,
                role,
                reference,
                &error.to_string(),
            )
            .await?;
            tracing::debug!(%trade, %role, %error, "otc.temp.gas_broadcast_failed");
        }
        Ok(())
    }

    async fn token_transaction_expired(
        &self,
        chain: TokenChain,
        rpcs: &[String],
        reference: &str,
        owner: &str,
        signed: &[u8],
    ) -> Result<bool> {
        match chain {
            TokenChain::Solana => {
                let (_, height) = super::temp_wallet::solana::stored_transaction(signed)?;
                match height {
                    Some(height) => {
                        self.solana_transaction_expired(rpcs, reference, height)
                            .await
                    }
                    None => Ok(false),
                }
            }
            TokenChain::Ton => self.ton_transfer_expired(rpcs, owner, signed).await,
            TokenChain::Near => Ok(false),
        }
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
            let result = self.refund_settlement(&row).await;
            let client = self.pool.get().await?;
            repo::temp_wallets::mark_polled(&client, &row.trade_id).await?;
            if let Err(error) = result {
                tracing::warn!(trade=%row.trade_id, error=%error, "otc.temp.refund_failed");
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
                let balance = self.refund_balance(row, chain, rpcs).await?;
                // A reused address may already hold earlier trades' fees.
                let dust = repo::temp_pool::dust(&client, &row.wallet_id).await?;
                let balance = balance
                    .checked_sub(dust.unwrap_or_default() as u128)
                    .ok_or_else(|| invalid("wallet fee balance is missing"))?;
                if row.body["offer_refund"] == "usd" || (dust.is_some() && balance > 0) {
                    // A stale balance read cannot discharge an already verified deposit.
                    let gross = amount::integer(
                        row.body["fee_policy"]["gross_units"]
                            .as_str()
                            .ok_or_else(|| invalid("missing refund amount"))?,
                    )?;
                    if balance < gross || (dust.is_some() && balance != gross) {
                        return Err(invalid("confirmed deposit does not match available refund"));
                    }
                }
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
                let payer = row.body["usdt_payer"].as_str().ok_or_else(|| {
                    invalid("temporary wallet holds funds without a booked payer")
                })?;
                let Some((reference, signed)) = self
                    .sign_refund(&client, row, chain, rpcs, payer, balance)
                    .await?
                else {
                    repo::temp_wallets::set_state(
                        &client,
                        &row.trade_id,
                        "awaiting_payment",
                        Some("temporary wallet gas funding is in progress"),
                    )
                    .await?;
                    return Ok(());
                };
                repo::temp_wallets::set_refund_reference(
                    &client,
                    &row.trade_id,
                    &reference,
                    &signed,
                )
                .await?;
                if let Err(error) = self
                    .broadcast_settlement_transfer(row, chain, rpcs, &signed)
                    .await
                {
                    tracing::warn!(trade=%row.trade_id, error=%error, "otc.temp.refund_broadcast_failed");
                }
                tracing::info!(trade=%row.trade_id, reference, balance, "otc.temp.refund_sent");
            }
            "refund_submitted" => {
                let reference = row
                    .reference
                    .as_deref()
                    .ok_or_else(|| invalid("refund reference is missing"))?;
                let signed = row.payout_signed_transaction.as_deref();
                let receipt = if let Some((chain, rpcs)) = chain.zip(rpcs) {
                    self.confirm_token_payout(
                        chain,
                        rpcs,
                        reference,
                        &row.address,
                        token_contract(&row.body)?,
                        signed,
                    )
                    .await?
                } else {
                    let receipt = self
                        .settlement_transfer_confirmed(row, chain, rpcs, reference)
                        .await?;
                    if let Some(signed) = signed.filter(|_| receipt.is_none()) {
                        if let Err(error) = self
                            .broadcast_settlement_transfer(row, chain, rpcs, signed)
                            .await
                        {
                            tracing::debug!(trade=%row.trade_id, %error, "otc.temp.refund_replay_failed");
                        }
                    }
                    receipt
                };
                match receipt {
                    None => {
                        repo::temp_wallets::stall_unconfirmed(
                            &client,
                            row,
                            "Refund remains unconfirmed; reconcile the persisted transaction",
                        )
                        .await?
                    }
                    Some(false) => {
                        repo::temp_wallets::set_state(
                            &client,
                            &row.trade_id,
                            "failed",
                            Some("refund transfer failed or expired without execution"),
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
        self.retire_reserved_roles(client, &row.trade_id).await?;
        let dust = repo::temp_pool::dust(client, &row.wallet_id)
            .await?
            .unwrap_or_default();
        if dust > 0 {
            return repo::temp_wallets::return_to_pool(
                client,
                &row.wallet_id,
                &row.trade_id,
                temp_token(&row.body)?,
                dust,
            )
            .await;
        }
        repo::temp_pool::close(client, &row.trade_id, &row.role).await?;
        repo::temp_wallets::set_state(client, &row.trade_id, "refunded", Some(note)).await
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

    async fn sign_refund(
        &self,
        client: &deadpool_postgres::Client,
        row: &repo::temp_wallets::SettlementRow,
        chain: Option<TokenChain>,
        rpcs: Option<&[String]>,
        payer: &str,
        balance: u128,
    ) -> Result<Option<(String, Vec<u8>)>> {
        let material = self.material(row)?;
        match chain {
            Some(chain) => {
                let rpcs = rpcs
                    .ok_or_else(|| invalid("temporary-wallet RPC endpoints are not configured"))?;
                if !self
                    .ensure_token_native_gas(client, row, chain, rpcs)
                    .await?
                {
                    return Ok(None);
                }
                let token = token_contract(&row.body)?;
                self.sign_token_transfer(
                    chain,
                    rpcs,
                    &material,
                    &row.address,
                    token,
                    payer,
                    balance,
                    true,
                    None,
                )
                .await
                .map(Some)
            }
            None => {
                let net = self.temp_net(&row.chain, &row.body)?;
                Ok(self
                    .funded_evm_transfer(client, row, &material, &net, payer, balance)
                    .await?
                    .map(|signed| (super::chain::evm_transaction_hash(&signed), signed)))
            }
        }
    }

    async fn broadcast_settlement_transfer(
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

    async fn settlement_transfer_confirmed(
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
                let signed = row.payout_signed_transaction.as_deref();
                let receipt = self
                    .token_confirmed(chain, rpcs, reference, &row.address, signed)
                    .await?;
                if chain == TokenChain::Ton && receipt == Some(true) {
                    return self
                        .ton_jetton_transfer_confirmed(
                            rpcs,
                            reference,
                            &row.address,
                            temp_token(&row.body)?,
                            signed,
                        )
                        .await;
                }
                Ok(receipt)
            }
            None => {
                let net = self.temp_net(&row.chain, &row.body)?;
                self.evm_finalized_receipt(&net, reference).await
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
            let (units, payee) = Self::ever_payout_terms(row)?;
            let data = self
                .ever_agree(
                    "query($id:String!){transactions(filter:{in_msg:{eq:$id}},limit:1){id status aborted compute{success} action{success} out_messages{id src dst value bounced}}}",
                    json!({"id": reference}),
                )
                .await?;
            let Some(transaction) = data["transactions"]
                .as_array()
                .ok_or_else(|| invalid("missing EVER transaction list"))?
                .first()
            else {
                if row.ever_expired {
                    // This wallet is unique to the deal and deploys on its
                    // first send. An active account contradicts a missing
                    // transaction; never replace the signature in that case.
                    let account = self.ever_account(&row.address).await?;
                    if row.ever_attempts >= 59
                        || account["acc_type"] != 0
                        || super::chain::number(&account["balance"])?
                            < ever_required_balance(units)?
                    {
                        return Err(invalid("expired EVER message needs reconciliation"));
                    }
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
                        reference,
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
            if transaction["status"] != 3 {
                return Err(invalid("EVER payout is not finalized yet"));
            }
            if transaction["aborted"] != false
                || transaction["compute"]["success"] != true
                || transaction["action"]["success"] != true
            {
                repo::temp_wallets::set_ever_state(
                    &client,
                    &row.trade_id,
                    "failed",
                    None,
                    Some("EVER payout transaction or send action failed"),
                )
                .await?;
                return Ok(());
            }
            // EverWallet uses IGNORE_ERRORS. Successful computation alone
            // does not prove that the booked internal message was emitted.
            let outgoing = transaction["out_messages"]
                .as_array()
                .and_then(|messages| match messages.as_slice() {
                    [message] => Some(message),
                    _ => None,
                })
                .ok_or_else(|| invalid("EVER payout message is missing or ambiguous"))?;
            if outgoing["src"] != row.address
                || outgoing["dst"] != payee
                || outgoing["bounced"] != false
                || super::chain::number(&outgoing["value"])? != units
            {
                return Err(invalid(
                    "EVER outgoing payment differs from the booked payout",
                ));
            }
            let message = outgoing["id"]
                .as_str()
                .ok_or_else(|| invalid("EVER payment has no message id"))?;
            let receipt = self.ever_agree(
                "query($id:String!){transactions(filter:{in_msg:{eq:$id}},limit:1){status account_addr balance_delta bounce{bounce_type}}}",
                json!({"id":message}),
            ).await?;
            let received = &receipt["transactions"][0];
            if received["status"] != 3
                || received["account_addr"] != payee
                || !received["bounce"].is_null()
                || super::chain::number(&received["balance_delta"])? == 0
            {
                return Err(invalid("EVER receiving credit is not finalized"));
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
        if balance < ever_required_balance(units)? {
            repo::temp_wallets::set_ever_state(
                &client,
                &row.trade_id,
                "underfunded",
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
        repo::temp_pool::close(client, trade_id, "usd_out").await
    }

    /// The net reached the payee: record the fee as collected, sweep the desk's
    /// funds, then recycle the wallet once the sweep settles.
    async fn after_paid(
        &self,
        client: &deadpool_postgres::Client,
        row: &repo::temp_wallets::SettlementRow,
    ) -> Result<()> {
        repo::p2p::collect_fee(client, &row.trade_id).await?;
        repo::p2p::finish_trade(client, &row.trade_id).await?;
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
        check_remaining_fees(client, row, balance).await?;
        if !fee_sweep_required(balance) {
            self.retire_reserved_roles(client, &row.trade_id).await?;
            repo::temp_wallets::return_to_pool(
                client,
                &row.wallet_id,
                &row.trade_id,
                temp_token(&row.body)?,
                balance as i64,
            )
            .await?;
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
        let Some(signed) = self
            .funded_evm_transfer(client, row, &material, &net, &recipient, sweep)
            .await?
        else {
            return Ok(());
        };
        let reference = super::chain::evm_transaction_hash(&signed);
        if repo::temp_wallets::set_fee_reference(client, &row.trade_id, &reference, &signed).await?
        {
            self.evm_send_raw(&net, &signed).await?;
        }
        Ok(())
    }
}

/// Only the booked remainder and already recorded fees belong to the
/// platform. A late transfer must never get swept or assigned to a new payer.
async fn check_remaining_fees(
    client: &deadpool_postgres::Client,
    row: &repo::temp_wallets::SettlementRow,
    balance: u128,
) -> Result<()> {
    let Some(dust) = repo::temp_pool::dust(client, &row.wallet_id).await? else {
        return Ok(());
    };
    let policy = &row.body["fee_policy"];
    let gross = amount::integer(
        policy["gross_units"]
            .as_str()
            .ok_or_else(|| invalid("missing gross amount"))?,
    )?;
    let spent = if row.reserve_units.is_some() {
        0
    } else {
        amount::integer(
            row.source_units
                .as_deref()
                .or_else(|| policy["net_units"].as_str())
                .ok_or_else(|| invalid("missing payout amount"))?,
        )?
    };
    let expected = gross
        .checked_sub(spent)
        .and_then(|fee| fee.checked_add(dust as u128));
    if expected != Some(balance) {
        return Err(invalid("unreconciled wallet balance after payout"));
    }
    Ok(())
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
            // Covers implicit-account storage and function-call gas. The
            // recipient's NEP-145 storage minimum is added separately.
            Self::Near => 18_200_000_000_000_000_000_000,
            // Reserve for a TON wallet/jetton transfer (~0.5 TON).
            Self::Ton => 500_000_000,
        }
    }
}

fn gas_shortfall(funding: Option<&str>, balance: u128, required: u128) -> Result<Option<u128>> {
    if balance >= required {
        return Ok(None);
    }
    if funding == Some("failed") {
        return Err(invalid(
            "treasury gas funding exhausted its retries; see the gas funding incident",
        ));
    }
    Ok(Some(required - balance))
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
fn output_token(body: &Value) -> Result<&str> {
    body["stablecoin_contract"]
        .as_str()
        .or_else(|| body["usdt_contract"].as_str())
        .ok_or_else(|| invalid("deal output token is missing"))
}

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

async fn finish_payout_attempt(
    client: &deadpool_postgres::Client,
    trade: &uuid::Uuid,
    result: Result<Option<String>>,
) -> Result<()> {
    match result {
        Ok(Some(reference)) => tracing::info!(%trade, reference, "otc.temp.payout_sent"),
        Ok(None) => {
            repo::temp_wallets::set_state(
                client,
                trade,
                "awaiting_payment",
                Some("temporary wallet gas funding is in progress"),
            )
            .await?;
        }
        Err(
            error @ (Error::IntentsPairUnavailable
            | Error::IntentsQuoteUnavailable
            | Error::IntentsQuoteOverBudget),
        ) => {
            // No deposit was signed. Back off without exhausting the ordinary
            // settlement failure budget during a provider outage.
            repo::temp_wallets::defer_intents_quote(client, trade, &error).await?;
            tracing::debug!(%trade, "otc.temp.intents_quote_deferred");
        }
        Err(error) => {
            // A broadcast error must keep the persisted envelope.
            repo::temp_wallets::release_payout_claim(client, trade, &error.to_string()).await?;
            return Err(error);
        }
    }
    Ok(())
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

fn intents_recipient(body: &Value) -> Result<&str> {
    if direct_delivery(body) {
        return body["usdt_payee"]
            .as_str()
            .ok_or_else(|| invalid("deal payee is missing"));
    }
    body["temp_wallets"]
        .as_array()
        .and_then(|wallets| wallets.iter().find(|wallet| wallet["role"] == "usd_out"))
        .and_then(|wallet| wallet["address"].as_str())
        .ok_or_else(|| invalid("cross-network USD temporary wallet is missing"))
}

fn validate_intents_recipient(body: &Value, status: &Value) -> Result<()> {
    let booked = intents_recipient(body)?;
    let network = body["stablecoin_network"]
        .as_str()
        .ok_or_else(|| invalid("deal network is missing"))?;
    super::p2p::check_intents_delivery(booked, network, status)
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

#[cfg(test)]
mod tests {
    use super::{
        direct_delivery, fee_split, fee_sweep_required, gas_shortfall, gas_topup_assets,
        intents_output, sweep_amount, validate_intents_recipient,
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
    fn gas_funding_covers_only_the_shortfall_and_respects_exhausted_retries() {
        assert_eq!(
            gas_shortfall(None, 1_480_000, 3_000_000).unwrap(),
            Some(1_520_000)
        );
        assert_eq!(gas_shortfall(None, 3_000_000, 3_000_000).unwrap(), None);
        assert!(gas_shortfall(Some("failed"), 499_999_999, 500_000_000).is_err());
        assert_eq!(
            gas_shortfall(Some("failed"), 500_000_000, 500_000_000).unwrap(),
            None
        );
    }

    #[test]
    fn intents_success_recipient_must_match_the_booked_route() {
        let mut deal = json!({
            "stablecoin_network": "ethereum",
            "usdt_payee": "0xAbCd",
            "temp_wallets": [{"role": "usd_out", "address": "0x0123"}],
        });
        let provider =
            |recipient| json!({"quoteResponse": {"quoteRequest": {"recipient": recipient}}});
        assert!(validate_intents_recipient(&deal, &provider("0x0123")).is_ok());
        assert!(validate_intents_recipient(&deal, &provider("0xabcd")).is_err());
        deal["intents_delivery"] = json!("direct");
        assert!(validate_intents_recipient(&deal, &provider("0xabcd")).is_ok());
        assert!(validate_intents_recipient(&deal, &provider("0x0123")).is_err());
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
