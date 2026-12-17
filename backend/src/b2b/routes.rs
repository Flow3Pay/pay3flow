//! Bounded TRON → TON route comparison. Preview snapshots contain prices only.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::{bail, Context};
use chrono::{DateTime, Utc};
use serde::Serialize;
use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::route_engine::{
    atomic_to_decimal, decimal_to_atomic, Amount, AppFee, Asset, NearQuoteRequest,
};

use super::{
    relay::{self, Relay},
    Error, Exact, PreparedQuote, QuoteTarget, Result, Service,
};

const NEAR: &str = "near-intents";
const CACHE_TTL: Duration = Duration::from_secs(5);
const MAX_SNAPSHOTS: usize = 128;
const MAX_IN_FLIGHT: usize = 4;
const REFERENCE_TRON: &str = "TD5gsCwxykWsLN9aPrq2TAfNjByuZKYp4E";
const REFERENCE_TON: &str = "EQAWzEKcdnykvXfUNouqdS62tvrp32bCxuKS6eQrS6ISgcLo";
const REFERENCE_BASE: &str = "0x0000000000000000000000000000000000000001";

#[derive(Clone)]
pub(super) struct Pilot {
    pub merchant: Uuid,
    pub env: String,
    pub execution_enabled: bool,
    base_cost: Option<u128>,
    cache: Arc<Mutex<HashMap<(Exact, String), Snapshot>>>,
    in_flight: Arc<Semaphore>,
}

impl Pilot {
    pub fn new(
        merchant: Uuid,
        env: String,
        execution_enabled: bool,
        base_cost: Option<String>,
    ) -> anyhow::Result<Self> {
        if !matches!(env.as_str(), "test" | "live") {
            bail!("B2B route pilot environment must be test or live");
        }
        let base_cost = base_cost
            .map(|cost| {
                let units = decimal_to_atomic(&cost, Some(6))?.parse::<u128>()?;
                anyhow::ensure!(
                    units > 0,
                    "Base transfer cost must be positive when configured"
                );
                Ok::<_, anyhow::Error>(units)
            })
            .transpose()?;
        Ok(Self {
            merchant,
            env,
            execution_enabled,
            base_cost,
            cache: Arc::default(),
            in_flight: Arc::new(Semaphore::new(MAX_IN_FLIGHT)),
        })
    }

    pub fn supports(&self, merchant: Uuid, env: &str, target: &QuoteTarget) -> bool {
        self.merchant == merchant
            && self.env == env
            && target.from.symbol == "USDT"
            && target.from.location.as_deref() == Some("tron")
            && target.to.symbol == "GRAM"
            && target.to.location.as_deref() == Some("ton")
            && target
                .output_asset_id
                .as_deref()
                .is_none_or(|id| relay::token(&target.to).is_some_and(|token| id == token.near_id))
    }
}

enum Snapshot {
    Pending,
    Ready {
        expires: Instant,
        routes: Vec<Candidate>,
    },
}

#[derive(Clone, Debug, Serialize)]
pub struct Candidate {
    pub providers: Vec<&'static str>,
    pub input_amount: String,
    pub output_amount: String,
    pub intermediate_asset: Option<&'static str>,
    pub can_checkout: bool,
    pub missing_costs: Vec<&'static str>,
    pub expires_at: Option<DateTime<Utc>>,
}

#[derive(Serialize)]
pub struct Preview {
    pub pending: bool,
    pub routes: Vec<Candidate>,
}

#[derive(Clone, Copy)]
enum Provider {
    Near,
    Relay,
}

impl Provider {
    fn name(self) -> &'static str {
        match self {
            Self::Near => NEAR,
            Self::Relay => relay::PROVIDER,
        }
    }
}

struct Price {
    input: Amount,
    output: Amount,
    expiry: Option<DateTime<Utc>>,
}

impl Service {
    fn pilot_for(&self, merchant: Uuid, env: &str, target: &QuoteTarget) -> Option<&Pilot> {
        self.pilot
            .as_ref()
            .filter(|pilot| pilot.supports(merchant, env, target))
    }

