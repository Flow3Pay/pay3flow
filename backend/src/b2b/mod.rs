//! B2B crypto routing API v1.
//!
//! A business asks Pay3Flow to move value from A to B. The router quotes only
//! executable sources (NEAR Intents in v1), the business funds a per-order
//! deposit address, and the platform keeps a capped margin embedded in
//! `appFees` instead of charging a visible commission.
//!
//! The service deliberately stores money as text: provider quotes, business
//! amounts and the fee ledger are exact decimal strings.

pub mod activity;
pub mod key_coverage;
pub mod keys;
pub mod model;
mod near_fee;
pub mod page;
pub mod portal;
pub mod qr;
pub(crate) mod receiving;
mod relay;
mod routes;
pub(crate) mod testnet;
mod ton;
pub mod wallet_login;
pub mod webhook;
mod worker;

use std::time::Duration;

use anyhow::Context;
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use deadpool_postgres::GenericClient;
use rand::rngs::OsRng;
use rand::RngCore;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::core::crypto::SecretBox;
use crate::db::repo::b2b as repo;
use crate::db::DbPool;
use crate::route_engine::{
    Amount, AppFee, Asset, NearIntentsProvider, NearQuoteHttpError, NearQuoteRequest,
    QuoteUnavailable,
};

use self::model::{
    AnalyticsView, AssetAmount, CheckoutStatusView, CheckoutView, CreateCheckoutRequest,
    CreateTransferRequest, FailureReason, QuoteRequest, QuoteView, TransferEventView, TransferView,
};

/// Every webhook kind v1 can emit to a merchant endpoint.
pub const WEBHOOK_EVENTS: &[&str] = &[
    "order.quoted",
    "order.awaiting_deposit",
    "order.processing",
    "order.paid",
    "order.underpaid",
    "order.overpaid",
    "order.expired",
    "order.failed",
    "order.refunded",
    "order.cancelled",
];

const DEFAULT_MARGIN_CAP_BPS: u32 = 70;
const MAX_QUOTE_TTL_SECS: u64 = 60 * 60;
const MAX_WEBHOOK_SECRET_BYTES: usize = 32;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Unauthorized(String),
    #[error("transfer not found")]
    NotFound,
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    Unavailable(String),
    #[error("route_unavailable")]
    RouteUnavailable,
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

impl From<tokio_postgres::Error> for Error {
    fn from(error: tokio_postgres::Error) -> Self {
        Self::Internal(error.into())
    }
}

impl From<deadpool_postgres::PoolError> for Error {
    fn from(error: deadpool_postgres::PoolError) -> Self {
        Self::Internal(error.into())
    }
}

impl From<serde_json::Error> for Error {
    fn from(error: serde_json::Error) -> Self {
        Self::Internal(error.into())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Exact {
    Input,
    Output,
}

impl Exact {
    fn as_str(self) -> &'static str {
        match self {
            Self::Input => "input",
            Self::Output => "output",
        }
    }
}

#[derive(Clone)]
pub struct Service {
    pool: DbPool,
    near: NearIntentsProvider,
    secrets: SecretBox,
    fee_recipient: Option<String>,
    margin_bps: u32,
    margin_cap_bps: u32,
    quote_ttl: Duration,
    public_origin: String,
    wallet_origin: Option<String>,
    enabled: bool,
    project_token_environment: keys::KeyEnv,
    tidepool_checkout: bool,
    pilot: Option<routes::Pilot>,
    relay: Option<relay::Relay>,
    ton_proof: Option<ton::TonProof>,
    near_fees: Option<near_fee::NearFees>,
}

struct PreparedQuote {
    provider: &'static str,
    routing_pilot: bool,
    exact: Exact,
    input: Amount,
    output: Amount,
    best_output: String,
    captured_bps: i32,
    app_fee_bps: i32,
    deposit_address: String,
    refund_address: String,
    provider_quote_id: String,
    expires_at: DateTime<Utc>,
    raw: Value,
}

#[derive(Clone)]
struct QuoteTarget {
    from: Asset,
    to: Asset,
    exact: Exact,
    amount: Amount,
    recipient: String,
    refund_address: String,
    origin_asset_id: Option<String>,
    output_asset_id: Option<String>,
}

fn executable_quote_error(error: anyhow::Error, pinned: bool) -> Error {
    if error.is::<QuoteUnavailable>()
        || pinned
            && error
                .downcast_ref::<NearQuoteHttpError>()
                .is_some_and(|error| error.status == reqwest::StatusCode::BAD_REQUEST)
    {
        Error::RouteUnavailable
    } else {
        Error::Internal(error.context("NEAR Intents executable quote failed"))
    }
}

impl Service {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        pool: DbPool,
        near: NearIntentsProvider,
        secrets_key: &str,
        fee_recipient: Option<String>,
        margin_bps: u32,
        margin_cap_bps: u32,
        quote_ttl: Duration,
        public_origin: String,
    ) -> Self {
        let margin_cap_bps = margin_cap_bps.min(DEFAULT_MARGIN_CAP_BPS);
        Self {
            pool,
            near,
            secrets: SecretBox::new(secrets_key),
            fee_recipient: fee_recipient
                .map(|recipient| recipient.trim().to_string())
                .filter(|recipient| !recipient.is_empty()),
            margin_bps: margin_bps.min(margin_cap_bps),
            margin_cap_bps,
            quote_ttl: Duration::from_secs(quote_ttl.as_secs().clamp(60, MAX_QUOTE_TTL_SECS)),
            public_origin: public_origin.trim_end_matches('/').to_string(),
            wallet_origin: None,
            enabled: false,
            project_token_environment: keys::KeyEnv::Test,
            tidepool_checkout: false,
            pilot: None,
            relay: None,
            ton_proof: None,
            near_fees: None,
        }
    }

    /// Effective quote TTL. The provider may return a longer deadline than the
    /// request asked for, so the router always caps it locally.
    pub fn quote_ttl(&self) -> Duration {
        self.quote_ttl
    }

    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn with_wallet_origin(mut self, origin: Option<String>) -> anyhow::Result<Self> {
        self.wallet_origin = origin
            .map(|origin| wallet_login::origin(&origin))
            .transpose()?;
        Ok(self)
    }

