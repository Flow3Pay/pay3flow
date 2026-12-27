//! One durable work item per settlement tick. Do not hold a database
//! transaction open over RPC or broadcast before committing the envelope.
use super::{base58_32, unix_now, TokenChain};
use crate::otc::{
    chain::{self, evm_transaction_hash},
    error::{invalid, Result},
    repo::{
        temp_pool::{self, Job},
        temp_wallets,
    },
    temp_wallet::{self, Chain, WalletMaterial},
    Service,
};
use deadpool_postgres::Client;
use serde_json::json;

pub(super) const TON_ACTIVATION: u128 = 1_050_000_000;
const TON_DEPLOY_RETURN: u64 = 500_000_000;
pub(super) const TON_TREASURY_MINIMUM: u128 = TON_ACTIVATION + 500_000_000;

impl Service {
    pub(crate) async fn temp_pool_tick(&self) -> Result<()> {
        if !self.cfg.temp_wallets {
            return Ok(());
        }
        let mut db = self.pool.get().await?;
        let networks = self.cfg.temp_wallet_networks();
        let Some(network) = temp_pool::next_chain(&db, &networks).await? else {
            return Ok(());
        };
        let job = match temp_pool::next_job(&db, &network).await? {
            Some(job) => job,
            None => {
                let tx = db.transaction().await?;
                // Preserve create_based_on for replacements. Never derive a
                // second child just because the first one changed roles.
                let parent = tx
                    .query_opt(
                        "SELECT id,derivation_index,salt,key_ciphertext
                    FROM otc_temp_wallets w WHERE chain=$1 AND pool_state='closed'
                    AND role IN ('usd','usd_in') AND NOT EXISTS
                    (SELECT 1 FROM otc_temp_wallets c WHERE c.parent_wallet_id=w.id)
                    ORDER BY updated_at LIMIT 1 FOR UPDATE SKIP LOCKED",
                        &[&network],
                    )
                    .await?;
                let id = if let Some(row) = parent {
                    let child = self
                        .material_for(
                            &network,
                            row.get(1),
                            &row.get::<_, Vec<u8>>(2),
                            &row.get::<_, Vec<u8>>(3),
                        )?
                        .derive_next()?;
                    let sealed = temp_wallet::seal(&self.secrets_key, child.seed())?;
                    let id = uuid::Uuid::new_v4();
                    if !temp_wallets::insert(
                        &tx,
                        &id,
                        None,
                        "usd",
                        &network,
                        &child.address()?,
                        child.derivation_index(),
                        &sealed.salt,
                        &sealed.ciphertext,
                        Some(&row.get(0)),
                        false,
                    )
                    .await?
                    {
                        return Err(invalid("temporary wallet child already exists"));
                    }
                    id
                } else {
                    self.create_wallet(&tx, "usd", Chain::parse(&network)?)
                        .await?
                        .0
                };
                tx.execute(
                    "UPDATE otc_temp_wallets SET pool_state='preparing' WHERE id=$1",
                    &[&id],
                )
                .await?;
                tx.commit().await?;
                temp_pool::next_job(&db, &network)
                    .await?
                    .ok_or_else(|| invalid("wallet queue entry disappeared"))?
            }
        };
        if let Err(error) = self.process_pool_job(&db, &job).await {
            db.execute(
                "UPDATE otc_temp_wallets SET pool_error=$2 WHERE id=$1",
                &[&job.id, &error.to_string()],
            )
            .await?;
            tracing::warn!(id=%job.id,chain=job.chain,state=job.state,%error,"otc.temp.pool_deferred");
        }
        Ok(())
    }