    pub(super) async fn request_b2b_quote(
        &self,
        merchant: Uuid,
        env: &str,
        target: &QuoteTarget,
    ) -> Result<PreparedQuote> {
        if self.project_key_environment() == super::keys::KeyEnv::Live {
            self.require_production_checkout(&self.client().await?, merchant, env)
                .await?;
        }
        if self.tidepool_checkout && env == "test" {
            if let Some(origin) = super::testnet::tidepool_origin(target) {
                let mut target = target.clone();
                target.origin_asset_id = Some(origin.into());
                return self.request_provider_quote(&target).await;
            }
        }
        match self.pilot_for(merchant, env, target) {
            Some(pilot) => self.request_pilot_quote(pilot, target).await,
            None => self.request_provider_quote(target).await,
        }
    }

    pub(crate) fn pilot_environment(&self, merchant: Uuid) -> Result<&str> {
        self.pilot
            .as_ref()
            .filter(|pilot| pilot.merchant == merchant)
            .map(|pilot| pilot.env.as_str())
            .ok_or(Error::RouteUnavailable)
    }

    pub(crate) fn bind_pilot_environment(
        &self,
        merchant: Uuid,
        request: &mut super::QuoteRequest,
    ) -> Result<&str> {
        let env = self.pilot_environment(merchant)?;
        if let Some(requested) = request.env.as_deref() {
            if Self::env_value(Some(requested))? != env {
                return Err(Error::Invalid(
                    "Environment does not match the route pilot".into(),
                ));
            }
        }
        request.env = Some(env.into());
        Ok(env)
    }

    pub(crate) async fn create_pilot_checkout(
        &self,
        merchant: Uuid,
        request: &super::CreateCheckoutRequest,
        key: &str,
    ) -> Result<super::CheckoutView> {
        let mut request = request.clone();
        let env = self.bind_pilot_environment(merchant, &mut request.quote)?;
        let target = Self::validated_target(&request.quote)?;
        self.pilot_for(merchant, env, &target)
            .ok_or(Error::RouteUnavailable)?;
        let key = format!("route-pilot:{key}");
        self.create_merchant_checkout(merchant, None, &request, Some(&key))
            .await
    }

    pub(crate) fn preview_routes(
        &self,
        merchant: Uuid,
        request: &super::QuoteRequest,
    ) -> Result<Preview> {
        let env = Self::env_value(request.env.as_deref())?;
        let target = Self::validated_target(request)?;
        let pilot = self
            .pilot_for(merchant, &env, &target)
            .ok_or(Error::RouteUnavailable)?;
        target.validate_pilot()?;
        let token = relay::token(&target.amount.asset).ok_or(Error::RouteUnavailable)?;
        let units = decimal_to_atomic(&target.amount.value, Some(token.decimals))
            .map_err(|error| Error::Invalid(error.to_string()))?;
        let key = (target.exact, units);
        let mut cache = pilot
            .cache
            .lock()
            .map_err(|_| Error::Unavailable("route preview unavailable".into()))?;
        cache.retain(|_, entry| match entry {
            Snapshot::Pending => true,
            Snapshot::Ready { expires, .. } => *expires > Instant::now(),
        });
        if let Some(Snapshot::Ready { routes, .. }) = cache.get(&key) {
            return Ok(Preview {
                pending: false,
                routes: routes.clone(),
            });
        }
        if !cache.contains_key(&key) && cache.len() < MAX_SNAPSHOTS {
            if let Ok(permit) = pilot.in_flight.clone().try_acquire_owned() {
                cache.insert(key.clone(), Snapshot::Pending);
                let service = self.clone();
                let pilot = pilot.clone();
                // Only amounts and verified asset identities enter the shared snapshot.
                let reference =
                    reference_target(target.from, target.to, target.amount, target.exact);
                tokio::spawn(async move {
                    let _permit = permit;
                    let mut routes = service.compare_routes(&pilot, &reference).await;
                    let now = Utc::now();
                    routes.retain(|route| route.expires_at.is_none_or(|expires| expires > now));
                    let ttl = routes
                        .iter()
                        .filter_map(|route| route.expires_at)
                        .filter_map(|expires| (expires - now).to_std().ok())
                        .min()
                        .unwrap_or(CACHE_TTL);
                    let expires = Instant::now() + CACHE_TTL.min(ttl);
                    if let Ok(mut cache) = pilot.cache.lock() {
                        cache.insert(key, Snapshot::Ready { expires, routes });
                    }
                });
            }
        }
        Ok(Preview {
            pending: true,
            routes: Vec::new(),
        })
    }