    pub fn with_route_pilot(mut self, config: &crate::config::Config) -> anyhow::Result<Self> {
        self.project_token_environment = config.b2b_project_token_environment;
        if self.project_token_environment == keys::KeyEnv::Live {
            let provider = reqwest::Url::parse(&config.near_intents_url)?;
            anyhow::ensure!(
                provider.scheme() == "https"
                    && provider
                        .host_str()
                        .is_some_and(|host| host != "usetidepool.tech"
                            && !host.ends_with(".usetidepool.tech"))
                    && !config.b2b_tidepool_checkout
                    && !(config.b2b_route_pilot_merchant.is_some()
                        && config.b2b_route_pilot_env == "test"),
                "Production project keys require a production HTTPS quote provider"
            );
        }
        if config.b2b_tidepool_checkout {
            testnet::validate_provider(&config.near_intents_url)?;
            self.tidepool_checkout = true;
        }
        let test = config.b2b_route_pilot_env == "test";
        self.ton_proof = Some(ton::TonProof::new(
            &config.b2b_ton_proof_url,
            config.b2b_ton_proof_key.clone(),
            test,
        )?);
        let fee_index = config
            .b2b_near_fee_index_url
            .as_deref()
            .or((!test).then_some("https://tx.main.fastnear.com"));
        self.near_fees = fee_index
            .map(|url| near_fee::NearFees::new(url, config.b2b_near_fee_index_key.clone(), test))
            .transpose()?;
        if let Some(key) = &config.relay_api_key {
            self.relay = Some(relay::Relay::new(
                &config.b2b_relay_url,
                key.clone(),
                config.b2b_relay_fee_recipient.clone(),
                config.b2b_relay_execution,
            )?);
        }
        if let Some(merchant) = config.b2b_route_pilot_merchant {
            let near = reqwest::Url::parse(&config.near_intents_url)?;
            let relay = reqwest::Url::parse(&config.b2b_relay_url)?;
            let local_fixture =
                |url: &reqwest::Url| url.scheme() == "http" && url.host_str() == Some("127.0.0.1");
            if config.b2b_route_pilot_env == "test"
                && (!local_fixture(&near) || (self.relay.is_some() && !local_fixture(&relay)))
            {
                anyhow::bail!("B2B test route pilot requires loopback provider fixtures");
            }
            self.pilot = Some(routes::Pilot::new(
                merchant,
                config.b2b_route_pilot_env.clone(),
                config.b2b_route_execution,
                config.b2b_base_gas_usdc.clone(),
            )?);
        }
        Ok(self)
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub(crate) fn project_key_environment(&self) -> keys::KeyEnv {
        self.project_token_environment
    }

    pub fn margin_bps(&self) -> u32 {
        if self.fee_recipient.is_some() {
            self.margin_bps.min(self.margin_cap_bps)
        } else {
            0
        }
    }

    pub fn fee_recipient(&self) -> Option<&str> {
        self.fee_recipient.as_deref()
    }

    async fn client(&self) -> Result<deadpool_postgres::Client> {
        Ok(self.pool.get().await?)
    }

    /// Resolve the caller's merchant account, creating the v1 internal
    /// merchant on first use. API keys are deferred, so the user account is
    /// the merchant identity for now.
    pub(crate) async fn merchant(&self, user_id: Uuid) -> Result<Uuid> {
        let client = self.client().await?;
        if let Some(merchant_id) = repo::merchant_by_user(&client, user_id).await? {
            return Ok(merchant_id);
        }
        let name = format!("merchant-{user_id}");
        let initial_status = match self.project_token_environment {
            keys::KeyEnv::Test => "active",
            keys::KeyEnv::Live => "draft",
        };
        if let Some(merchant_id) =
            repo::insert_merchant(&client, user_id, &name, initial_status).await?
        {
            return Ok(merchant_id);
        }
        let (merchant_id, status) = repo::merchant_status(&client, user_id).await?;
        if status == "suspended" {
            return Err(Error::Unavailable("merchant account is suspended".into()));
        }
        Ok(merchant_id)
    }

    async fn require_production_checkout<C: GenericClient + Sync + ?Sized>(
        &self,
        client: &C,
        merchant: Uuid,
        env: &str,
    ) -> Result<()> {
        if self.project_token_environment != keys::KeyEnv::Live {
            return Ok(());
        }
        if env != "live" {
            return Err(Error::Invalid(
                "Test payments require a separate Pay3Flow test instance".into(),
            ));
        }
        let active: bool = client
            .query_one(
                "SELECT EXISTS(SELECT 1 FROM b2b_merchants WHERE id = $1 AND status = 'active')",
                &[&merchant],
            )
            .await?
            .get(0);
        if !active {
            return Err(Error::Unavailable(
                "An active merchant account is required for production payments".into(),
            ));
        }
        Ok(())
    }

    fn env_value(env: Option<&str>) -> Result<String> {
        match env.unwrap_or("live").trim().to_ascii_lowercase().as_str() {
            "live" => Ok("live".into()),
            "test" => Ok("test".into()),
            other => Err(Error::Invalid(format!(
                "env must be `test` or `live`, got `{other}`"
            ))),
        }
    }

    fn validated_target(request: &QuoteRequest) -> Result<QuoteTarget> {
        if request.input.asset_id.is_some() {
            return Err(Error::Invalid(
                "asset_id is supported on the output side".into(),
            ));
        }
        if request.recipient.trim().is_empty() || request.recipient.len() > 256 {
            return Err(Error::Invalid("invalid recipient".into()));
        }
        if request.refund_address.trim().is_empty() || request.refund_address.len() > 256 {
            return Err(Error::Invalid("invalid refund_address".into()));
        }
        let from = Asset::new(&request.input.asset, Some(&request.input.network))
            .map_err(|error| Error::Invalid(error.to_string()))?;
        let to = Asset::new(&request.output.asset, Some(&request.output.network))
            .map_err(|error| Error::Invalid(error.to_string()))?;
        let input_amount = request.input.amount.as_deref().map(str::trim);
        let output_amount = request.output.amount.as_deref().map(str::trim);
        let (exact, value) = match (input_amount, output_amount) {
            (Some(value), None) if !value.is_empty() => (Exact::Input, value),
            (None, Some(value)) if !value.is_empty() => (Exact::Output, value),
            (Some(_), Some(_)) => {
                return Err(Error::Invalid(
                    "provide an amount on exactly one side of the quote".into(),
                ))
            }
            _ => {
                return Err(Error::Invalid(
                    "an input or output amount is required".into(),
                ))
            }
        };
        if request.output.asset_id.is_some() && exact != Exact::Output {
            return Err(Error::Invalid(
                "Selecting a receiving token ID requires an exact output amount".into(),
            ));
        }
        let asset = if exact == Exact::Input {
            from.clone()
        } else {
            to.clone()
        };
        let amount =
            Amount::new(value, asset).map_err(|error| Error::Invalid(error.to_string()))?;
        if !amount.value.bytes().any(|byte| matches!(byte, b'1'..=b'9')) {
            return Err(Error::Invalid("amount must be greater than zero".into()));
        }
        Ok(QuoteTarget {
            from,
            to,
            exact,
            amount,
            recipient: request.recipient.trim().to_string(),
            refund_address: request.refund_address.trim().to_string(),
            origin_asset_id: None,
            output_asset_id: request.output.asset_id.clone(),
        })
    }

    fn request_hash(request: &QuoteRequest) -> Result<String> {
        let mut canonical = json!({
            "input_asset": request.input.asset.trim().to_ascii_uppercase(),
            "input_network": request.input.network.trim().to_ascii_lowercase(),
            "input_amount": request.input.amount.as_deref().map(str::trim),
            "output_asset": request.output.asset.trim().to_ascii_uppercase(),
            "output_network": request.output.network.trim().to_ascii_lowercase(),
            "output_amount": request.output.amount.as_deref().map(str::trim),
            "recipient": request.recipient.trim(),
            "refund_address": request.refund_address.trim(),
            "external_id": request.external_id,
            "metadata": request.metadata,
        });
        if let Some(asset_id) = &request.output.asset_id {
            canonical["output_asset_id"] = json!(asset_id);
        }
        Ok(to_hex(&Sha256::digest(serde_json::to_vec(&canonical)?)))
    }

    pub(crate) async fn receiving_assets(&self) -> Result<Vec<receiving::ReceivingAsset>> {
        let mut tokens = self
            .near
            .supported_tokens()
            .await
            .into_iter()
            .filter_map(receiving::ReceivingAsset::from_token)
            .collect::<Vec<_>>();
        if tokens.is_empty() {
            return Err(Error::Unavailable(
                "Pay3Flow receiving catalogue is unavailable".into(),
            ));
        }
        tokens.sort_unstable_by(|a, b| {
            (&a.network, &a.symbol, &a.asset_id).cmp(&(&b.network, &b.symbol, &b.asset_id))
        });
        let mut seen = std::collections::HashSet::new();
        tokens.retain(|asset| seen.insert(asset.asset_id.clone()));
        Ok(tokens)
    }

    pub(crate) async fn validate_receiving_address(
        &self,
        asset_id: &str,
        address: &str,
    ) -> Result<receiving::ReceivingAsset> {
        let asset = self
            .receiving_assets()
            .await?
            .into_iter()
            .find(|token| token.asset_id == asset_id)
            .ok_or_else(|| Error::Invalid("Unknown Pay3Flow receiving asset".into()))?;
        asset.validate(address)?;
        Ok(asset)
    }

    async fn request_provider_quote(&self, target: &QuoteTarget) -> Result<PreparedQuote> {
        let classify_failure =
            |error| executable_quote_error(error, target.output_asset_id.is_some());
        if let Some(asset_id) = &target.output_asset_id {
            let token = self
                .validate_receiving_address(asset_id, &target.recipient)
                .await?;
            if target.to.location.as_deref() != Some(&token.network)
                || target.to.symbol != token.symbol
            {
                return Err(Error::Invalid(
                    "Receiving token does not match the output asset and network".into(),
                ));
            }
            if target.exact == Exact::Output {
                crate::route_engine::decimal_to_atomic(&target.amount.value, Some(token.decimals))
                    .map_err(|error| Error::Invalid(error.to_string()))?;
            }
        }
        let margin_bps = self.margin_bps();
        let app_fees = match (&self.fee_recipient, margin_bps) {
            (Some(recipient), bps) if bps > 0 => vec![AppFee {
                recipient: recipient.clone(),
                fee_bps: bps,
            }],
            _ => Vec::new(),
        };
        // A fee-free reference quote tells us what the provider would have
        // delivered without our margin, which is what the ledger records as
        // `best_output`. Without a configured margin the executable quote is
        // itself the best route.
        let executable = self.near.executable_quote(NearQuoteRequest {
            from: target.from.clone(),
            to: target.to.clone(),
            origin_asset_id: target.origin_asset_id.clone(),
            destination_asset_id: target.output_asset_id.clone(),
            amount: target.amount.clone(),
            recipient: target.recipient.clone(),
            refund_to: target.refund_address.clone(),
            slippage_bps: 100,
            app_fees: app_fees.clone(),
            dry: false,
        });
        // The fee-free reference quote is independent of the executable one, so
        // both go out in parallel.
        let (reference, quote) = if app_fees.is_empty() {
            (None, executable.await.map_err(classify_failure)?)
        } else {
            let reference = self.near.dry_executable_quote(NearQuoteRequest {
                from: target.from.clone(),
                to: target.to.clone(),
                origin_asset_id: target.origin_asset_id.clone(),
                destination_asset_id: target.output_asset_id.clone(),
                amount: target.amount.clone(),
                recipient: target.recipient.clone(),
                refund_to: target.refund_address.clone(),
                slippage_bps: 100,
                app_fees: Vec::new(),
                dry: true,
            });
            let (reference, quote) = futures::join!(reference, executable);
            let quote = quote.map_err(classify_failure)?;
            (
                Some(reference.context("NEAR Intents reference quote failed")?),
                quote,
            )
        };
        if let Some(asset_id) = &target.output_asset_id {
            let request = &quote.raw["quoteRequest"];
            if request["destinationAsset"] != *asset_id
                || target
                    .origin_asset_id
                    .as_ref()
                    .is_some_and(|id| request["originAsset"] != *id)
                || request["recipient"] != target.recipient
                || request["refundTo"] != target.refund_address
            {
                return Err(Error::Unavailable(
                    "Pay3Flow quote did not confirm the requested settlement".into(),
                ));
            }
        }
        let deposit_address = quote
            .deposit_address
            .clone()
            .filter(|address| !address.trim().is_empty())
            .ok_or_else(|| Error::Unavailable("provider returned no deposit address".into()))?;
        let best_output = match target.exact {
            Exact::Input => reference
                .as_ref()
                .map(|quote| quote.output.value.clone())
                .unwrap_or_else(|| quote.output.value.clone()),
            // Exact-output fixes the destination amount; the margin is taken
            // from the input side.
            Exact::Output => quote.output.value.clone(),
        };
        let expires_at = quote_expiry(
            Utc::now() + ChronoDuration::seconds(self.quote_ttl.as_secs() as i64),
            quote.expires_at,
        )?;
        Ok(PreparedQuote {
            provider: "near-intents",
            routing_pilot: false,
            exact: target.exact,
            input: quote.input.clone(),
            output: quote.output.clone(),
            best_output,
            captured_bps: margin_bps as i32,
            app_fee_bps: margin_bps as i32,
            deposit_address,
            refund_address: target.refund_address.clone(),
            provider_quote_id: quote.quote_id.clone(),
            expires_at,
            raw: quote.raw.clone(),
        })
    }

    async fn insert_quote(
        &self,
        client: &impl GenericClient,
        order_id: Uuid,
        prepared: &PreparedQuote,
    ) -> Result<Uuid> {
        let raw = serde_json::to_value(&prepared.raw)?;
        repo::insert_quote(
            client,
            order_id,
            prepared.provider,
            prepared.routing_pilot,
            &prepared.provider_quote_id,
            prepared.exact.as_str(),
            &prepared.input.value,
            &prepared.output.value,
            &prepared.best_output,
            prepared.captured_bps,
            prepared.app_fee_bps,
            &prepared.deposit_address,
            &prepared.refund_address,
            prepared.expires_at,
            &raw,
        )
        .await
    }

    /// Create a quote (and its `quoted` order) for the caller.
    pub async fn create_quote(
        &self,
        user_id: Uuid,
        request: &QuoteRequest,
        idempotency_key: Option<&str>,
    ) -> Result<QuoteView> {
        let merchant_id = self.merchant(user_id).await?;
        let env = Self::env_value(request.env.as_deref())?;
        let target = Self::validated_target(request)?;
        let request_hash = Self::request_hash(request)?;
        let key = idempotency_key
            .map(str::trim)
            .filter(|key| !key.is_empty())
            .map(str::to_string);
        if let Some(key) = &key {
            if let Some(existing) = self
                .existing_quote_order(merchant_id, &env, key, &request_hash)
                .await?
            {
                return Ok(existing);
            }
        }
        let prepared = self.request_b2b_quote(merchant_id, &env, &target).await?;
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        let metadata = json!({
            "request_hash": request_hash,
            "request": request,
        });
        let external_id = request.external_id.as_deref();
        let order_id = repo::insert_quoted_order(
            &tx,
            merchant_id,
            &env,
            external_id,
            &target.from.symbol,
            target.from.location.as_deref(),
            &target.to.symbol,
            target.to.location.as_deref(),
            request.recipient.trim(),
            request.refund_address.trim(),
            &metadata,
            key.as_deref(),
        )
        .await?;
        let Some(order_id) = order_id else {
            tx.rollback().await?;
            drop(client);
            return self
                .existing_quote_order(
                    merchant_id,
                    &env,
                    key.as_deref().ok_or(Error::NotFound)?,
                    &request_hash,
                )
                .await?
                .ok_or(Error::NotFound);
        };
        let quote_id = self.insert_quote(&tx, order_id, &prepared).await?;
        tx.commit().await?;
        self.load_quote(&client, quote_id, merchant_id).await
    }

    async fn existing_quote_order(
        &self,
        merchant_id: Uuid,
        env: &str,
        key: &str,
        request_hash: &str,
    ) -> Result<Option<QuoteView>> {
        let client = self.client().await?;
        let Some((order_id, stored, _status)) =
            repo::order_by_idempotency_key(&client, merchant_id, env, key).await?
        else {
            return Ok(None);
        };
        if stored.as_deref() != Some(request_hash) {
            return Err(Error::Conflict(
                "Idempotency-Key was already used with a different quote request".into(),
            ));
        }
        let Some(quote_id) = repo::latest_quote_for_order(&client, order_id).await? else {
            return Err(Error::Conflict(
                "existing quote request has no quote".into(),
            ));
        };
        Ok(Some(self.load_quote(&client, quote_id, merchant_id).await?))
    }

    /// Accept a quote and move the order to `awaiting_deposit`.
    pub async fn create_transfer(
        &self,
        user_id: Uuid,
        request: &CreateTransferRequest,
        idempotency_key: &str,
    ) -> Result<TransferView> {
        let merchant_id = self.merchant(user_id).await?;
        let key = idempotency_key.trim();
        if key.is_empty() || key.len() > 128 {
            return Err(Error::Invalid(
                "Idempotency-Key header is required (max 128 chars)".into(),
            ));
        }
        let client = self.client().await?;
        let Some((order_id, status, env, accepted_quote, _transfer_key, expires_at)) =
            repo::quote_owned_by_merchant(&client, request.quote_id, merchant_id).await?
        else {
            return Err(Error::NotFound);
        };
        self.require_production_checkout(&client, merchant_id, &env)
            .await?;
        if let Some(existing_env) = request.env.as_deref() {
            if Self::env_value(Some(existing_env))? != env {
                return Err(Error::Conflict("quote belongs to a different env".into()));
            }
        }
        if accepted_quote == Some(request.quote_id) {
            return self.load_transfer(merchant_id, order_id).await;
        }
        if status != "quoted" {
            return Err(Error::Conflict(format!(
                "transfer is `{status}` and can no longer accept a quote"
            )));
        }
        if expires_at <= Utc::now() {
            return Err(Error::Conflict("quote has expired".into()));
        }
        if let Some((existing_order, accepted)) =
            repo::order_by_transfer_key(&client, merchant_id, &env, key).await?
        {
            if accepted == Some(request.quote_id) {
                return self.load_transfer(merchant_id, existing_order).await;
            }
            return Err(Error::Conflict(
                "Idempotency-Key was already used for a different transfer".into(),
            ));
        }
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        let updated = repo::accept_quote(
            &tx,
            order_id,
            request.quote_id,
            key,
            request.external_id.as_deref(),
            merchant_id,
        )
        .await?;
        if updated == 0 {
            return Err(Error::Conflict(
                "transfer status changed concurrently".into(),
            ));
        }
        for kind in ["order.quoted", "order.awaiting_deposit"] {
            let body = self.transfer_body(&tx, merchant_id, order_id).await?;
            webhook::queue_event(&tx, order_id, kind, &body).await?;
        }
        tx.commit().await?;
        self.load_transfer(merchant_id, order_id).await
    }

    pub async fn cancel_transfer(&self, user_id: Uuid, order_id: Uuid) -> Result<TransferView> {
        let merchant_id = self.merchant(user_id).await?;
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        let updated = repo::cancel_transfer(&tx, order_id, merchant_id).await?;
        if updated == 0 {
            let exists = repo::order_status(&tx, order_id, merchant_id).await?;
            return match exists {
                Some(status) => Err(Error::Conflict(format!(
                    "transfer is `{status}` and cannot be cancelled"
                ))),
                None => Err(Error::NotFound),
            };
        }
        let body = self.transfer_body(&tx, merchant_id, order_id).await?;
        webhook::queue_event(&tx, order_id, "order.cancelled", &body).await?;
        tx.commit().await?;
        self.load_transfer(merchant_id, order_id).await
    }

    pub async fn transfer(&self, user_id: Uuid, order_id: Uuid) -> Result<TransferView> {
        let merchant_id = self.merchant(user_id).await?;
        self.load_transfer(merchant_id, order_id).await
    }

    pub async fn transfers(&self, user_id: Uuid, limit: i64) -> Result<Vec<TransferView>> {
        let merchant_id = self.merchant(user_id).await?;
        let client = self.client().await?;
        let limit = limit.clamp(1, 100);
        let orders = repo::merchant_order_ids(&client, merchant_id, limit).await?;
        let mut transfers = Vec::with_capacity(orders.len());
        for order_id in orders {
            transfers.push(self.load_transfer(merchant_id, order_id).await?);
        }
        Ok(transfers)
    }

    pub async fn load_transfer(&self, merchant_id: Uuid, order_id: Uuid) -> Result<TransferView> {
        let client = self.client().await?;
        let row = repo::order_for_merchant(&client, order_id, merchant_id)
            .await?
            .ok_or(Error::NotFound)?;
        let quote_id: Option<Uuid> = row.get(12);
        let quote = match quote_id {
            Some(quote_id) => Some(self.load_quote(&client, quote_id, merchant_id).await?),
            None => None,
        };
        let events = repo::order_events(&client, order_id)
            .await?
            .into_iter()
            .map(|(id, kind, body, created_at)| TransferEventView {
                id,
                kind,
                body,
                created_at,
            })
            .collect();
        Ok(TransferView {
            id: row.get(0),
            merchant_id: row.get(1),
            env: row.get(2),
            kind: row.get(3),
            external_id: row.get(4),
            status: row.get(5),
            input_asset: row.get(6),
            input_network: row.get(7),
            output_asset: row.get(8),
            output_network: row.get(9),
            recipient: row.get(10),
            refund_address: row.get(11),
            quote,
            confirmed_platform_fee: Option::zip(row.get(15), row.get(16))
                .map(|(asset, amount)| AssetAmount { asset, amount }),
            events,
            created_at: row.get(13),
            updated_at: row.get(14),
        })
    }

    async fn transfer_body(
        &self,
        client: &impl GenericClient,
        merchant_id: Uuid,
        order_id: Uuid,
    ) -> Result<Value> {
        let row = repo::order_body(client, order_id, merchant_id)
            .await?
            .ok_or(Error::NotFound)?;
        let quote_id = repo::order_accepted_quote(client, order_id).await?;
        let quote = match quote_id {
            Some(quote_id) => Some(self.load_quote(client, quote_id, merchant_id).await?),
            None => None,
        };
        Ok(json!({
            "id": row.get::<_, Uuid>(0),
            "env": row.get::<_, String>(1),
            "kind": row.get::<_, String>(2),
            "external_id": row.get::<_, Option<String>>(3),
            "status": row.get::<_, String>(4),
            "input_asset": row.get::<_, String>(5),
            "input_network": row.get::<_, String>(6),
            "output_asset": row.get::<_, String>(7),
            "output_network": row.get::<_, String>(8),
            "recipient": row.get::<_, String>(9),
            "refund_address": row.get::<_, Option<String>>(10),
            "quote": quote,
            "updated_at": row.get::<_, DateTime<Utc>>(11),
        }))
    }

    async fn load_quote(
        &self,
        client: &impl GenericClient,
        quote_id: Uuid,
        merchant_id: Uuid,
    ) -> Result<QuoteView> {
        let row = repo::quote_for_merchant(client, quote_id, merchant_id)
            .await?
            .ok_or(Error::NotFound)?;
        let raw: Value = row.get(13);
        Ok(QuoteView {
            quote_id: row.get(0),
            order_id: row.get(1),
            provider: row.get(2),
            pilot_environment: row.get(21),
            status: row.get(14),
            exact: row.get(3),
            input_amount: row.get(4),
            output_amount: row.get(5),
            best_output: row.get(6),
            captured_bps: row.get(7),
            app_fee_bps: row.get(8),
            deposit_address: row.get(9),
            refund_address: row.get(10),
            deposit_memo: deposit_memo(&raw),
            expires_at: row.get(11),
            created_at: row.get(12),
            input_asset: row.get(15),
            input_network: row.get(16),
            output_asset: row.get(17),
            output_network: row.get(18),
            recipient: row.get(19),
            output_asset_id: row.get(20),
        })
    }

    /// `POST /api/v1/payments`: quote plus a hosted page token. The order is
    /// accepted immediately, so the payer can fund it from the page.
    pub async fn create_checkout(
        &self,
        user_id: Uuid,
        request: &CreateCheckoutRequest,
        idempotency_key: Option<&str>,
    ) -> Result<CheckoutView> {
        let merchant_id = self.merchant(user_id).await?;
        self.create_merchant_checkout(merchant_id, None, request, idempotency_key)
            .await
    }

    pub(crate) async fn create_key_checkout(
        &self,
        key: &keys::AuthenticatedKey,
        request: &CreateCheckoutRequest,
        idempotency_key: Option<&str>,
    ) -> Result<CheckoutView> {
        let mut request = request.clone();
        if let Some(env) = request.quote.env.as_deref() {
            if Self::env_value(Some(env))? != key.env.as_str() {
                return Err(Error::Invalid(
                    "Checkout environment must match the token".into(),
                ));
            }
        }
        request.quote.env = Some(key.env.as_str().into());
        self.create_merchant_checkout(key.merchant_id, Some(key), &request, idempotency_key)
            .await
    }

    async fn create_merchant_checkout(
        &self,
        merchant_id: Uuid,
        api_key: Option<&keys::AuthenticatedKey>,
        request: &CreateCheckoutRequest,
        idempotency_key: Option<&str>,
    ) -> Result<CheckoutView> {
        if let Some(url) = request.success_url.as_deref() {
            validate_http_url(url)?;
        }
        let env = Self::env_value(request.quote.env.as_deref())?;
        let target = Self::validated_target(&request.quote)?;
        let request_hash = Self::request_hash(&request.quote)?;
        let key = idempotency_key
            .map(str::trim)
            .filter(|key| !key.is_empty())
            .map(|value| match api_key {
                Some(key) => format!("project:{}:{value}", key.project_id),
                None => value.into(),
            });
        if let Some(key) = &key {
            if let Some(existing) = self
                .existing_checkout(
                    merchant_id,
                    &env,
                    key,
                    &request_hash,
                    api_key.map(|key| key.project_id),
                )
                .await?
            {
                return Ok(existing);
            }
        }
        let prepared = self.request_b2b_quote(merchant_id, &env, &target).await?;
        let mut client = self.client().await?;
        let metadata = json!({
            "request_hash": request_hash,
            "request": request.quote,
            "success_url": request.success_url,
        });
        let tx = client.transaction().await?;
        let order_id = repo::insert_checkout_order(
            &tx,
            merchant_id,
            &env,
            request.quote.external_id.as_deref(),
            &target.from.symbol,
            target.from.location.as_deref(),
            &target.to.symbol,
            target.to.location.as_deref(),
            request.quote.recipient.trim(),
            request.quote.refund_address.trim(),
            &metadata,
            key.as_deref(),
            api_key.map(|key| key.project_id),
            api_key.map(|key| key.id),
        )
        .await?;
        let Some(order_id) = order_id else {
            tx.rollback().await?;
            drop(client);
            return self
                .existing_checkout(
                    merchant_id,
                    &env,
                    key.as_deref().ok_or(Error::NotFound)?,
                    &request_hash,
                    api_key.map(|key| key.project_id),
                )
                .await?
                .ok_or(Error::NotFound);
        };
        let quote_id = self.insert_quote(&tx, order_id, &prepared).await?;
        repo::set_accepted_quote(&tx, order_id, quote_id).await?;
        let token = random_token();
        repo::insert_checkout_session(
            &tx,
            &token,
            order_id,
            request.success_url.as_ref(),
            prepared.expires_at,
        )
        .await?;
        for kind in ["order.quoted", "order.awaiting_deposit"] {
            let body = self.transfer_body(&tx, merchant_id, order_id).await?;
            webhook::queue_event(&tx, order_id, kind, &body).await?;
        }
        tx.commit().await?;
        let quote = self.load_quote(&client, quote_id, merchant_id).await?;
        Ok(CheckoutView {
            order_id,
            url: format!("{}/pay/{token}", self.public_origin),
            token,
            status: "awaiting_deposit".into(),
            success_url: request.success_url.clone(),
            quote,
        })
    }

    async fn existing_checkout(
        &self,
        merchant_id: Uuid,
        env: &str,
        key: &str,
        request_hash: &str,
        project_id: Option<Uuid>,
    ) -> Result<Option<CheckoutView>> {
        let client = self.client().await?;
        let Some((order_id, stored, stored_status)) =
            repo::order_by_idempotency_key(&client, merchant_id, env, key).await?
        else {
            return Ok(None);
        };
        if let Some(project_id) = project_id {
            if !repo::project_checkout_exists(&client, order_id, merchant_id, project_id, env)
                .await?
            {
                return Err(Error::Conflict("Idempotency-Key is already in use".into()));
            }
        }
        if stored.as_deref() != Some(request_hash) {
            return Err(Error::Conflict(
                "Idempotency-Key was already used with a different checkout".into(),
            ));
        }
        let (token, stored_success_url) = repo::latest_checkout_session(&client, order_id)
            .await
            .map_err(|_| Error::Conflict("existing checkout has no page token".into()))?
            .ok_or_else(|| Error::Conflict("existing checkout has no page token".into()))?;
        let quote = self
            .load_quote(
                &client,
                repo::order_accepted_quote(&client, order_id)
                    .await?
                    .ok_or_else(|| {
                        Error::Internal(anyhow::anyhow!("checkout order has no accepted quote"))
                    })?,
                merchant_id,
            )
            .await?;
        Ok(Some(CheckoutView {
            order_id,
            url: format!("{}/pay/{token}", self.public_origin),
            token,
            status: stored_status,
            success_url: stored_success_url,
            quote,
        }))
    }

    pub(crate) async fn key_transfer(
        &self,
        key: &keys::AuthenticatedKey,
        order_id: Uuid,
    ) -> Result<TransferView> {
        let client = self.client().await?;
        if !repo::project_checkout_exists(
            &client,
            order_id,
            key.merchant_id,
            key.project_id,
            key.env.as_str(),
        )
        .await?
        {
            return Err(Error::NotFound);
        }
        drop(client);
        self.load_transfer(key.merchant_id, order_id).await
    }

    pub(crate) async fn key_transfers(
        &self,
        key: &keys::AuthenticatedKey,
        limit: i64,
    ) -> Result<Vec<TransferView>> {
        let client = self.client().await?;
        let ids = repo::project_checkout_ids(
            &client,
            key.merchant_id,
            key.project_id,
            key.env.as_str(),
            limit.clamp(1, 100),
        )
        .await?;
        drop(client);
        let mut views = Vec::with_capacity(ids.len());
        for id in ids {
            views.push(self.load_transfer(key.merchant_id, id).await?);
        }
        Ok(views)
    }

    async fn checkout_session(&self, token: &str) -> Result<(Uuid, Option<String>)> {
        let client = self.client().await?;
        repo::checkout_session(&client, token)
            .await?
            .ok_or(Error::NotFound)
    }

    async fn checkout_merchant(&self, order_id: Uuid) -> Result<Uuid> {
        let client = self.client().await?;
        repo::order_merchant(&client, order_id)
            .await?
            .ok_or(Error::NotFound)
    }

    pub async fn checkout(&self, token: &str) -> Result<CheckoutStatusView> {
        let (order_id, success_url) = self.checkout_session(token).await?;
        let merchant_id = self.checkout_merchant(order_id).await?;
        let view = self.load_transfer(merchant_id, order_id).await?;
        let quote = view
            .quote
            .ok_or_else(|| Error::Unavailable("checkout has no quote".into()))?;
        Ok(CheckoutStatusView {
            order_id,
            status: view.status,
            success_url,
            quote,
        })
    }

    /// Re-quote an expired checkout page with a new deposit address.
    pub async fn requote_checkout(&self, token: &str) -> Result<CheckoutStatusView> {
        let (order_id, success_url) = self.checkout_session(token).await?;
        let merchant_id = self.checkout_merchant(order_id).await?;
        let mut client = self.client().await?;
        let order = repo::order_for_requote(&client, order_id, merchant_id)
            .await?
            .ok_or(Error::NotFound)?;
        let status: String = order.get(0);
        let issued_address = order.get::<_, Option<Uuid>>(8).is_some();
        if !checkout_can_requote(&status, issued_address) {
            return Err(Error::Conflict(format!(
                "checkout is `{status}` or already has an issued deposit address; ask the merchant for a new checkout"
            )));
        }
        let (exact, input_value, output_value) =
            repo::latest_quote_sides(&client, order_id).await?;
        let (input_amount, output_amount) = if exact == "input" {
            (Some(input_value), None)
        } else {
            (None, Some(output_value))
        };
        let env: String = order.get("env");
        let request = QuoteRequest {
            input: model::QuoteSide {
                asset: order.get(1),
                network: order.get(2),
                amount: input_amount,
                asset_id: None,
            },
            output: model::QuoteSide {
                asset: order.get(3),
                network: order.get(4),
                amount: output_amount,
                asset_id: order.get(9),
            },
            recipient: order.get(5),
            refund_address: {
                let address: Option<String> = order.get(6);
                address.unwrap_or_default()
            },
            env: Some(env.clone()),
            external_id: order.get(7),
            metadata: None,
        };
        let target = Self::validated_target(&request)?;
        let prepared = self.request_b2b_quote(merchant_id, &env, &target).await?;
        let tx = client.transaction().await?;
        let quote_id = self.insert_quote(&tx, order_id, &prepared).await?;
        let updated = repo::reopen_checkout_order(&tx, order_id, quote_id, &status).await?;
        if updated == 0 {
            return Err(Error::Conflict(
                "checkout changed while being re-quoted".into(),
            ));
        }
        repo::refresh_checkout_session(&tx, token, prepared.expires_at).await?;
        for kind in ["order.quoted", "order.awaiting_deposit"] {
            let body = self.transfer_body(&tx, merchant_id, order_id).await?;
            webhook::queue_event(&tx, order_id, kind, &body).await?;
        }
        tx.commit().await?;
        let quote = self.load_quote(&client, quote_id, merchant_id).await?;
        Ok(CheckoutStatusView {
            order_id,
            status: "awaiting_deposit".into(),
            success_url,
            quote,
        })
    }

    pub async fn analytics(&self, user_id: Uuid) -> Result<AnalyticsView> {
        let merchant_id = self.merchant(user_id).await?;
        let client = self.client().await?;
        let (orders, paid_orders, margin_bps) =
            repo::analytics_totals(&client, merchant_id).await?;
        let average_ticket = repo::analytics_average_ticket(&client, merchant_id)
            .await?
            .into_iter()
            .map(|(asset, amount)| AssetAmount { asset, amount })
            .collect();
        let volume = repo::analytics_volume(&client, merchant_id)
            .await?
            .into_iter()
            .map(|(asset, amount)| AssetAmount { asset, amount })
            .collect();
        let captured = repo::analytics_captured(&client, merchant_id)
            .await?
            .into_iter()
            .map(|(asset, amount)| AssetAmount { asset, amount })
            .collect();
        let failure_reasons = repo::analytics_failure_reasons(&client, merchant_id)
            .await?
            .into_iter()
            .map(|(reason, orders)| FailureReason { reason, orders })
            .collect();
        Ok(AnalyticsView {
            orders,
            paid_orders,
            conversion: if orders == 0 {
                0.0
            } else {
                paid_orders as f64 / orders as f64
            },
            average_ticket,
            volume,
            captured,
            margin_bps,
            failure_reasons,
        })
    }

    /// Shared by the worker: load everything needed to poll an accepted order.
    async fn accepted_orders(&self) -> Result<Vec<AcceptedOrder>> {
        let client = self.client().await?;
        Ok(repo::accepted_orders(&client)
            .await?
            .into_iter()
            .map(
                |(
                    order_id,
                    merchant_id,
                    status,
                    input_network,
                    output_network,
                    quote_id,
                    input_amount,
                    output_amount,
                    captured_bps,
                    deposit_address,
                    expires_at,
                    deposit_memo,
                    settlement_quote,
                    provider,
                    routing_pilot,
                )| AcceptedOrder {
                    order_id,
                    merchant_id,
                    status,
                    input_network,
                    output_network,
                    quote_id,
                    input_amount,
                    output_amount,
                    captured_bps,
                    deposit_address,
                    expires_at,
                    deposit_memo,
                    settlement_quote,
                    provider,
                    routing_pilot,
                },
            )
            .collect())
    }

    async fn expire_unaccepted(&self) -> Result<()> {
        let client = self.client().await?;
        repo::expire_unaccepted(&client).await
    }
}

struct AcceptedOrder {
    order_id: Uuid,
    merchant_id: Uuid,
    status: String,
    input_network: String,
    output_network: String,
    quote_id: Uuid,
    input_amount: String,
    output_amount: String,
    captured_bps: i32,
    deposit_address: String,
    expires_at: DateTime<Utc>,
    deposit_memo: Option<String>,
    settlement_quote: Option<Value>,
    provider: String,
    routing_pilot: bool,
}

fn validate_http_url(url: &str) -> Result<()> {
    if url.len() > 2048 {
        return Err(Error::Invalid("success_url is too long".into()));
    }
    let parsed = reqwest::Url::parse(url)
        .map_err(|_| Error::Invalid("success_url must be an absolute URL".into()))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(Error::Invalid("success_url must use http or https".into()));
    }
    Ok(())
}