    async fn process_pool_job(&self, db: &Client, job: &Job) -> Result<()> {
        let token = TokenChain::parse(&job.chain);
        let endpoints = self.cfg.p2p_chain_endpoints(&job.chain).unwrap_or_default();
        if token.is_some() && endpoints.len() < 2 {
            return Err(invalid("two activation readers required"));
        }
        if let (Some(reference), Some(signed), Some(treasury)) =
            (&job.reference, &job.signed, &job.treasury)
        {
            let funding = job.state == "funding";
            let (sender, recipient) = if funding {
                (treasury, &job.address)
            } else {
                (&job.address, treasury)
            };
            let receipt = match token {
                Some(TokenChain::Ton) => {
                    self.ton_message_confirmed(
                        endpoints,
                        reference,
                        sender,
                        Some(signed),
                        Some(recipient),
                    )
                    .await?
                }
                Some(chain) => {
                    let first = self
                        .token_confirmed(chain, &endpoints[..1], reference, sender, Some(signed))
                        .await?;
                    let second = self
                        .token_confirmed(chain, &endpoints[1..2], reference, sender, Some(signed))
                        .await?;
                    if first != second {
                        return Err(invalid("independent wallet transfer receipts disagree"));
                    }
                    first
                }
                None => {
                    self.evm_finalized_receipt(
                        &self.temp_evm_net(&job.chain, self.cfg.p2p_usdt())?,
                        reference,
                    )
                    .await?
                }
            };
            let expired = match (token, receipt) {
                (Some(chain), None) => {
                    self.token_transaction_expired(chain, endpoints, reference, sender, signed)
                        .await?
                }
                _ => false,
            };
            if receipt == Some(false) || expired {
                let retry = match job.state.as_str() {
                    "funding" => "preparing",
                    "deploying" => "funded",
                    "returning" => "closing",
                    _ => return Err(invalid("unexpected wallet transfer state")),
                };
                temp_pool::retry(db, job, retry).await?;
                return Err(invalid(
                    "wallet transfer failed or expired before execution",
                ));
            }
            if receipt.is_none() {
                if job.overdue {
                    return Err(invalid(
                        "wallet transfer unconfirmed for 30 minutes; reconcile the saved envelope",
                    ));
                }
                if token == Some(TokenChain::Ton)
                    && temp_wallet::ton::message_validity(signed)?.0 <= unix_now()
                {
                    // A TON receipt may still be inside the finality window.
                    return Ok(());
                }
                if !temp_pool::claim_replay(db, job).await? {
                    return Ok(());
                }
                return self
                    .broadcast_pool_transfer(job, token, endpoints, signed)
                    .await;
            }
            if job.state == "returning" {
                return temp_pool::advance(db, job, "closed", None).await;
            }
            // Never sign a second top-up from a lagging balance read.
            if funding {
                return temp_pool::advance(db, job, "funded", None).await;
            }
            if job.state != "deploying" {
                return Err(invalid("unexpected wallet activation state"));
            }
            if !self.ton_active(endpoints, &job.address).await?
                || self
                    .pool_native_balance(TokenChain::Ton, endpoints, &job.address)
                    .await?
                    < TokenChain::Ton.gas_reserve()
            {
                return Err(invalid("TON deployment or gas reserve not confirmed"));
            }
            return temp_pool::advance(db, job, "ready", None).await;
        }

        let material = self.material_for(&job.chain, job.index, &job.salt, &job.ciphertext)?;
        if material.address()? != job.address {
            return Err(invalid("wallet queue key mismatch"));
        }
        // Never consume a late deposit as fees or drain its gas. Preserve
        // the encrypted key for reconciliation outside the allocatable pool.
        if let Some(contract) = &job.token {
            let balance = if let Some(chain) = token {
                let balance = self
                    .token_custody_balance(chain, &endpoints[..1], &job.address, contract)
                    .await?;
                if balance
                    != self
                        .token_custody_balance(chain, &endpoints[1..2], &job.address, contract)
                        .await?
                {
                    return Err(invalid("independent wallet token balances disagree"));
                }
                balance
            } else {
                self.erc20_balance_of(
                    &self.temp_evm_net(&job.chain, contract)?,
                    &job.address,
                    &json!("latest"),
                )
                .await?
            };
            let expected = if job.state == "closing" {
                0
            } else {
                job.dust as u128
            };
            if balance != expected {
                // Allow for indexer lag before isolating this key. Otherwise
                // one late payment could stall the entire chain's queue.
                if job.overdue {
                    temp_pool::advance(db, job, "blocked", None).await?;
                }
                return Err(invalid(
                    "unexpected token balance; reconcile late deposits before reuse or closure",
                ));
            }
        }
        if job.state == "closing" {
            let treasury = self.ensure_treasury(db, &job.chain).await?;
            let Some(pair) = self
                .sign_pool_return(job, token, endpoints, &material, &treasury.address)
                .await?
            else {
                return temp_pool::advance(db, job, "closed", None).await;
            };
            return self
                .submit_pool_transfer(db, job, "returning", &treasury.address, pair)
                .await;
        }
        if !matches!(job.state.as_str(), "preparing" | "funded") {
            return Err(invalid("wallet transfer is missing its envelope"));
        }
        let Some(chain) = token else {
            return temp_pool::advance(db, job, "ready", None).await;
        };
        let balance = self
            .pool_native_balance(chain, endpoints, &job.address)
            .await?;
        let active = chain != TokenChain::Ton
            || (balance > 0 && self.ton_active(endpoints, &job.address).await?);
        let required = if active {
            self.token_native_requirement(chain, endpoints).await?
        } else {
            TON_ACTIVATION
        };
        if balance < required {
            if job.state == "funded" {
                return Err(invalid(
                    "confirmed activation balance is not visible on both RPCs",
                ));
            }
            if temp_wallets::pending_treasury_send(db, &job.chain).await? {
                return Ok(());
            }
            self.temp_treasury_gas_preflight(&job.chain).await?;
            let treasury = self.ensure_treasury(db, &job.chain).await?;
            let pair = self
                .token_gas(
                    chain,
                    endpoints,
                    &treasury,
                    &job.address,
                    required - balance,
                )
                .await?;
            return self
                .submit_pool_transfer(db, job, "funding", &treasury.address, pair)
                .await;
        }
        if !active {
            // A non-bounceable credit alone leaves an uninitialized account.
            // The seqno-zero return deploys V4R2 and recovers the surplus.
            let treasury = self.ensure_treasury(db, &job.chain).await?;
            let signed = material.sign_ton_transfer(&temp_wallet::ton::TonTransfer {
                to: treasury.address.clone(),
                amount: TON_DEPLOY_RETURN,
                jetton_wallet: None,
                seqno: 0,
                now: unix_now(),
                comment: None,
            })?;
            let reference = temp_wallet::ton::message_hash(&signed)?;
            return self
                .submit_pool_transfer(db, job, "deploying", &treasury.address, (reference, signed))
                .await;
        }
        if chain == TokenChain::Near {
            let public = temp_wallet::near::public_key_string(&material.public_key()?)?;
            if !self
                .near_full_access_key_matches(endpoints, &job.address, &public)
                .await?
            {
                return Err(invalid("NEAR implicit account key is not ready"));
            }
        }
        temp_pool::advance(db, job, "ready", None).await
    }