    async fn compare_routes(&self, pilot: &Pilot, target: &QuoteTarget) -> Vec<Candidate> {
        let fee = self.pilot_margin();
        let relay = self.relay.as_ref();
        let (near, relayed, cascade_a, cascade_b) = tokio::join!(
            self.indicative(Provider::Near, target, fee),
            self.indicative(Provider::Relay, target, fee),
            self.cascade(pilot, target, [Provider::Near, Provider::Relay]),
            self.cascade(pilot, target, [Provider::Relay, Provider::Near]),
        );
        let mut routes = Vec::new();
        if let Ok(price) = near {
            let can_checkout =
                pilot.execution_enabled && (fee == 0 || self.fee_recipient().is_some());
            routes.push(direct(Provider::Near, price, can_checkout));
        }
        if let Ok(price) = relayed {
            let can_checkout = pilot.execution_enabled
                && target.exact == Exact::Output
                && relay.is_some_and(|relay| relay.is_executable(fee));
            routes.push(direct(Provider::Relay, price, can_checkout));
        }
        routes.extend([cascade_a, cascade_b].into_iter().flatten());
        routes.sort_by_key(|route| rank(route, target.exact));
        routes
    }

    fn pilot_margin(&self) -> u32 {
        self.margin_bps.min(self.margin_cap_bps)
    }

    async fn indicative(
        &self,
        provider: Provider,
        target: &QuoteTarget,
        bps: u32,
    ) -> anyhow::Result<Price> {
        match provider {
            Provider::Near => {
                let app_fees = self
                    .fee_recipient()
                    .filter(|_| bps > 0)
                    .map(|recipient| {
                        vec![AppFee {
                            recipient: recipient.to_owned(),
                            fee_bps: bps,
                        }]
                    })
                    .unwrap_or_default();
                let quote = self
                    .near
                    .dry_executable_quote(near_request(target, app_fees))
                    .await?;
                anyhow::ensure!(quote.available, "1Click route unavailable");
                Ok(Price {
                    input: quote.input,
                    output: quote.output,
                    expiry: quote.expires_at,
                })
            }
            Provider::Relay => {
                let quote = self
                    .relay
                    .as_ref()
                    .context("Relay is not configured")?
                    .quote(target, bps, true)
                    .await?;
                Ok(Price {
                    input: quote.input,
                    output: quote.output,
                    expiry: quote.expires_at,
                })
            }
        }
    }

