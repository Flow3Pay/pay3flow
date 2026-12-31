//! Wallet identity, proof verification and session storage shared by users and OTC.
use config::Config;
use core::{crypto::SecretBox, jwt::Jwt};
use db::DbPool;
pub use error::Error;
use error::{invalid, Result};
use pay3flow_runtime::{core, db, route_engine, route_execution};
use std::sync::Arc;
pub use ton::canonical_address as canonical_ton_address;
pub mod aml;
pub mod amount;
pub mod avatar;
pub mod chain;
pub mod config;
pub mod custody;
pub mod error;
pub mod escrow;
pub mod everwallet;
pub mod http;
pub mod intents_asset;
pub mod login;
pub mod repo;
pub mod ton;
pub mod wallet;
pub use wallet::{
    address as wallet_address, origin_host as wallet_origin_host, proof_wallet,
    verify_evm as verify_evm_message, ProofRequest as WalletProofRequest,
};

#[derive(Clone)]
pub struct Service {
    pub pool: DbPool,
    pub cfg: Arc<Config>,
    pub secrets: SecretBox,
    pub jwt: Jwt,
    pub http: reqwest::Client,
}
impl Service {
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
        Ok(Self {
            pool,
            cfg: Arc::new(cfg),
            secrets: SecretBox::new(secrets_key),
            jwt: Jwt::new(&format!("otc:{jwt_secret}")),
            http: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(15))
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
        })
    }
    pub fn p2p_available(&self) -> bool {
        self.cfg.p2p_enabled
            && self.public_offers_available()
            && self.wallet_proof_chain_available("ethereum")
            && self.cfg.p2p_rpc().len() >= 2
    }
    /// Whether the desk publishes offers the route engine may quote as a venue.
    pub fn public_offers_available(&self) -> bool {
        self.cfg.public_offers_enabled
            && !self.cfg.demo
            && self.cfg.p2p_offers_mainnet()
            && self.wallet_login_available()
            && self.wallet_proof_chain_available("everscale")
    }
    pub fn relay_actor_url(&self, actor: &str) -> Result<String> {
        let prefix = format!("{}/actors/", self.cfg.relay_origin.trim_end_matches('/'));
        let handle = actor
            .strip_prefix(&prefix)
            .ok_or_else(|| invalid("actor must be hosted by the configured LF relay"))?;
        if handle.is_empty()
            || handle.len() > 63
            || !handle
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(invalid("invalid LF actor IRI"));
        }
        Ok(actor.into())
    }
}
