//! Customer-first, non-custodial EVER/USDT OTC settlement.
mod test_workspace;
#[cfg(test)]
use pay3flow_wallets::custody;
use pay3flow_wallets::{amount, avatar, config, error, wallet};
#[cfg(test)]
mod login;
pub use test_workspace::{Draft, OrderType, Side, TestOtc};

mod accounting;
mod aml;
mod balances;
mod booking;
mod chain;
pub use chain::ton::canonical_address as canonical_ton_address;
pub mod chat;
pub use error::Error;
mod escrow;
mod everwallet;
mod federation;
mod funding;
mod history;
pub mod http;
mod metrics;
mod model;
mod multisig;
mod operations;
mod p2p;
mod p2p_fee;
mod protocol;
mod public_offers;
pub(crate) mod repo;
mod reporting;
mod review;
mod temp_settle;
mod temp_wallet;
#[cfg(test)]
mod tests;
mod transfers;
mod vault;
mod volumes;
pub use wallet::{
    address as wallet_address, origin_host as wallet_origin_host, proof_wallet,
    verify_evm as verify_evm_message, ProofRequest as WalletProofRequest,
};
mod workers;

use crate::{db::DbPool, route_engine::NearIntentsProvider};
use error::Result;
use std::sync::Arc;

/// Durable OTC application service. New funded orders retain local EVER
/// keys only. Stablecoin custody and automatic verification are described in
/// `docs/otc-intents.md`.
#[derive(Clone)]
pub struct Service {
    pub(crate) wallets: pay3flow_wallets::Service,
    pub(crate) secrets_key: Arc<str>,
    pub(crate) ton_pace: Arc<chain::ton::TonPacer>,
    pub(crate) near_intents: Option<NearIntentsProvider>,
    pub(crate) telegram: Option<pay3flow_runtime::offers::OfferNotifier>,
    pub(crate) chat_rate: Arc<
        std::sync::Mutex<
            std::collections::HashMap<
                String,
                (Vec<std::time::Instant>, Option<std::time::Instant>),
            >,
        >,
    >,
}
impl std::ops::Deref for Service {
    type Target = pay3flow_wallets::Service;
    fn deref(&self) -> &Self::Target {
        &self.wallets
    }
}
#[cfg(test)]
impl std::ops::DerefMut for Service {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.wallets
    }
}
impl Service {
    /// Load OTC configuration, disabled by default, and build bounded HTTP transport.
    pub fn build(
        pool: DbPool,
        origin: &str,
        secrets_key: &str,
        jwt_secret: &str,
    ) -> anyhow::Result<Self> {
        let wallets = pay3flow_wallets::Service::build(pool, origin, secrets_key, jwt_secret)?;
        let ton_pace = Arc::new(chain::ton::TonPacer::new(std::time::Duration::from_millis(
            wallets.cfg.ton_request_interval_ms,
        )));
        Ok(Self {
            wallets,
            secrets_key: Arc::from(secrets_key),
            ton_pace,
            near_intents: None,
            telegram: None,
            chat_rate: Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
        })
    }
    pub fn with_near_intents(mut self, provider: NearIntentsProvider) -> Self {
        self.near_intents = Some(provider);
        self
    }
    pub fn with_telegram(
        mut self,
        notifier: Option<pay3flow_runtime::offers::OfferNotifier>,
    ) -> Self {
        self.telegram = notifier;
        self
    }
    pub(crate) async fn ready(&self) -> Result<()> {
        if !self.cfg.enabled {
            return Err(Error::Disabled);
        }
        let client = self.pool.get().await?;
        let mode = crate::otc::repo::metrics::control_demo(&client).await?;
        if mode.is_some_and(|mode| mode != self.cfg.demo) {
            return Err(Error::Disabled);
        }
        let paused = crate::otc::repo::metrics::control_paused(&client).await?;
        let unhealthy = crate::otc::repo::metrics::unhealthy_observers(&client).await?;
        if paused || unhealthy > 0 {
            return Err(Error::Disabled);
        }
        Ok(())
    }
    pub(crate) async fn quoting(&self) -> Result<()> {
        use chrono::Timelike;
        self.ready().await?;
        let hour = chrono::Utc::now().hour();
        if hour < self.cfg.staffed_utc_start || hour >= self.cfg.staffed_utc_end {
            return Err(Error::Disabled);
        }
        Ok(())
    }
    /// Start persistent observation, relay reconciliation, and incident notification workers.
    pub fn start(&self) {
        self.start_aml();
        // Slow replicated HTTPS reads must not block deposit polling, EVER
        // broadcasts or the incident heartbeat.
        if self.cfg.intents_vault.is_some() && self.p2p_available() && !self.cfg.demo {
            let service = self.clone();
            tokio::spawn(async move {
                loop {
                    if let Err(error) = service.vault_tick().await {
                        tracing::warn!(%error,"otc.intents.settlement_failed");
                    }
                    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                }
            });
        }
        let service = self.clone();
        tokio::spawn(async move {
            // Provision the custody treasuries once so their addresses are public
            // and can be funded before the first deal needs gas.
            service.bootstrap_treasuries().await;
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(5));
            loop {
                interval.tick().await;
                if let Err(error) = service.tick().await {
                    tracing::warn!(error = %error, "otc.worker.tick_failed");
                }
            }
        });
    }
}