    async fn ton_active(&self, rpcs: &[String], address: &str) -> Result<bool> {
        let seqno = self.ton_seqno(&rpcs[..1], address).await?;
        if seqno != self.ton_seqno(&rpcs[1..2], address).await? {
            return Err(invalid("TON wallet sequence numbers disagree"));
        }
        Ok(seqno > 0)
    }

    async fn pool_native_balance(
        &self,
        chain: TokenChain,
        rpcs: &[String],
        address: &str,
    ) -> Result<u128> {
        let first = self
            .token_native_balance(chain, &rpcs[..1], address)
            .await?;
        if first
            != self
                .token_native_balance(chain, &rpcs[1..2], address)
                .await?
        {
            return Err(invalid("independent wallet activation balances disagree"));
        }
        Ok(first)
    }

    async fn submit_pool_transfer(
        &self,
        db: &Client,
        job: &Job,
        state: &str,
        treasury: &str,
        (reference, signed): (String, Vec<u8>),
    ) -> Result<()> {
        temp_pool::advance(db, job, state, Some((treasury, &reference, &signed))).await?;
        self.broadcast_pool_transfer(
            job,
            TokenChain::parse(&job.chain),
            self.cfg.p2p_chain_endpoints(&job.chain).unwrap_or_default(),
            &signed,
        )
        .await
    }

