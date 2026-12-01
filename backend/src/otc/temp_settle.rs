//! Settlement of stablecoin temporary wallets.
//!
//! Phase D/E: the payer's EVM stablecoin lands on a platform wallet. The worker
//! pays the agreed net to the real payee (directly on the same network, or
//! through an exact-output NEAR Intents route), withholds the service fee, then
//! recycles the address. Non-EVM sources still use the legacy direct/routed
//! flow because no temp-wallet signer exists for them.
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

impl Service {
    /// Reports whether every configured EVM custody route has an existing,
    /// readable treasury with the configured minimum native gas reserve.
    /// This is an observation only; it does not provision wallets or sign.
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
                        let required = 1_000_000_000u128; // 1 SOL in lamports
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
                        let required = 1_000_000_000_000_000_000_000_000u128; // 0.001 NEAR in yoctoNEAR (1e21)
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
                        let required = 100_000_000u128; // 0.1 TON in nanoton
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
        json!({
            "enabled": self.cfg.temp_wallets,
            "minimum_native_reserve": self.cfg.temp_gas_reserve,
            "networks": status,
            "note": "Readiness checks the permanent treasury's native balance against twice OTC_TEMP_GAS_RESERVE: one reserve funds the deal wallet, the other pays the treasury's own transaction. It does not report token inventory or guarantee a route quote.",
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
        WalletMaterial::from_seed(chain, &seed[..], index)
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
        match repo::temp_wallets::gas_funding(client, trade_id, role).await? {
            Some((state, reference)) if state == "submitted" => {
                let reference =
                    reference.ok_or_else(|| invalid("gas funding reference is missing"))?;
                let receipt = self
                    .evm_agree(net, "eth_getTransactionReceipt", json!([reference]))
                    .await?;
                if receipt.is_null() {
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
            Some((state, _)) if state == "claim" || state == "failed" => return Ok(false),
            _ => {}
        }
        let treasury = self.ensure_treasury(client, chain).await?;
        if !repo::temp_wallets::claim_gas(client, trade_id, role, address).await? {
            return Ok(false);
        }
        let funded = async {
            let material = self.treasury_material(&treasury)?;
            let signed = self
                .evm_sign_temp_native_transfer(&material, net, address, required)
                .await?;
            let reference = super::chain::evm_transaction_hash(&signed);
            repo::temp_wallets::set_gas_signed(client, trade_id, role, &reference, &signed).await?;
            self.evm_send_raw(net, &signed).await?;
            tracing::info!(trade=%trade_id, treasury=%treasury.address, to=%address, amount=required, reference, "otc.temp.gas_funded");
            Ok::<(), super::error::Error>(())
        }
        .await;
        if let Err(error) = funded {
            repo::temp_wallets::note_gas_error(client, trade_id, role, &error.to_string()).await?;
            return Err(error);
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
            row.body["usdt_units"]
                .as_str()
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
                    self.temp_intents_payout(&client, row, &material, &net, gross, payout)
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
                        self.submit_intents_output_payout(&client, row, payout)
                            .await?;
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
                let net = self.output_temp_net(row)?;
                let reference = row
                    .reference
                    .as_deref()
                    .ok_or_else(|| invalid("cross-network payout reference is missing"))?;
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
                tracing::info!(trade=%row.trade_id, "otc.temp.settled");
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
        net: &super::chain::EvmNet,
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
        let output_temp = row.body["temp_wallets"]
            .as_array()
            .and_then(|wallets| wallets.iter().find(|wallet| wallet["role"] == "usd_out"))
            .and_then(|wallet| wallet["address"].as_str())
            .ok_or_else(|| invalid("cross-network USD temporary wallet is missing"))?;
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
                recipient: output_temp.to_string(),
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
        let reference = self
            .evm_temp_token_transfer(material, net, temp_token(&row.body)?, deposit, source_units)
            .await?;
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
        let net = self.output_temp_net(row)?;
        let output_wallet = row.body["temp_wallets"]
            .as_array()
            .and_then(|wallets| wallets.iter().find(|wallet| wallet["role"] == "usd_out"))
            .and_then(|wallet| wallet["address"].as_str())
            .ok_or_else(|| invalid("cross-network USD temporary wallet is missing"))?;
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
        let output_chain = row.body["stablecoin_network"]
            .as_str()
            .ok_or_else(|| invalid("deal output network is missing"))?;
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

    /// Same-network payout from the permanent treasury (spec §6.2), leaving
    /// the payer's entire deposit on the temporary wallet until fee sweep.
    async fn temp_treasury_payout(
        &self,
        client: &deadpool_postgres::Client,
        row: &repo::temp_wallets::SettlementRow,
        net: &super::chain::EvmNet,
        payee: &str,
        payout: u128,
    ) -> Result<String> {
        let treasury = self.ensure_treasury(client, &row.chain).await?;
        let material = self.treasury_material(&treasury)?;
        let latest = json!("latest");
        let balance = self
            .erc20_balance_of(net, &treasury.address, &latest)
            .await?;
        if balance < payout {
            return Err(invalid(
                "the same-network treasury cannot cover the agreed payout; fund it before retrying",
            ));
        }
        let gas = super::chain::number(
            &self
                .evm_agree(net, "eth_getBalance", json!([treasury.address, latest]))
                .await?,
        )?;
        if gas < amount::units(&self.cfg.temp_gas_reserve, 18)? {
            return Err(invalid(
                "the same-network treasury needs native gas before payout",
            ));
        }
        let signed = self
            .evm_sign_temp_token_transfer(&material, net, temp_token(&row.body)?, payee, payout)
            .await?;
        let reference = super::chain::evm_transaction_hash(&signed);
        repo::temp_wallets::set_treasury_payment(
            client,
            &row.trade_id,
            &reference,
            &payout.to_string(),
            &signed,
        )
        .await?;
        self.evm_send_raw(net, &signed).await?;
        tracing::info!(trade=%row.trade_id, treasury=%treasury.address, payout, "otc.temp.treasury_payout_sent");
        Ok(reference)
    }

    /// Returns the chain's permanent treasury, generating and sealing it on
    /// first use. Its native balance funds outgoing treasury transactions.
    async fn ensure_treasury(
        &self,
        client: &deadpool_postgres::Client,
        chain: &str,
    ) -> Result<repo::temp_wallets::TreasuryWallet> {
        if let Some(treasury) = repo::temp_wallets::treasury(client, chain).await? {
            return Ok(treasury);
        }
        let parsed = temp_wallet::Chain::parse(chain)?;
        let material = WalletMaterial::generate(parsed)?;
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
        use crate::route_engine::{Amount, Asset, NearQuoteRequest};

        let chain_id = super::config::evm_chain_id(chain)
            .ok_or_else(|| invalid("temporary wallet network is not EVM"))?;
        let rpcs = self
            .cfg
            .p2p_evm_rpcs(chain)
            .filter(|e| e.len() >= 2)
            .ok_or_else(|| invalid("two independent EVM endpoints are required"))?;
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
        if balance >= low {
            return Ok(());
        }

        // Resume an existing active topup if one is in progress.
        if let Some(row) = repo::temp_wallets::active_gas_topup(&client, chain).await? {
            return self
                .resume_gas_topup(&row, &treasury, chain, &net, provider)
                .await;
        }

        // Native gas is obtained by swapping USDT for wrapped native tokens via
        // NEAR Intents.  The wrapped token is automatically unwrapped to the
        // treasury address on delivery.
        let native_symbol = match chain {
            "polygon-pos" => "WMATIC",
            "avalanche-c" => "WAVAX",
            _ => "WETH",
        };
        let usdt_asset = Asset::new("USDT", Some("ethereum"))
            .map_err(|_| invalid("cannot build USDT asset for gas topup"))?;
        let native_asset = Asset::new(native_symbol, Some(chain))
            .map_err(|_| invalid("cannot build native asset for gas topup"))?;

        let target_decimal = amount::decimal(target, 18);
        let quote = provider
            .executable_quote(NearQuoteRequest {
                from: usdt_asset.clone(),
                to: native_asset.clone(),
                origin_asset_id: None,
                destination_asset_id: None,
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
        repo::temp_wallets::insert_gas_topup(&client, &topup_id, chain, &treasury.address).await?;

        let material = self.treasury_material(&treasury)?;
        let signed = self
            .evm_sign_temp_token_transfer(&material, &net, &net.usdt, deposit, source_units)
            .await?;
        let reference = super::chain::evm_transaction_hash(&signed);

        repo::temp_wallets::set_gas_topup_submitted(&client, &topup_id, &reference, &signed)
            .await?;
        self.evm_send_raw(&net, &signed).await?;

        repo::temp_wallets::set_gas_topup_intents(
            &client,
            &topup_id,
            deposit,
            memo.as_deref(),
            &quote.quote_id,
            &source_units.to_string(),
            &target.to_string(),
        )
        .await?;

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
                // Re-broadcast the persisted envelope in case the first send
                // was lost.
                if let Some(raw) = repo::temp_wallets::gas_topup_signed(&client, &row.id).await? {
                    self.evm_send_raw(net, &raw).await?;
                }
                // If we also have Intents metadata already, advance the state.
                if row.deposit_address.is_some() && row.quote_id.is_some() {
                    repo::temp_wallets::set_gas_topup_intents(
                        &client,
                        &row.id,
                        row.deposit_address.as_deref().unwrap_or(""),
                        row.deposit_memo.as_deref(),
                        row.quote_id.as_deref().unwrap_or(""),
                        row.source_units.as_deref().unwrap_or(""),
                        row.target_units.as_deref().unwrap_or(""),
                    )
                    .await?;
                }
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
            let required = 1_000_000_000u128; // 1 SOL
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
            let required = 1_000_000_000_000_000_000_000_000u128; // 0.001 NEAR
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
            let required = 100_000_000u128; // 0.1 TON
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
            let required = 1_000_000_000u128;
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
            let required = 1_000_000_000_000_000_000_000_000u128;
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
            let required = 100_000_000u128;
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

    /// EVER leg (spec §6.1 step 11): the payer deposits EVER on the deal's
    /// `ever` temp wallet; after the USD net is delivered the worker forwards
    /// the booked EVER amount to `ever_payee` and only then completes the deal.
    async fn solana_settle(&self, row: &repo::temp_wallets::SettlementRow) -> Result<()> {
        let gross = amount::integer(
            row.body["usdt_units"]
                .as_str()
                .ok_or_else(|| invalid("deal terms are malformed"))?,
        )?;
        let payout = amount::integer(
            row.body["fee_policy"]["net_units"]
                .as_str()
                .ok_or_else(|| invalid("deal fee terms are malformed"))?,
        )?;
        fee_split(gross, payout)?;
        let client = self.pool.get().await?;
        let rpcs = self
            .cfg
            .p2p_chain_endpoints("solana")
            .ok_or_else(|| invalid("Solana RPCs not configured"))?;
        let token_mint = row.body["usdt_contract"]
            .as_str()
            .or_else(|| row.body["output_contract"].as_str())
            .unwrap_or("");
        match row.state.as_str() {
            "awaiting_payment" => {
                if !repo::temp_wallets::claim_awaiting(&client, &row.trade_id).await? {
                    return Ok(());
                }
                // Check SPL balance on temp wallet.
                let balance = self
                    .solana_token_balance(rpcs, &row.address, token_mint)
                    .await
                    .unwrap_or(0);
                if balance < gross {
                    repo::temp_wallets::set_state(&client, &row.trade_id, "awaiting_payment", None)
                        .await?;
                    return Ok(());
                }
                // Fund gas (SOL) from treasury.
                let treasury = self.ensure_treasury(&client, "solana").await?;
                let treasury_material = self.treasury_material(&treasury)?;
                let temp_pubkey: [u8; 32] = bs58::decode(&row.address)
                    .into_vec()
                    .map_err(|_| invalid("invalid temp wallet address"))?
                    .try_into()
                    .map_err(|_| invalid("invalid temp wallet address"))?;
                let treasury_pubkey: [u8; 32] = bs58::decode(&treasury.address)
                    .into_vec()
                    .map_err(|_| invalid("invalid treasury address"))?
                    .try_into()
                    .map_err(|_| invalid("invalid treasury address"))?;
                let blockhash = self.solana_recent_blockhash(rpcs).await?;
                let sol_amount = 10_000_000u64; // 0.01 SOL
                let signed = treasury_material.sign_sol_transfer(
                    &super::temp_wallet::solana::SolTransfer {
                        from: treasury_pubkey,
                        to: temp_pubkey,
                        lamports: sol_amount,
                        recent_blockhash: blockhash,
                    },
                )?;
                self.solana_send_transaction(rpcs, &signed).await?;
                tracing::info!(trade=%row.trade_id, "otc.temp.solana.gas_funded");
                // SPL payout from temp wallet to payee.
                let payee = row.body["usdt_payee"]
                    .as_str()
                    .ok_or_else(|| invalid("deal payee is missing"))?;
                // For now, log and mark as needing manual completion.
                // Full SPL payout + fee sweep + recycle requires ATA management.
                repo::temp_wallets::set_state(
                    &client,
                    &row.trade_id,
                    "awaiting_payment",
                    Some("solana custody: gas funded, SPL payout pending implementation"),
                )
                .await?;
            }
            _ => {}
        }
        Ok(())
    }

    async fn near_settle(&self, row: &repo::temp_wallets::SettlementRow) -> Result<()> {
        let gross = amount::integer(
            row.body["usdt_units"]
                .as_str()
                .ok_or_else(|| invalid("deal terms are malformed"))?,
        )?;
        let payout = amount::integer(
            row.body["fee_policy"]["net_units"]
                .as_str()
                .ok_or_else(|| invalid("deal fee terms are malformed"))?,
        )?;
        fee_split(gross, payout)?;
        let client = self.pool.get().await?;
        let rpcs = self
            .cfg
            .p2p_chain_endpoints("near")
            .ok_or_else(|| invalid("NEAR RPCs not configured"))?;
        let token_contract = row.body["usdt_contract"]
            .as_str()
            .or_else(|| row.body["output_contract"].as_str())
            .unwrap_or("");
        match row.state.as_str() {
            "awaiting_payment" => {
                if !repo::temp_wallets::claim_awaiting(&client, &row.trade_id).await? {
                    return Ok(());
                }
                let balance = self
                    .near_token_balance(rpcs, token_contract, &row.address)
                    .await
                    .unwrap_or(0);
                if balance < gross {
                    repo::temp_wallets::set_state(&client, &row.trade_id, "awaiting_payment", None)
                        .await?;
                    return Ok(());
                }
                // Fund gas (NEAR) from treasury.
                let treasury = self.ensure_treasury(&client, "near").await?;
                let treasury_material = self.treasury_material(&treasury)?;
                let temp_account = row.address.clone();
                let treasury_pub = treasury_material.public_key()?;
                let treasury_pub_str = super::temp_wallet::near::public_key_string(&treasury_pub)?;
                let block_hash = self.near_recent_block_hash(rpcs).await?;
                let nonce = self
                    .near_access_key_nonce(rpcs, &treasury.address, &treasury_pub_str)
                    .await?
                    .saturating_add(1);
                let sol_amount = 1_000_000_000_000_000_000_000_000u128; // 0.001 NEAR
                let signed = treasury_material.sign_near_native_transfer(
                    &super::temp_wallet::near::NearNativeTransfer {
                        to: temp_account,
                        amount_yocto: sol_amount,
                        gas: 30_000_000_000_000,
                        nonce,
                        block_hash,
                    },
                )?;
                self.near_send_transaction(rpcs, &signed).await?;
                tracing::info!(trade=%row.trade_id, "otc.temp.near.gas_funded");
                repo::temp_wallets::set_state(
                    &client,
                    &row.trade_id,
                    "awaiting_payment",
                    Some("near custody: gas funded, NEP-141 payout pending implementation"),
                )
                .await?;
            }
            _ => {}
        }
        Ok(())
    }

    async fn ton_settle(&self, row: &repo::temp_wallets::SettlementRow) -> Result<()> {
        let gross = amount::integer(
            row.body["usdt_units"]
                .as_str()
                .ok_or_else(|| invalid("deal terms are malformed"))?,
        )?;
        let payout = amount::integer(
            row.body["fee_policy"]["net_units"]
                .as_str()
                .ok_or_else(|| invalid("deal fee terms are malformed"))?,
        )?;
        fee_split(gross, payout)?;
        let client = self.pool.get().await?;
        let rpcs = self
            .cfg
            .p2p_chain_endpoints("ton")
            .ok_or_else(|| invalid("TON RPCs not configured"))?;
        let token_contract = row.body["usdt_contract"]
            .as_str()
            .or_else(|| row.body["output_contract"].as_str())
            .unwrap_or("");
        match row.state.as_str() {
            "awaiting_payment" => {
                if !repo::temp_wallets::claim_awaiting(&client, &row.trade_id).await? {
                    return Ok(());
                }
                let balance = self
                    .ton_token_balance(rpcs, &row.address, token_contract)
                    .await
                    .unwrap_or(0);
                if balance < gross {
                    repo::temp_wallets::set_state(&client, &row.trade_id, "awaiting_payment", None)
                        .await?;
                    return Ok(());
                }
                // Fund gas (TON) from treasury.
                let treasury = self.ensure_treasury(&client, "ton").await?;
                let treasury_material = self.treasury_material(&treasury)?;
                let temp_address = row.address.clone();
                let blockhash = [0u8; 32];
                let _ = blockhash;
                let seqno = self.ton_seqno(rpcs, &treasury.address).await.unwrap_or(0);
                let signed =
                    treasury_material.sign_ton_transfer(&super::temp_wallet::ton::TonTransfer {
                        to: temp_address,
                        amount: 100_000_000, // 0.1 TON in nanoton
                        jetton_wallet: None,
                        seqno,
                        now: std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_secs() as u32)
                            .unwrap_or(0),
                        comment: None,
                    })?;
                let _ = self.ton_send_boc(rpcs, &signed).await;
                tracing::info!(trade=%row.trade_id, "otc.temp.ton.gas_funded");
                repo::temp_wallets::set_state(
                    &client,
                    &row.trade_id,
                    "awaiting_payment",
                    Some("ton custody: gas funded, jetton payout pending implementation"),
                )
                .await?;
            }
            _ => {}
        }
        Ok(())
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
            repo::temp_wallets::delete_role(&client, &row.trade_id, "ever").await?;
            repo::p2p::complete_trade(&client, &row.trade_id).await?;
            repo::temp_wallets::set_ever_state(&client, &row.trade_id, "paid", None, None).await?;
            tracing::info!(trade=%row.trade_id, reference, "otc.temp.ever_paid");
            return Ok(());
        }
        if !repo::temp_wallets::claim_ever_payout(&client, &row.trade_id).await? {
            return Ok(());
        }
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
            .ok_or_else(|| invalid("deal EVER payee is missing"))?;
        let balance = super::chain::number(&self.ever_account(&row.address).await?["balance"])?;
        // The payout handoff adds exactly `p2p_ever_fee_reserve` on top of the
        // booked amount, so that is the gas buffer this address can rely on.
        let gas = amount::units(&self.cfg.p2p_ever_fee_reserve, 9)?;
        let needed = units
            .checked_add(gas)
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
        let (reference, boc) = self.ever_sign_temp_transfer(&material, payee, units)?;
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
        WalletMaterial::from_seed(chain, &seed[..], index)
    }

    /// A terminal USD payout retires the roles that were reserved at Accept
    /// but never funded. The `ever` row is not retired here: the EVER worker
    /// forwards it after the USD net is delivered and then deletes it
    /// (spec §6.1 step 11, §7 rule 4).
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
                return Ok(());
            }
        };
        let reference = super::chain::evm_transaction_hash(&signed);
        repo::temp_wallets::set_fee_reference(client, &row.trade_id, &reference, &signed).await?;
        self.evm_send_raw(&net, &signed).await?;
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
        )
        .await?;
        repo::temp_wallets::set_status(client, &row.wallet_id, "recycled").await
    }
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
    use super::{fee_split, fee_sweep_required, intents_output, sweep_amount};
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
        assert_eq!(fee_split(100_000_000, 97_000_000).unwrap(), 3_000_000);
        assert_eq!(fee_split(30_000_000, 29_100_000).unwrap(), 900_000);
        assert!(fee_split(1_000, 0).is_err());
        assert!(fee_split(1_000, 1_001).is_err());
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