    async fn cascade(
        &self,
        pilot: &Pilot,
        target: &QuoteTarget,
        providers: [Provider; 2],
    ) -> anyhow::Result<Candidate> {
        let base = Asset::new("USDC", Some("base"))?;
        let [first, second] = providers;
        let fee = self.pilot_margin();
        let (entry, exit) = match target.exact {
            Exact::Input => {
                let entry = self
                    .indicative(
                        first,
                        &reference_target(
                            target.from.clone(),
                            base.clone(),
                            target.amount.clone(),
                            Exact::Input,
                        ),
                        fee,
                    )
                    .await?;
                let units = intermediate_units(&entry.output)?;
                let exit_amount = units
                    .checked_sub(pilot.base_cost.unwrap_or(0))
                    .filter(|units| *units > 0)
                    .context("Base transfer cost exceeds intermediate value")?;
                let exit = self
                    .indicative(
                        second,
                        &reference_target(
                            base.clone(),
                            target.to.clone(),
                            Amount::new(atomic_to_decimal(&exit_amount.to_string(), 6)?, base)?,
                            Exact::Input,
                        ),
                        0,
                    )
                    .await?;
                anyhow::ensure!(
                    intermediate_units(&exit.input)? == exit_amount,
                    "intermediate input mismatch"
                );
                (entry, exit)
            }
            Exact::Output => {
                let exit = self
                    .indicative(
                        second,
                        &reference_target(
                            base.clone(),
                            target.to.clone(),
                            target.amount.clone(),
                            Exact::Output,
                        ),
                        0,
                    )
                    .await?;
                let required = intermediate_units(&exit.input)?
                    .checked_add(pilot.base_cost.unwrap_or(0))
                    .context("intermediate amount exceeds limit")?;
                let entry = self
                    .indicative(
                        first,
                        &reference_target(
                            target.from.clone(),
                            base.clone(),
                            Amount::new(atomic_to_decimal(&required.to_string(), 6)?, base)?,
                            Exact::Output,
                        ),
                        fee,
                    )
                    .await?;
                anyhow::ensure!(
                    intermediate_units(&entry.output)? == required,
                    "intermediate output mismatch"
                );
                (entry, exit)
            }
        };
        Ok(Candidate {
            providers: providers.into_iter().map(Provider::name).collect(),
            input_amount: entry.input.value,
            output_amount: exit.output.value,
            intermediate_asset: Some("USDC@base"),
            can_checkout: false,
            missing_costs: if pilot.base_cost.is_none() {
                vec!["base_transfer_gas"]
            } else {
                Vec::new()
            },
            expires_at: entry.expiry.into_iter().chain(exit.expiry).min(),
        })
    }

    async fn request_pilot_quote(
        &self,
        pilot: &Pilot,
        target: &QuoteTarget,
    ) -> Result<PreparedQuote> {
        if !pilot.execution_enabled {
            return Err(Error::Unavailable(
                "pilot checkout execution is disabled".into(),
            ));
        }
        target.validate_pilot()?;
        let fee = self.pilot_margin();
        let relay = self
            .relay
            .as_ref()
            .filter(|relay| target.exact == Exact::Output && relay.is_executable(fee));
        let near_eligible = fee == 0 || self.fee_recipient().is_some();
        let (near_quote, relay_quote) = tokio::join!(
            async {
                if !near_eligible {
                    return Err(Error::RouteUnavailable);
                }
                let mut target = target.clone();
                target.origin_asset_id = Some(
                    relay::token(&target.from)
                        .ok_or(Error::RouteUnavailable)?
                        .near_id
                        .into(),
                );
                target.output_asset_id = Some(
                    relay::token(&target.to)
                        .ok_or(Error::RouteUnavailable)?
                        .near_id
                        .into(),
                );
                let mut quote = self.request_provider_quote(&target).await?;
                let fixed = match target.exact {
                    Exact::Input => &quote.input.value,
                    Exact::Output => &quote.output.value,
                };
                if super::parse_scaled(fixed) != super::parse_scaled(&target.amount.value) {
                    return Err(Error::RouteUnavailable);
                }
                quote.routing_pilot = true;
                Ok(quote)
            },
            async {
                let relay = relay.ok_or(Error::RouteUnavailable)?;
                self.request_relay_quote(relay, target, fee).await
            },
        );
        [near_quote, relay_quote]
            .into_iter()
            .filter_map(|quote| match quote {
                Ok(quote) if quote.expires_at > Utc::now() => Some(quote),
                Ok(_) | Err(Error::RouteUnavailable) => None,
                Err(error) => {
                    tracing::warn!(%error, "B2B pilot direct provider unavailable");
                    None
                }
            })
            .min_by_key(|quote| match target.exact {
                Exact::Input => u128::MAX - super::parse_scaled(&quote.output.value).unwrap_or(0),
                Exact::Output => super::parse_scaled(&quote.input.value).unwrap_or(u128::MAX),
            })
            .ok_or(Error::RouteUnavailable)
    }

