//! Customer-first, non-custodial EVER/USDT OTC settlement.
mod test_workspace;
pub use route_provider::OtcRouteProvider;
pub use test_workspace::{Draft, OrderType, Side, TestOtc};

mod accounting;
mod aml;
mod amount;
pub(crate) mod avatar;
mod balances;
mod booking;
mod chain;
pub(crate) use chain::ton::canonical_address as canonical_ton_address;
pub(crate) mod chat;
mod config;
mod custody;
mod error;
pub(crate) use error::Error;
mod escrow;
mod everwallet;
mod federation;
mod funding;
mod history;
pub(crate) mod http;
mod login;
mod metrics;
mod model;
mod multisig;
mod operations;
mod p2p;
mod p2p_fee;
mod protocol;
mod public_offers;
mod qr;
pub(crate) mod repo;
mod reporting;
mod review;
mod route_provider;
mod temp_settle;
mod temp_wallet;
#[cfg(test)]
mod tests;
mod transfers;
mod volumes;
mod wallet;
pub(crate) use wallet::{
    address as wallet_address, origin_host as wallet_origin_host, proof_wallet,
    verify_evm as verify_evm_message, ProofRequest as WalletProofRequest,
};
mod workers;

use crate::{
    core::{crypto::SecretBox, jwt::Jwt},
    db::DbPool,
    route_engine::NearIntentsProvider,
};
use config::Config;
use error::Result;
use std::sync::Arc;

/// Durable OTC application service. It never stores customer or desk login
/// signing keys; platform temp wallets are a separate, not-yet-enabled custody
/// boundary documented in `docs/OTC_TEMP_MULTICHAIN_WALLETS.md`.
#[derive(Clone)]
pub struct Service {
    pub(crate) pool: DbPool,
    pub(crate) cfg: Arc<Config>,
    pub(crate) secrets: SecretBox,
    pub(crate) secrets_key: Arc<str>,
    pub(crate) jwt: Jwt,
    pub(crate) http: reqwest::Client,
    pub(crate) ton_pace: Arc<chain::ton::TonPacer>,
    pub(crate) near_intents: Option<NearIntentsProvider>,
    pub(crate) telegram: Option<crate::tg::offers::OfferNotifier>,
    pub(crate) chat_rate: Arc<
        std::sync::Mutex<
            std::collections::HashMap<
                String,
                (Vec<std::time::Instant>, Option<std::time::Instant>),
            >,
        >,
    >,
}
impl Service {
    /// Load OTC configuration, disabled by default, and build bounded HTTP transport.
    pub fn build(
        pool: DbPool,
        origin: &str,
        secrets_key: &str,
        jwt_secret: &str,
    ) -> anyhow::Result<Self> {
        let cfg = Config::load(origin)?;
        if (cfg.enabled
            || cfg.public_offers_enabled
            || cfg.p2p_enabled
            || cfg.everscale_multisig_backend.is_some())
            && !cfg.demo
            && (secrets_key.len() < 32 || jwt_secret.len() < 32)
        {
            anyhow::bail!("live OTC requires strong secrets");
        }
        let ton_pace = Arc::new(chain::ton::TonPacer::new(std::time::Duration::from_millis(
            cfg.ton_request_interval_ms,
        )));
        Ok(Self {
            pool,
            cfg: Arc::new(cfg),
            secrets: SecretBox::new(secrets_key),
            secrets_key: Arc::from(secrets_key),
            jwt: Jwt::new(&format!("otc:{jwt_secret}")),
            http: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(15))
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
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
    pub fn with_telegram(mut self, notifier: Option<crate::tg::offers::OfferNotifier>) -> Self {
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