    async fn broadcast_pool_transfer(
        &self,
        job: &Job,
        chain: Option<TokenChain>,
        rpcs: &[String],
        signed: &[u8],
    ) -> Result<()> {
        if let Some(chain) = chain {
            self.broadcast_token(chain, rpcs, signed).await
        } else {
            self.evm_send_raw(&self.temp_evm_net(&job.chain, self.cfg.p2p_usdt())?, signed)
                .await
                .map(|_| ())
        }
    }

    async fn sign_pool_return(
        &self,
        job: &Job,
        chain: Option<TokenChain>,
        rpcs: &[String],
        material: &WalletMaterial,
        treasury: &str,
    ) -> Result<Option<(String, Vec<u8>)>> {
        let Some(chain) = chain else {
            let net = self.temp_evm_net(&job.chain, self.cfg.p2p_usdt())?;
            return Ok(self
                .evm_sign_gas_return(material, &net, treasury)
                .await?
                .map(|signed| (evm_transaction_hash(&signed), signed)));
        };
        let balance = self.pool_native_balance(chain, rpcs, &job.address).await?;
        if balance == 0 {
            return Ok(None);
        }
        Ok(Some(match chain {
            TokenChain::Ton => {
                let seqno = self.ton_seqno(rpcs, &job.address).await?;
                let signed = material.sign_ton_return(treasury, seqno, unix_now())?;
                (temp_wallet::ton::message_hash(&signed)?, signed)
            }
            TokenChain::Near => {
                let public = temp_wallet::near::public_key_string(&material.public_key()?)?;
                let nonce = self
                    .near_access_key_nonce(rpcs, &job.address, &public)
                    .await?
                    .saturating_add(1);
                material.sign_near_return(
                    treasury,
                    nonce,
                    self.near_recent_block_hash(rpcs).await?,
                )?
            }
            TokenChain::Solana => {
                let (recent_blockhash, height) = self.solana_recent_blockhash(rpcs).await?;
                let from = base58_32(&job.address)?;
                let mut close_mint = None;
                if let Some(mint) = &job.token {
                    let mint = base58_32(mint)?;
                    let ata =
                        bs58::encode(temp_wallet::solana::associated_token_address(&from, &mint))
                            .into_string();
                    let account = self
                        .solana_read(
                            &rpcs[0],
                            "getAccountInfo",
                            json!([ata,{"encoding":"base64","commitment":"finalized"}]),
                        )
                        .await?;
                    if !account["value"].is_null() {
                        close_mint = Some(mint);
                    }
                }
                // Price this exact instruction set. The amount field is fixed width.
                let mut transfer = temp_wallet::solana::SolTransfer {
                    from,
                    to: base58_32(treasury)?,
                    lamports: 1,
                    recent_blockhash,
                };
                let probe = material.sign_sol_return(&transfer, close_mint)?;
                let tx: solana_transaction::Transaction =
                    bincode::deserialize(&probe).map_err(|_| invalid("invalid SOL return"))?;
                use base64::Engine;
                let message = base64::engine::general_purpose::STANDARD.encode(tx.message_data());
                let fee = self
                    .solana_read(
                        &rpcs[0],
                        "getFeeForMessage",
                        json!([message,{"commitment":"finalized"}]),
                    )
                    .await?;
                let fee = chain::number(&fee["value"])?;
                transfer.lamports = balance
                    .saturating_sub(fee)
                    .try_into()
                    .map_err(|_| invalid("invalid SOL balance"))?;
                if transfer.lamports == 0 {
                    return Ok(None);
                }
                let signed = material.sign_sol_return(&transfer, close_mint)?;
                (
                    temp_wallet::solana::signature(&signed)?,
                    temp_wallet::solana::with_expiry(&signed, height),
                )
            }
        }))
    }
}