pub(crate) fn deposit_memo(raw: &Value) -> Option<String> {
    raw.get("quote")
        .and_then(|quote| quote.get("depositMemo"))
        .or_else(|| raw.get("depositMemo"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn random_token() -> String {
    let mut bytes = [0u8; MAX_WEBHOOK_SECRET_BYTES];
    OsRng.fill_bytes(&mut bytes);
    to_hex(&bytes)
}

fn to_hex(bytes: &[u8]) -> String {
    crate::core::hex::to_hex(bytes)
}

/// Exact `value * bps / 10000` on a decimal string, using an 18-decimal fixed
/// point representation. Money never touches `f64`.
fn bps_amount(value: &str, bps: i32) -> Option<String> {
    let scaled = parse_scaled(value)?;
    let scaled = scaled.checked_mul(u128::try_from(bps.max(0)).ok()?)? / 10_000;
    format_scaled(scaled)
}

fn parse_scaled(value: &str) -> Option<u128> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
        || fraction.len() > 18
    {
        return None;
    }
    let whole: u128 = whole.parse().ok()?;
    let fraction: u128 = if fraction.is_empty() {
        0
    } else {
        format!("{fraction:0<18}").parse().ok()?
    };
    whole.checked_mul(10u128.pow(18))?.checked_add(fraction)
}

fn format_scaled(value: u128) -> Option<String> {
    let whole = value / 10u128.pow(18);
    let fraction = value % 10u128.pow(18);
    if fraction == 0 {
        return Some(whole.to_string());
    }
    let fraction = format!("{fraction:018}");
    let fraction = fraction.trim_end_matches('0');
    Some(format!("{whole}.{fraction}"))
}

fn decimal_greater(left: &str, right: &str) -> bool {
    match (parse_scaled(left), parse_scaled(right)) {
        (Some(left), Some(right)) => left > right,
        _ => false,
    }
}

fn checkout_can_requote(status: &str, issued_address: bool) -> bool {
    !issued_address && matches!(status, "quoted" | "expired")
}

fn quote_expiry(local: DateTime<Utc>, provider: Option<DateTime<Utc>>) -> Result<DateTime<Utc>> {
    let deadline =
        provider.ok_or_else(|| Error::Unavailable("provider quote has no expiry".into()))?;
    let expiry = local.min(deadline);
    if expiry <= Utc::now() {
        return Err(Error::Unavailable("provider quote has expired".into()));
    }
    Ok(expiry)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receiving_checkout_can_retry_a_declined_route_but_preserves_ambiguous_failures() {
        let failure = |status| NearQuoteHttpError {
            status,
            detail: "fixture".into(),
        };
        assert!(matches!(
            executable_quote_error(failure(reqwest::StatusCode::BAD_REQUEST).into(), true),
            Error::RouteUnavailable
        ));
        assert!(matches!(
            executable_quote_error(
                failure(reqwest::StatusCode::SERVICE_UNAVAILABLE).into(),
                true
            ),
            Error::Internal(_)
        ));
        assert!(matches!(
            executable_quote_error(failure(reqwest::StatusCode::BAD_REQUEST).into(), false),
            Error::Internal(_)
        ));
    }

    #[test]
    fn release_regression_cancelled_checkout_stays_cancelled() {
        assert!(!checkout_can_requote("cancelled", false));
        assert!(!checkout_can_requote("failed", false));
        assert!(checkout_can_requote("expired", false));
        assert!(!checkout_can_requote("expired", true));
        assert!(!checkout_can_requote("quoted", true));
    }

    #[test]
    fn release_regression_missing_and_expired_deadlines_are_refused() {
        let local = Utc::now() + ChronoDuration::minutes(15);
        assert!(quote_expiry(local, None).is_err());
        assert!(quote_expiry(local, Some(Utc::now() - ChronoDuration::seconds(1))).is_err());
        let provider = Utc::now() + ChronoDuration::minutes(5);
        assert_eq!(quote_expiry(local, Some(provider)).unwrap(), provider);
    }

    #[test]
    fn margin_capture_uses_exact_decimal_arithmetic() {
        assert_eq!(bps_amount("1000", 50).as_deref(), Some("5"));
        assert_eq!(bps_amount("1000.00", 50).as_deref(), Some("5"));
        assert_eq!(bps_amount("0.000001", 50).as_deref(), Some("0.000000005"));
        assert_eq!(bps_amount("99.5", 70).as_deref(), Some("0.6965"));
        assert_eq!(bps_amount("-1", 50), None);
    }

    #[test]
    fn decimal_comparison_ignores_formatting() {
        assert!(decimal_greater("100.10", "100.1") == false);
        assert!(decimal_greater("100.11", "100.1"));
        assert!(!decimal_greater("99.9", "100"));
    }

    #[test]
    fn exact_side_validation_rejects_two_amounts() {
        let request = QuoteRequest {
            input: model::QuoteSide {
                asset: "USDT".into(),
                network: "ethereum".into(),
                amount: Some("10".into()),
                asset_id: None,
            },
            output: model::QuoteSide {
                asset: "USDT".into(),
                network: "tron".into(),
                amount: Some("10".into()),
                asset_id: None,
            },
            recipient: "T9yD14Nj9j7xAB4dbGeiX9h8unkKHxuWwb".into(),
            refund_address: "0x8ba1f109551bD432803012645Ac136ddd64DBA72".into(),
            env: None,
            external_id: None,
            metadata: None,
        };
        assert!(matches!(
            Service::validated_target(&request),
            Err(Error::Invalid(_))
        ));
    }

    #[test]
    fn quote_ttl_is_capped_at_one_hour() {
        let service = test_service(Duration::from_secs(3 * 60 * 60));
        assert_eq!(service.quote_ttl(), Duration::from_secs(3600));
    }

    #[test]
    fn missing_fee_recipient_means_zero_margin() {
        let mut service = test_service(Duration::from_secs(900));
        service.fee_recipient = None;
        assert_eq!(service.margin_bps(), 0);
    }

    fn test_service(ttl: Duration) -> Service {
        Service::new(
            test_pool(),
            NearIntentsProvider::new("https://example.test", None).unwrap(),
            "test",
            Some("fees.near".into()),
            50,
            70,
            ttl,
            "https://pay3flow.test".into(),
        )
        .with_enabled(true)
    }

    fn test_pool() -> DbPool {
        crate::db::build_pool_for_tests()
    }
}