    async fn request_relay_quote(
        &self,
        relay: &Relay,
        target: &QuoteTarget,
        fee: u32,
    ) -> Result<PreparedQuote> {
        let quote = relay.quote(target, fee, false).await?;
        let (id, address) = relay::strict_deposit(&quote.raw)?;
        let id = id.to_owned();
        let address = address.to_owned();
        let expires_at = super::quote_expiry(
            Utc::now() + chrono::Duration::seconds(self.quote_ttl.as_secs() as i64),
            quote.expires_at,
        )?;
        let raw = serde_json::json!({
            "relay_quote": quote.raw,
            "recipient": target.recipient,
            "refund": target.refund_address,
            "fee_recipient": relay.fee_recipient(),
        });
        Ok(PreparedQuote {
            provider: relay::PROVIDER,
            routing_pilot: true,
            exact: target.exact,
            input: quote.input,
            best_output: quote.output.value.clone(),
            output: quote.output,
            captured_bps: fee as i32,
            app_fee_bps: fee as i32,
            deposit_address: address,
            refund_address: target.refund_address.clone(),
            provider_quote_id: id,
            expires_at,
            raw,
        })
    }
}

impl QuoteTarget {
    fn validate_pilot(&self) -> Result<()> {
        for (network, address) in [("tron", &self.refund_address), ("ton", &self.recipient)] {
            crate::route_execution::validate_otc_wallet_address(network, address)
                .map_err(|_| Error::Invalid(format!("invalid {network} wallet address")))?;
        }
        let token = relay::token(&self.amount.asset).ok_or(Error::RouteUnavailable)?;
        let units = decimal_to_atomic(&self.amount.value, Some(token.decimals))
            .and_then(|value| Ok(value.parse::<u128>()?))
            .map_err(|_| Error::Invalid("amount exceeds supported precision or range".into()))?;
        if units == 0 || super::parse_scaled(&self.amount.value).is_none() {
            return Err(Error::Invalid(
                "amount exceeds supported precision or range".into(),
            ));
        }
        Ok(())
    }
}

fn reference_target(from: Asset, to: Asset, amount: Amount, exact: Exact) -> QuoteTarget {
    QuoteTarget {
        refund_address: if from.location.as_deref() == Some("base") {
            REFERENCE_BASE
        } else {
            REFERENCE_TRON
        }
        .into(),
        recipient: if to.location.as_deref() == Some("base") {
            REFERENCE_BASE
        } else {
            REFERENCE_TON
        }
        .into(),
        origin_asset_id: relay::token(&from).map(|token| token.near_id.into()),
        output_asset_id: relay::token(&to).map(|token| token.near_id.into()),
        from,
        to,
        exact,
        amount,
    }
}

fn near_request(target: &QuoteTarget, app_fees: Vec<AppFee>) -> NearQuoteRequest {
    NearQuoteRequest {
        from: target.from.clone(),
        to: target.to.clone(),
        origin_asset_id: target.origin_asset_id.clone(),
        destination_asset_id: target.output_asset_id.clone(),
        amount: target.amount.clone(),
        recipient: target.recipient.clone(),
        refund_to: target.refund_address.clone(),
        slippage_bps: 100,
        app_fees,
        dry: true,
    }
}

fn intermediate_units(amount: &Amount) -> anyhow::Result<u128> {
    anyhow::ensure!(
        amount.asset.symbol == "USDC" && amount.asset.location.as_deref() == Some("base"),
        "incompatible intermediate asset"
    );
    Ok(decimal_to_atomic(&amount.value, Some(6))?.parse()?)
}

fn direct(provider: Provider, price: Price, can_checkout: bool) -> Candidate {
    Candidate {
        providers: vec![provider.name()],
        input_amount: price.input.value,
        output_amount: price.output.value,
        intermediate_asset: None,
        can_checkout,
        missing_costs: Vec::new(),
        expires_at: price.expiry,
    }
}

fn rank(route: &Candidate, exact: Exact) -> (bool, u128) {
    let metric = match exact {
        Exact::Input => u128::MAX - super::parse_scaled(&route.output_amount).unwrap_or(0),
        Exact::Output => super::parse_scaled(&route.input_amount).unwrap_or(u128::MAX),
    };
    (!route.missing_costs.is_empty(), metric)
}
