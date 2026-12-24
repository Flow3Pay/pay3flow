//! Internal route production for Pay3Flow.
//!
//! This module deliberately has no HTTP search handler.  Pay3Flow builds a
//! bounded graph from provider capabilities, publishes stable route
//! capabilities to fmatch, and keeps live prices and quote expiry private.

use std::collections::{HashMap, HashSet};
use std::fmt::{Display, Formatter};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
#[cfg(test)]
use serde_json::json;
use serde_json::Value;
use tokio::sync::RwLock;
use uuid::Uuid;

pub use crate::compiled_provider_code::cow_swap::CowRouteProvider;
pub use crate::compiled_provider_code::near_intents::NearIntentsProvider;
pub use crate::compiled_provider_code::symbiosis::SymbiosisRouteProvider;

pub(crate) const DEFAULT_INTENTS_URL: &str = "https://1click.chaindefuser.com";
pub(crate) const DEFAULT_SLIPPAGE_BPS: u32 = 100;
pub(crate) const DEFAULT_QUOTE_TTL: Duration = Duration::from_secs(180);
pub(crate) const DEFAULT_QUOTE_WAITING_TIME_MS: u64 = 1_000;

/// A currency/token plus its chain or venue.  A missing location is valid for
/// fiat currencies; crypto assets must be qualified before entering a graph.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Asset {
    pub symbol: String,
    pub location: Option<String>,
}

impl Serialize for Asset {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for Asset {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::parse(&value).map_err(serde::de::Error::custom)
    }
}

impl Asset {
    pub fn new(symbol: impl AsRef<str>, location: Option<&str>) -> Result<Self> {
        let mut symbol = normalize_code(symbol.as_ref(), "asset symbol")?;
        let location = location.map(normalize_location).transpose()?;
        if symbol == "TON" && location.as_deref() == Some("ton") {
            symbol = "GRAM".into();
        }
        Ok(Self { symbol, location })
    }

    pub fn parse(value: &str) -> Result<Self> {
        let mut parts = value.split('@');
        let symbol = parts.next().unwrap_or_default();
        let location = parts.next();
        if parts.next().is_some() {
            bail!("asset must have the form SYMBOL or SYMBOL@LOCATION");
        }
        Self::new(symbol, location)
    }

    pub fn qualified(&self) -> bool {
        self.location.is_some()
    }
}

impl Display for Asset {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match &self.location {
            Some(location) => write!(formatter, "{}@{location}", self.symbol),
            None => formatter.write_str(&self.symbol),
        }
    }
}

/// An amount carried through a route.  Values are kept as decimal strings at
/// the boundary so provider precision is not lost to binary floating point.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Amount {
    pub value: String,
    pub asset: Asset,
}

impl Amount {
    pub fn new(value: impl Into<String>, asset: Asset) -> Result<Self> {
        let value = value.into();
        let value = value.trim();
        let value = value.strip_prefix('+').unwrap_or(value).to_string();
        validate_decimal(&value, false).context("invalid amount")?;
        Ok(Self { value, asset })
    }

    pub fn from_f64(value: f64, asset: Asset) -> Result<Self> {
        if !value.is_finite() || value < 0.0 {
            bail!("amount must be a finite non-negative number");
        }
        Self::new(value.to_string(), asset)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EdgeKind {
    P2pBuy,
    Withdraw,
    Transfer,
    NearIntentSwap,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteEdge {
    pub kind: EdgeKind,
    pub from: Asset,
    pub to: Asset,
    pub provider: String,
    /// A configured fee paid in the edge's origin asset.  Fees are private
    /// execution data and are never copied into a published capability.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fee: Option<Amount>,
}

impl RouteEdge {
    pub fn new(
        kind: EdgeKind,
        from: Asset,
        to: Asset,
        provider: impl Into<String>,
    ) -> Result<Self> {
        if matches!(kind, EdgeKind::P2pBuy) && to.location.is_none() {
            bail!("P2P buy destination must include a venue or network");
        }
        if from == to {
            bail!("route edge cannot be self-referential");
        }
        let provider = provider.into();
        if provider.trim().is_empty() {
            bail!("route edge provider cannot be empty");
        }
        Ok(Self {
            kind,
            from,
            to,
            provider,
            fee: None,
        })
    }

    pub fn with_fee(mut self, fee: Amount) -> Result<Self> {
        if fee.asset != self.from {
            bail!("edge fee must use the edge origin asset");
        }
        self.fee = Some(fee);
        Ok(self)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteCapability {
    pub id: String,
    pub from: Asset,
    pub to: Asset,
    pub provider: String,
    pub path: Vec<Asset>,
    pub capabilities: Vec<String>,
    pub enabled: bool,
}

impl RouteCapability {
    fn from_edges(edges: &[RouteEdge]) -> Result<Self> {
        let first = edges.first().context("route has no edges")?;
        let path = std::iter::once(first.from.clone())
            .chain(edges.iter().map(|edge| edge.to.clone()))
            .collect::<Vec<_>>();
        let id = stable_route_id(&path);
        let mut capabilities = edges
            .iter()
            .flat_map(|edge| match edge.kind {
                EdgeKind::P2pBuy => vec!["p2p"],
                EdgeKind::Withdraw | EdgeKind::Transfer | EdgeKind::NearIntentSwap => {
                    vec!["crosschain"]
                }
            })
            .map(str::to_string)
            .collect::<Vec<_>>();
        capabilities.sort();
        capabilities.dedup();
        Ok(Self {
            id,
            from: first.from.clone(),
            to: edges.last().context("route has no final edge")?.to.clone(),
            provider: "pay3flow".into(),
            path,
            capabilities,
            enabled: true,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RouteDefinition {
    pub capability: RouteCapability,
    pub edges: Vec<RouteEdge>,
}

#[derive(Debug, Clone, Copy)]
pub struct RouteGraphConfig {
    pub max_depth: usize,
}

impl Default for RouteGraphConfig {
    fn default() -> Self {
        Self { max_depth: 4 }
    }
}

/// Build simple paths from a bounded edge set.  The caller supplies only
/// currently executable edges; unsupported tokens and unavailable withdrawals
/// therefore never become advertised capabilities.
#[derive(Debug, Clone, Copy)]
pub struct RouteGraph {
    config: RouteGraphConfig,
}

impl RouteGraph {
    pub fn new(config: RouteGraphConfig) -> Result<Self> {
        if !(1..=8).contains(&config.max_depth) {
            bail!("route max_depth must be between 1 and 8");
        }
        Ok(Self { config })
    }

    pub fn build(&self, edges: &[RouteEdge]) -> Result<Vec<RouteDefinition>> {
        let mut adjacency: HashMap<&Asset, Vec<&RouteEdge>> = HashMap::new();
        for edge in edges {
            adjacency.entry(&edge.from).or_default().push(edge);
        }

        let mut routes = Vec::new();
        let mut seen = HashSet::new();
        for edge in edges {
            let mut path = vec![edge.clone()];
            let mut visited = HashSet::from([edge.from.clone(), edge.to.clone()]);
            collect_paths(
                &adjacency,
                self.config.max_depth,
                &mut path,
                &mut visited,
                &mut routes,
                &mut seen,
            )?;
        }
        routes.sort_by(|left, right| left.capability.id.cmp(&right.capability.id));
        Ok(routes)
    }
}

fn collect_paths(
    adjacency: &HashMap<&Asset, Vec<&RouteEdge>>,
    max_depth: usize,
    path: &mut Vec<RouteEdge>,
    visited: &mut HashSet<Asset>,
    routes: &mut Vec<RouteDefinition>,
    seen: &mut HashSet<String>,
) -> Result<()> {
    let capability = RouteCapability::from_edges(path)?;
    if seen.insert(capability.id.clone()) {
        routes.push(RouteDefinition {
            capability,
            edges: path.clone(),
        });
    }
    if path.len() >= max_depth {
        return Ok(());
    }
    let destination = path.last().context("path is empty")?.to.clone();
    let Some(next_edges) = adjacency.get(&destination) else {
        return Ok(());
    };
    for edge in next_edges {
        if visited.contains(&edge.to) {
            continue;
        }
        visited.insert(edge.to.clone());
        path.push((*edge).clone());
        collect_paths(adjacency, max_depth, path, visited, routes, seen)?;
        path.pop();
        visited.remove(&edge.to);
    }
    Ok(())
}

fn stable_route_id(path: &[Asset]) -> String {
    let slug = path
        .iter()
        .map(|asset| asset.to_string().to_ascii_lowercase().replace('@', "-"))
        .collect::<Vec<_>>()
        .join("-");
    format!("pay3flow:{slug}")
}

#[derive(Debug, Clone, Default)]
pub struct RouteRegistry {
    routes: Arc<RwLock<HashMap<String, RouteCapability>>>,
    definitions: Arc<RwLock<HashMap<String, RouteDefinition>>>,
}

#[derive(Debug, Clone, Default)]
pub struct RouteReconciliation {
    pub upsert: Vec<RouteCapability>,
    pub disable: Vec<RouteCapability>,
}

impl RouteRegistry {
    pub async fn reconcile(&self, current: Vec<RouteCapability>) -> RouteReconciliation {
        let definitions = current
            .into_iter()
            .map(|capability| RouteDefinition {
                edges: route_edges(&capability),
                capability,
            })
            .collect();
        self.reconcile_definitions(definitions).await
    }

    pub async fn reconcile_definitions(
        &self,
        current: Vec<RouteDefinition>,
    ) -> RouteReconciliation {
        let mut guard = self.routes.write().await;
        let incoming_definitions = current
            .into_iter()
            .map(|route| (route.capability.id.clone(), route))
            .collect::<HashMap<_, _>>();
        let incoming = incoming_definitions
            .iter()
            .map(|(id, route)| (id.clone(), route.capability.clone()))
            .collect::<HashMap<_, _>>();
        let mut upsert = incoming.values().cloned().collect::<Vec<_>>();
        upsert.sort_by(|left, right| left.id.cmp(&right.id));
        let mut disable = guard
            .iter()
            .filter(|(id, _)| !incoming.contains_key(*id))
            .map(|(_, route)| {
                let mut disabled = route.clone();
                disabled.enabled = false;
                disabled
            })
            .collect::<Vec<_>>();
        disable.sort_by(|left, right| left.id.cmp(&right.id));
        *guard = incoming;
        drop(guard);
        *self.definitions.write().await = incoming_definitions;
        RouteReconciliation { upsert, disable }
    }

    pub async fn get(&self, route_id: &str) -> Option<RouteCapability> {
        self.routes.read().await.get(route_id).cloned()
    }

    pub async fn snapshot(&self) -> Vec<RouteCapability> {
        self.routes.read().await.values().cloned().collect()
    }

    async fn definition(&self, route_id: &str) -> Option<RouteDefinition> {
        self.definitions.read().await.get(route_id).cloned()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NearToken {
    #[serde(rename = "assetId", alias = "asset_id")]
    pub asset_id: String,
    pub blockchain: String,
    pub symbol: String,
    #[serde(default)]
    pub decimals: Option<u8>,
    #[serde(
        default,
        rename = "contractAddress",
        alias = "contract_address",
        alias = "address"
    )]
    pub contract_address: Option<String>,
}

pub fn canonical_network_id(value: &str) -> String {
    match value.trim().to_ascii_lowercase().as_str() {
        "xrp" => "xrpl".into(),
        "eth" => "ethereum".into(),
        "arb" | "arbitrum" => "arbitrum-one".into(),
        "op" => "optimism".into(),
        "sol" => "solana".into(),
        "trc20" => "tron".into(),
        "erc20" => "ethereum".into(),
        "bep20" => "bnb-smart-chain".into(),
        "bsc" | "bnb" => "bnb-smart-chain".into(),
        "pol" | "polygon" => "polygon-pos".into(),
        "avax" | "avalanche" => "avalanche-c".into(),
        "doge" => "dogecoin".into(),
        "btc" => "bitcoin".into(),
        "ltc" => "litecoin".into(),
        "ever" => "everscale".into(),
        "bch" => "bitcoin-cash".into(),
        "zec" => "zcash".into(),
        "abs" => "abstract".into(),
        "bera" => "berachain".into(),
        "hood" => "robinhood".into(),
        "near" => "near".into(),
        other => other.to_string(),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NearQuote {
    pub quote_id: String,
    pub from: Asset,
    pub to: Asset,
    pub input: Amount,
    pub output: Amount,
    pub fee: Option<Amount>,
    pub expires_at: Option<DateTime<Utc>>,
    pub available: bool,
    #[serde(default)]
    pub deposit_address: Option<String>,
    #[serde(default)]
    pub raw: Value,
}

#[derive(Debug, Clone)]
pub struct PublicRouteQuote {
    pub provider: String,
    pub quote_id: Option<String>,
    pub description: Option<String>,
    /// Public page where the user can review the provider or quoted route.
    pub source_url: Option<String>,
    pub from: Asset,
    pub to: Asset,
    pub input: Amount,
    pub output: Amount,
    pub fees: Vec<Amount>,
    pub expires_at: Option<DateTime<Utc>>,
    pub path: Vec<Asset>,
}

/// A valid provider response that cannot quote this route or amount.
#[derive(Debug, thiserror::Error)]
#[error("{provider}: {reason}")]
pub(crate) struct QuoteUnavailable {
    pub provider: &'static str,
    pub reason: String,
}

/// 1Click declined the pair before issuing any deposit instructions.
#[derive(Debug, thiserror::Error)]
#[error("1Click cannot quote {from} -> {to}")]
pub(crate) struct NearPairUnavailable {
    pub from: Asset,
    pub to: Asset,
}

#[derive(Debug, thiserror::Error)]
#[error("request NEAR Intents quote failed with HTTP {status}: {detail}")]
pub(crate) struct NearQuoteHttpError {
    pub status: reqwest::StatusCode,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CowExecutionQuote {
    pub chain: String,
    pub chain_id: u64,
    pub api_url: String,
    pub sell_token: String,
    pub buy_token: String,
    pub sell_amount: String,
    pub sell_token_decimals: u8,
    pub buy_token_decimals: u8,
    pub expected_output: String,
    pub expected_fee: Option<String>,
    pub quote: Value,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SymbiosisExecutionQuote {
    pub source_chain_id: u64,
    pub source_token: String,
    pub input_amount: String,
    pub expected_output: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval_spender: Option<String>,
    pub transaction: Value,
    pub quote: Value,
    pub expires_at: DateTime<Utc>,
}

#[async_trait]
pub trait PublicRouteProvider: Send + Sync {
    fn name(&self) -> &str;
    /// Amounts with fixed or tiered fees cannot use background coefficients.
    fn allows_coefficient_quotes(&self) -> bool {
        true
    }
    /// A provider can restrict fiat endpoints to a specific settlement method.
    fn supports_payment_method(&self, _asset: &Asset, _method: Option<&str>) -> bool {
        true
    }
    /// Whether the provider can quote in this direction between these networks.
    fn supports_pair(&self, _from: &Asset, _to: &Asset) -> bool {
        true
    }
    async fn supported_assets(&self) -> Vec<Asset> {
        Vec::new()
    }
    /// Normalize a user-entered source amount to the provider's token precision.
    /// Intermediate amounts are validated exactly and must not be rounded here.
    ///
    /// # Errors
    /// Returns an error when source-token metadata or its amount is invalid.
    async fn normalize_input(&self, amount: Amount) -> Result<Amount> {
        Ok(amount)
    }
    async fn quote(&self, from: Asset, to: Asset, amount: Amount) -> Result<PublicRouteQuote>;
    async fn quotes(
        &self,
        from: Asset,
        to: Asset,
        amount: Amount,
    ) -> Result<Vec<PublicRouteQuote>> {
        Ok(vec![self.quote(from, to, amount).await?])
    }
    /// Whether a thin, size-dependent book may be collapsed into the amount-blind
    /// background coefficient cache.  Venues whose quotes only hold for amounts a
    /// single offer actually covers must return `false` so the solver keeps calling
    /// `quote`/`quotes` with the concrete requested amount.
    fn supports_background_coefficient(&self) -> bool {
        true
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NearSwapStatus {
    pub status: String,
    #[serde(default)]
    pub output_amount: Option<String>,
    #[serde(default)]
    pub raw: Value,
}

/// A platform fee passed to the provider as `appFees`. The provider deducts it
/// from the input token and pays `recipient` inside Intents, so the business
/// only ever sees a net rate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppFee {
    pub recipient: String,
    pub fee_bps: u32,
}

#[derive(Debug, Clone)]
pub struct NearQuoteRequest {
    pub from: Asset,
    pub to: Asset,
    pub origin_asset_id: Option<String>,
    pub destination_asset_id: Option<String>,
    pub amount: Amount,
    pub recipient: String,
    pub refund_to: String,
    pub slippage_bps: u32,
    pub app_fees: Vec<AppFee>,
    pub dry: bool,
}

#[async_trait]
pub trait QuoteProvider: Send + Sync {
    async fn quote(&self, from: Asset, to: Asset, amount: Amount) -> Result<NearQuote>;
}

/// Inputs used by the periodic capability refresh.  The list of fiat
/// currencies and intermediates is deployment configuration, not user input.
#[derive(Debug, Clone)]
pub struct RouteRefreshConfig {
    pub source_fiats: Vec<String>,
    pub p2p_assets: Vec<String>,
    pub intent_assets: Vec<Asset>,
    pub withdrawal_edges: Vec<RouteEdge>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TokenFile {
    p2p_assets: Vec<String>,
    intent_assets: Vec<Asset>,
    pub(crate) relay: HashMap<String, RelayToken>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RelayToken {
    pub(crate) address: String,
    pub(crate) decimals: u8,
}

pub(crate) fn token_file() -> TokenFile {
    toml::from_str(include_str!("../../Tokenfile")).expect("invalid embedded Tokenfile")
}

impl Default for RouteRefreshConfig {
    fn default() -> Self {
        let catalog = token_file();
        Self {
            source_fiats: vec!["AMD".into()],
            p2p_assets: catalog.p2p_assets,
            intent_assets: catalog.intent_assets,
            withdrawal_edges: Vec::new(),
        }
    }
}

/// Owns the private graph and its stable capability registry.  Refreshing it
/// queries configured P2P boards and the NEAR token catalog, then reconciles
/// fmatch-visible capabilities without exposing the graph over HTTP.
#[derive(Clone)]
pub struct RouteEngine {
    graph: RouteGraph,
    pub registry: RouteRegistry,
}

impl RouteEngine {
    pub fn new(config: RouteGraphConfig) -> Result<Self> {
        Ok(Self {
            graph: RouteGraph::new(config)?,
            registry: RouteRegistry::default(),
        })
    }

    pub async fn refresh(
        &self,
        p2p: &crate::p2p::P2pSearchService,
        near: &NearIntentsProvider,
        config: &RouteRefreshConfig,
    ) -> Result<RouteReconciliation> {
        let mut edges = config.withdrawal_edges.clone();
        for fiat in &config.source_fiats {
            let fiat = Asset::new(fiat, None)?;
            for symbol in &config.p2p_assets {
                let response = p2p
                    .search_background(crate::p2p::P2pSearchQuery {
                        fiat: fiat.symbol.clone(),
                        asset: symbol.clone(),
                        side: crate::p2p::P2pSide::BuyCrypto,
                        amount: None,
                        asset_amount: None,
                        network: None,
                        payment_method: None,
                        merchant_only: None,
                        min_orders: None,
                        min_completion_rate: None,
                        limit: Some(20),
                        sources: None,
                    })
                    .await
                    .with_context(|| format!("refresh P2P capabilities for {fiat} → {symbol}"))?;
                for offer in response.offers {
                    let to = Asset::new(&offer.asset, Some(offer.source.as_str()))?;
                    edges.push(RouteEdge::new(
                        EdgeKind::P2pBuy,
                        fiat.clone(),
                        to,
                        offer.source,
                    )?);
                }
            }
        }

        let supported = near.supported_tokens().await;
        let intent_assets = config
            .intent_assets
            .iter()
            .filter(|asset| supported.iter().any(|token| token.matches(asset)))
            .cloned()
            .collect::<Vec<_>>();
        for from in &intent_assets {
            for to in &intent_assets {
                if from != to {
                    edges.push(RouteEdge::new(
                        EdgeKind::NearIntentSwap,
                        from.clone(),
                        to.clone(),
                        "near-intents",
                    )?);
                }
            }
        }
        let routes = self
            .graph
            .build(&deduplicate_edges(edges))?
            .into_iter()
            .filter(|route| {
                config.source_fiats.iter().any(|source| {
                    route.capability.from.symbol.eq_ignore_ascii_case(source)
                        && route.capability.from.location.is_none()
                })
            })
            .collect();
        Ok(self.registry.reconcile_definitions(routes).await)
    }
}

fn deduplicate_edges(edges: Vec<RouteEdge>) -> Vec<RouteEdge> {
    let mut seen = HashSet::new();
    edges
        .into_iter()
        .filter(|edge| {
            seen.insert((
                edge.kind.clone(),
                edge.from.clone(),
                edge.to.clone(),
                edge.provider.clone(),
                edge.fee.clone(),
            ))
        })
        .collect()
}

/// Parse deployment-owned withdrawal/transfer edges.  Each item uses
/// `FROM>TO|provider[|fee]`, for example
/// `USDT@binance>USDT@tron|binance|1.5`.
///
/// A fee is denominated in the origin asset.  It is optional because some
/// providers quote a fee dynamically; those providers can supply it through
/// the edge quote source instead.
pub fn parse_route_edges(values: &[String]) -> Result<Vec<RouteEdge>> {
    values
        .iter()
        .map(|value| {
            let mut fields = value.split('|');
            let pair = fields
                .next()
                .with_context(|| format!("route edge `{value}` must contain `from>to`"))?;
            let provider = fields
                .next()
                .with_context(|| format!("route edge `{value}` must contain `|provider`"))?;
            let fee = fields.next();
            if fields.next().is_some() {
                bail!("route edge `{value}` has too many `|` fields");
            }
            let (from, to) = pair
                .split_once('>')
                .with_context(|| format!("route edge `{value}` must contain `from>to`"))?;
            let from = Asset::parse(from)?;
            let to = Asset::parse(to)?;
            let kind = if from.symbol == to.symbol {
                EdgeKind::Withdraw
            } else {
                EdgeKind::Transfer
            };
            let edge = RouteEdge::new(kind, from.clone(), to, provider.trim())?;
            fee.filter(|fee| !fee.trim().is_empty())
                .map(|fee| Amount::new(fee.trim(), from.clone()))
                .transpose()?
                .map_or(Ok(edge.clone()), |fee| edge.with_fee(fee))
        })
        .collect()
}

pub(crate) fn parse_network_addresses(entries: &[String]) -> Result<HashMap<String, String>> {
    entries
        .iter()
        .map(|entry| {
            let (network, address) = entry
                .split_once('=')
                .with_context(|| format!("NEAR quote address must use network=address: {entry}"))?;
            let network = canonical_network_id(network);
            let address = address.trim();
            if network.is_empty() || address.is_empty() {
                bail!("NEAR quote address cannot have an empty network or address");
            }
            Ok((network, address.to_string()))
        })
        .collect()
}

pub(crate) fn parse_near_quote_with_decimals(
    raw: Value,
    from: Asset,
    to: Asset,
    input: Amount,
    dry: bool,
    destination_decimals: Option<u8>,
    fee_decimals: Option<u8>,
) -> Result<NearQuote> {
    let output_value = first_string(&raw, &["amountOut", "amount_out", "destinationAmount"])
        .context("NEAR Intents quote has no output amount")?;
    let output_value = destination_decimals
        .map(|decimals| atomic_to_decimal(&output_value, decimals))
        .transpose()?
        .unwrap_or(output_value);
    let output = Amount::new(output_value, to.clone())?;
    let fee = first_string(&raw, &["appFee", "fee", "networkFee"])
        .map(|value| {
            let value = fee_decimals
                .map(|decimals| atomic_to_decimal(&value, decimals))
                .transpose()?
                .unwrap_or(value);
            Amount::new(value, from.clone())
        })
        .transpose()?;
    let expires_at = first_string(&raw, &["deadline", "expiresAt", "expires_at"])
        .and_then(|value| DateTime::parse_from_rfc3339(&value).ok())
        .map(|value| value.with_timezone(&Utc));
    let deposit_address = raw
        .get("depositAddress")
        .or_else(|| raw.get("deposit_address"))
        .and_then(Value::as_str)
        .map(str::to_string);
    Ok(NearQuote {
        quote_id: first_string(&raw, &["quoteId", "quote_id", "id"])
            .unwrap_or_else(|| Uuid::new_v4().to_string()),
        from,
        to,
        input,
        output,
        fee,
        expires_at,
        available: raw
            .get("status")
            .and_then(Value::as_str)
            .is_none_or(|status| {
                status.eq_ignore_ascii_case("success") || status.eq_ignore_ascii_case("ok")
            })
            && (dry || deposit_address.is_some()),
        deposit_address,
        raw,
    })
}

pub(crate) fn decimal_to_atomic(value: &str, decimals: Option<u8>) -> Result<String> {
    let Some(decimals) = decimals else {
        return Ok(value.trim().to_string());
    };
    let value = value.trim();
    validate_decimal(value, false)?;
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    if fraction.len() > usize::from(decimals) {
        bail!("amount has more precision than the token supports");
    }
    let mut atomic = format!(
        "{}{}{}",
        whole,
        fraction,
        "0".repeat(usize::from(decimals).saturating_sub(fraction.len()))
    );
    let first_nonzero = atomic
        .bytes()
        .position(|byte| byte != b'0')
        .unwrap_or(atomic.len().saturating_sub(1));
    atomic.drain(..first_nonzero);
    Ok(atomic)
}

pub(crate) fn truncate_decimal(value: &str, decimals: Option<u8>) -> Result<String> {
    let value = value.trim();
    validate_decimal(value, false)?;
    let Some(decimals) = decimals else {
        return Ok(value.to_string());
    };
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    if fraction.len() <= usize::from(decimals) {
        return Ok(value.to_string());
    }
    Ok(format!("{whole}.{}", &fraction[..usize::from(decimals)]))
}

pub(crate) fn atomic_to_decimal(value: &str, decimals: u8) -> Result<String> {
    let value = value.trim();
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        bail!("atomic amount must be an unsigned integer");
    }
    let decimals = usize::from(decimals);
    let mut digits = value.trim_start_matches('0').to_string();
    if digits.is_empty() {
        return Ok("0".into());
    }
    if decimals == 0 {
        return Ok(digits);
    }
    if digits.len() <= decimals {
        digits = format!("{}{}", "0".repeat(decimals + 1 - digits.len()), digits);
    }
    let split = digits.len() - decimals;
    let (whole, fraction) = digits.split_at(split);
    let fraction = fraction.trim_end_matches('0');
    if fraction.is_empty() {
        Ok(whole.to_string())
    } else {
        Ok(format!("{whole}.{fraction}"))
    }
}

pub(crate) fn first_string(value: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| {
        value.get(*key).and_then(|value| match value {
            Value::String(value) => Some(value.clone()),
            Value::Number(value) => Some(value.to_string()),
            _ => None,
        })
    })
}

pub(crate) fn ensure_success(status: StatusCode, operation: &str) -> Result<()> {
    if status.is_success() {
        Ok(())
    } else {
        bail!("{operation} failed with HTTP {status}")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RouteQuote {
    pub route_id: String,
    pub quote_id: String,
    pub input: Amount,
    pub output: Amount,
    pub fees: Vec<Amount>,
    pub available: bool,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct EdgePrice {
    pub output: Amount,
    pub fee: Option<Amount>,
    pub available: bool,
}

#[async_trait]
pub trait EdgeQuoteSource: Send + Sync {
    async fn quote_edge(&self, edge: &RouteEdge, input: Amount) -> Result<EdgePrice>;
}

/// Live edge pricing backed by the existing P2P search adapters and the NEAR
/// Intents provider. Withdrawal/transfer fees are injected by deployment code;
/// the edge remains unavailable if a configured fee uses the wrong asset.
pub struct LiveEdgeQuoteSource {
    p2p: crate::p2p::P2pSearchService,
    near: NearIntentsProvider,
    edge_fees: HashMap<(Asset, Asset), Amount>,
}

impl LiveEdgeQuoteSource {
    pub fn new(p2p: crate::p2p::P2pSearchService, near: NearIntentsProvider) -> Self {
        Self {
            p2p,
            near,
            edge_fees: HashMap::new(),
        }
    }

    pub fn with_edge_fee(mut self, from: Asset, to: Asset, fee: Amount) -> Result<Self> {
        if fee.asset != from {
            bail!("edge fee must use the edge origin asset");
        }
        self.edge_fees.insert((from, to), fee);
        Ok(self)
    }
}

#[async_trait]
impl EdgeQuoteSource for LiveEdgeQuoteSource {
    async fn quote_edge(&self, edge: &RouteEdge, input: Amount) -> Result<EdgePrice> {
        match edge.kind {
            EdgeKind::P2pBuy => {
                let fiat_amount = input
                    .value
                    .parse::<f64>()
                    .context("P2P amount is not numeric")?;
                let response = self
                    .p2p
                    .search(crate::p2p::P2pSearchQuery {
                        fiat: edge.from.symbol.clone(),
                        asset: edge.to.symbol.clone(),
                        side: crate::p2p::P2pSide::BuyCrypto,
                        amount: Some(fiat_amount),
                        asset_amount: None,
                        network: None,
                        payment_method: None,
                        merchant_only: None,
                        min_orders: None,
                        min_completion_rate: None,
                        limit: Some(1),
                        sources: Some(edge.provider.clone()),
                    })
                    .await?;
                let offer = response
                    .offers
                    .into_iter()
                    .find(|offer| offer.source.eq_ignore_ascii_case(&edge.provider));
                let Some(offer) = offer else {
                    return Ok(EdgePrice {
                        output: Amount::new("0", edge.to.clone())?,
                        fee: None,
                        available: false,
                    });
                };
                let price = offer
                    .price
                    .parse::<f64>()
                    .context("P2P price is not numeric")?;
                if price <= 0.0 {
                    bail!("P2P price must be positive");
                }
                Ok(EdgePrice {
                    output: Amount::from_f64(fiat_amount / price, edge.to.clone())?,
                    fee: None,
                    available: true,
                })
            }
            EdgeKind::Withdraw | EdgeKind::Transfer => {
                let fee = edge
                    .fee
                    .as_ref()
                    .or_else(|| self.edge_fees.get(&(edge.from.clone(), edge.to.clone())));
                if let Some(fee) = fee {
                    let input_value = input.value.parse::<f64>()?;
                    let fee_value = fee.value.parse::<f64>()?;
                    if fee_value > input_value {
                        return Ok(EdgePrice {
                            output: Amount::new("0", edge.to.clone())?,
                            fee: Some(fee.clone()),
                            available: false,
                        });
                    }
                    return Ok(EdgePrice {
                        output: Amount::from_f64(input_value - fee_value, edge.to.clone())?,
                        fee: Some(fee.clone()),
                        available: true,
                    });
                }
                Ok(EdgePrice {
                    output: Amount::new(input.value, edge.to.clone())?,
                    fee: None,
                    available: true,
                })
            }
            EdgeKind::NearIntentSwap => {
                let quote = match QuoteProvider::quote(
                    &self.near,
                    edge.from.clone(),
                    edge.to.clone(),
                    input,
                )
                .await
                {
                    Ok(quote) => quote,
                    Err(error) => {
                        tracing::debug!(%error, from = %edge.from, to = %edge.to, "NEAR Intents edge unavailable");
                        return Ok(EdgePrice {
                            output: Amount::new("0", edge.to.clone())?,
                            fee: None,
                            available: false,
                        });
                    }
                };
                Ok(EdgePrice {
                    output: quote.output,
                    fee: quote.fee,
                    available: quote.available,
                })
            }
        }
    }
}

/// Quote a selected internal route.  Route IDs are accepted only from the
/// private registry, so callers cannot turn this into public route discovery.
pub struct RouteQuoteService<S> {
    registry: RouteRegistry,
    source: Arc<S>,
    quote_ttl: Duration,
}

impl<S> RouteQuoteService<S>
where
    S: EdgeQuoteSource + 'static,
{
    pub fn new(registry: RouteRegistry, source: Arc<S>) -> Self {
        Self {
            registry,
            source,
            quote_ttl: DEFAULT_QUOTE_TTL,
        }
    }

    pub fn with_quote_ttl(mut self, quote_ttl: Duration) -> Self {
        self.quote_ttl = quote_ttl;
        self
    }

    pub async fn quote(&self, route_id: &str, input: Amount) -> Result<RouteQuote> {
        let route = self
            .registry
            .definition(route_id)
            .await
            .with_context(|| format!("route {route_id} is not available"))?;
        if !route.capability.enabled || route.capability.from != input.asset {
            bail!("route is unavailable for this input asset");
        }
        let mut current = input.clone();
        let mut fees = Vec::new();
        let mut available = true;
        for edge in route.edges {
            let price = self.source.quote_edge(&edge, current).await?;
            available &= price.available;
            if let Some(fee) = price.fee {
                fees.push(fee);
            }
            current = price.output;
            if !available {
                break;
            }
        }
        Ok(RouteQuote {
            route_id: route.capability.id,
            quote_id: Uuid::new_v4().to_string(),
            input,
            output: current,
            fees,
            available,
            expires_at: Utc::now() + chrono::Duration::from_std(self.quote_ttl)?,
        })
    }
}

// Route capabilities deliberately do not carry edges.  Reconstructing a
// stable path is enough for publication; the executable edge plan belongs to
// the private graph owned by the caller.
fn route_edges(route: &RouteCapability) -> Vec<RouteEdge> {
    route
        .path
        .windows(2)
        .map(|window| {
            let kind = if window[0].location.is_none() {
                EdgeKind::P2pBuy
            } else if window[0].symbol == window[1].symbol {
                EdgeKind::Withdraw
            } else {
                EdgeKind::NearIntentSwap
            };
            RouteEdge {
                kind,
                from: window[0].clone(),
                to: window[1].clone(),
                provider: "pay3flow".into(),
                fee: None,
            }
        })
        .collect()
}

fn normalize_code(value: &str, field: &str) -> Result<String> {
    let value = value.trim().to_ascii_uppercase();
    if !(2..=32).contains(&value.len())
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    {
        bail!("{field} must be 2-32 ASCII letters, digits, '.', '-' or '_'");
    }
    Ok(value)
}

fn normalize_location(value: &str) -> Result<String> {
    let value = value.trim().to_ascii_lowercase();
    if value.is_empty()
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        bail!("asset location must be a non-empty network or venue slug");
    }
    Ok(value)
}

fn validate_decimal(value: &str, allow_negative: bool) -> Result<()> {
    let value = value.trim();
    let value = value.strip_prefix('+').unwrap_or(value);
    let value = if allow_negative {
        value.strip_prefix('-').unwrap_or(value)
    } else {
        value
    };
    let mut dots = 0;
    if value.is_empty() || value.starts_with('.') || value.ends_with('.') {
        bail!("decimal value is malformed");
    }
    for byte in value.bytes() {
        match byte {
            b'0'..=b'9' => {}
            b'.' => dots += 1,
            _ => bail!("decimal value is malformed"),
        }
    }
    if dots > 1 {
        bail!("decimal value is malformed");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(value: &str) -> Asset {
        Asset::parse(value).unwrap()
    }

    #[test]
    fn assets_keep_network_identity() {
        assert_eq!(asset("usdt@TRON").to_string(), "USDT@tron");
        assert_eq!(asset("usdc.n@sei").to_string(), "USDC.N@sei");
        assert_ne!(asset("USDT@tron"), asset("USDT@binance"));
        assert_eq!(asset("AMD").to_string(), "AMD");
        assert_eq!(
            serde_json::to_string(&asset("USDT@tron")).unwrap(),
            "\"USDT@tron\""
        );
    }

    #[tokio::test]
    async fn near_quote_binds_duplicate_tickers_to_selected_asset_ids() {
        let (body_tx, body_rx) = tokio::sync::oneshot::channel();
        let body_tx = std::sync::Arc::new(std::sync::Mutex::new(Some(body_tx)));
        let app = axum::Router::new().route(
            "/v0/quote",
            axum::routing::post(move |axum::Json(body): axum::Json<Value>| async move {
                if let Ok(mut sender) = body_tx.lock() {
                    if let Some(sender) = sender.take() {
                        let _ = sender.send(body);
                    }
                }
                (
                    axum::http::StatusCode::BAD_REQUEST,
                    axum::Json(json!({"message": "test response"})),
                )
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let provider = NearIntentsProvider::new(format!("http://{address}"), None).unwrap();
        provider.set_supported_tokens(vec![
            NearToken {
                asset_id: "usdt-first".into(),
                blockchain: "eth".into(),
                symbol: "USDT".into(),
                decimals: Some(6),
                contract_address: Some("0x111".into()),
            },
            NearToken {
                asset_id: "usdt-selected".into(),
                blockchain: "eth".into(),
                symbol: "USDT".into(),
                decimals: Some(6),
                contract_address: Some("0x222".into()),
            },
            NearToken {
                asset_id: "usdc-selected".into(),
                blockchain: "eth".into(),
                symbol: "USDC".into(),
                decimals: Some(6),
                contract_address: Some("0x333".into()),
            },
        ]);
        let selected = provider
            .token_for_asset_id(&asset("USDT@ethereum"), "usdt-selected")
            .await
            .unwrap();
        assert_eq!(selected.contract_address.as_deref(), Some("0x222"));
        assert!(provider
            .token_for_asset_id(&asset("USDT@ethereum"), "missing")
            .await
            .is_err());
        let from = asset("USDT@ethereum");
        let error = provider
            .executable_quote(NearQuoteRequest {
                from: from.clone(),
                to: asset("USDC@ethereum"),
                origin_asset_id: Some("usdt-selected".into()),
                destination_asset_id: Some("usdc-selected".into()),
                amount: Amount::new("10", from).unwrap(),
                recipient: "recipient".into(),
                refund_to: "refund".into(),
                slippage_bps: 100,
                app_fees: Vec::new(),
                dry: false,
            })
            .await
            .unwrap_err();
        assert!(error.to_string().contains("HTTP 400"));
        let body = body_rx.await.unwrap();
        assert_eq!(body["originAsset"], "usdt-selected");
        assert_eq!(body["destinationAsset"], "usdc-selected");
        assert_eq!(body["swapType"], "EXACT_INPUT");
        server.abort();
    }

    #[tokio::test]
    async fn near_quote_supports_exact_output_without_changing_exact_input() {
        let (body_tx, body_rx) = tokio::sync::oneshot::channel();
        let body_tx = std::sync::Arc::new(std::sync::Mutex::new(Some(body_tx)));
        let app = axum::Router::new().route(
            "/v0/quote",
            axum::routing::post(move |axum::Json(body): axum::Json<Value>| async move {
                if let Ok(mut sender) = body_tx.lock() {
                    if let Some(sender) = sender.take() {
                        let _ = sender.send(body);
                    }
                }
                axum::Json(json!({"quote": {
                    "amountIn": "3500000",
                    "amountOut": "3000000",
                    "depositAddress": "deposit-address",
                    "status": "success"
                }}))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let provider = NearIntentsProvider::new(format!("http://{address}"), None).unwrap();
        let from = asset("USDC@ethereum");
        let to = asset("USDT@tron");
        provider.set_supported_tokens(vec![
            NearToken {
                asset_id: "eth-usdc".into(),
                blockchain: "eth".into(),
                symbol: "USDC".into(),
                decimals: Some(6),
                contract_address: Some("0x111".into()),
            },
            NearToken {
                asset_id: "tron-usdt".into(),
                blockchain: "tron".into(),
                symbol: "USDT".into(),
                decimals: Some(6),
                contract_address: Some("T111111111111111111111111111111111".into()),
            },
        ]);
        let quote = provider
            .executable_quote(NearQuoteRequest {
                from: from.clone(),
                to: to.clone(),
                origin_asset_id: Some("eth-usdc".into()),
                destination_asset_id: Some("tron-usdt".into()),
                amount: Amount::new("3", to).unwrap(),
                recipient: "recipient".into(),
                refund_to: "refund".into(),
                slippage_bps: 0,
                app_fees: Vec::new(),
                dry: false,
            })
            .await
            .unwrap();
        assert_eq!(quote.input.value, "3.5");
        assert_eq!(quote.output.value, "3");
        assert_eq!(quote.input.asset, from);
        let body = body_rx.await.unwrap();
        assert_eq!(body["swapType"], "EXACT_OUTPUT");
        assert_eq!(body["amount"], "3000000");
        assert_eq!(body["destinationAsset"], "tron-usdt");
        server.abort();
    }

    #[tokio::test]
    async fn near_pinned_sol_to_ton_usdt_survives_an_incomplete_catalog() {
        const SOL: &str = "nep141:sol-c800a4bd850783ccb82c2b2c7e84175443606352.omft.near";
        const TON: &str =
            "nep245:v2_1.omni.hot.tg:1117_3tsdfyziyc7EJbP2aULWSKU4toBaAcN4FdTgfm5W1mC4ouR";
        let app = axum::Router::new()
            .route("/v0/tokens", axum::routing::get(|| async {
                axum::Json(json!([
                    {"assetId":SOL, "blockchain":"sol", "symbol":"USDT", "decimals":6},
                    {"assetId":"nep245:v2_1.omni.hot.tg:1117_", "blockchain":"ton", "symbol":"GRAM", "decimals":9}
                ]))
            }))
            .route("/v0/quote", axum::routing::post(|axum::Json(body): axum::Json<Value>| async move {
                assert_eq!(body["originAsset"], SOL);
                assert_eq!(body["destinationAsset"], TON);
                assert_eq!(body["amount"], "1000000");
                assert_eq!(body["swapType"], "EXACT_OUTPUT");
                assert_eq!(body["recipientType"], "DESTINATION_CHAIN");
                assert_eq!(body["refundType"], "ORIGIN_CHAIN");
                axum::Json(json!({"quote":{"amountIn":"1135000","amountOut":"1000000","depositAddress":"deposit"}}))
            }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let provider = NearIntentsProvider::new(format!("http://{address}"), None).unwrap();
        let request = NearQuoteRequest {
            from: asset("USDT@solana"),
            to: asset("USDT@ton"),
            origin_asset_id: Some(SOL.into()),
            destination_asset_id: Some(TON.into()),
            amount: Amount::new("1", asset("USDT@ton")).unwrap(),
            recipient: "payee".into(),
            refund_to: "temp".into(),
            slippage_bps: 100,
            app_fees: vec![],
            dry: false,
        };
        let quote = provider.executable_quote(request.clone()).await.unwrap();
        assert_eq!(quote.input.value, "1.135");
        assert_eq!(quote.output.value, "1");
        assert!(quote.available);
        assert!(!provider.route_available(&request.from, &request.to).await);
        for id in [
            None,
            Some("other".into()),
            Some("nep245:v2_1.omni.hot.tg:1117_".into()),
        ] {
            let mut invalid = request.clone();
            invalid.destination_asset_id = id;
            assert!(provider.executable_quote(invalid).await.is_err());
        }
        let mut tokens = provider.supported_tokens().await;
        tokens.push(NearToken {
            asset_id: TON.into(),
            symbol: "USDT".into(),
            blockchain: "eth".into(),
            decimals: Some(6),
            contract_address: None,
        });
        provider.set_supported_tokens(tokens);
        assert!(provider.executable_quote(request).await.is_err());
        server.abort();
    }

    #[test]
    fn graph_builds_direct_and_cross_chain_routes_with_stable_ids() {
        let edges = vec![
            RouteEdge::new(
                EdgeKind::P2pBuy,
                asset("AMD"),
                asset("XRP@binance"),
                "binance",
            )
            .unwrap(),
            RouteEdge::new(
                EdgeKind::P2pBuy,
                asset("AMD"),
                asset("USDT@binance"),
                "binance",
            )
            .unwrap(),
            RouteEdge::new(
                EdgeKind::Withdraw,
                asset("USDT@binance"),
                asset("USDT@tron"),
                "binance",
            )
            .unwrap(),
            RouteEdge::new(
                EdgeKind::NearIntentSwap,
                asset("USDT@tron"),
                asset("XRP@xrpl"),
                "near-intents",
            )
            .unwrap(),
        ];
        let routes = RouteGraph::new(RouteGraphConfig { max_depth: 4 })
            .unwrap()
            .build(&edges)
            .unwrap();
        let ids = routes
            .iter()
            .map(|route| route.capability.id.as_str())
            .collect::<Vec<_>>();
        assert!(ids.contains(&"pay3flow:amd-xrp-binance"));
        assert!(ids.contains(&"pay3flow:amd-usdt-binance-usdt-tron-xrp-xrpl"));
        assert_eq!(ids, {
            let mut sorted = ids.clone();
            sorted.sort_unstable();
            sorted
        });
    }

    #[test]
    fn graph_depth_prevents_useless_combinations() {
        let edges = [
            ("AMD", "USDT@binance", EdgeKind::P2pBuy),
            ("USDT@binance", "USDT@tron", EdgeKind::Withdraw),
            ("USDT@tron", "USDC@tron", EdgeKind::NearIntentSwap),
            ("USDC@tron", "USDC@solana", EdgeKind::Withdraw),
            ("USDC@solana", "XRP@xrpl", EdgeKind::NearIntentSwap),
        ]
        .into_iter()
        .map(|(from, to, kind)| RouteEdge::new(kind, asset(from), asset(to), "test").unwrap())
        .collect::<Vec<_>>();
        let routes = RouteGraph::new(RouteGraphConfig { max_depth: 3 })
            .unwrap()
            .build(&edges)
            .unwrap();
        assert!(routes.iter().all(|route| route.edges.len() <= 3));
        assert!(!routes.iter().any(|route| route.edges.len() == 5));
    }

    #[test]
    fn route_id_changes_when_network_changes() {
        let left = stable_route_id(&[asset("AMD"), asset("USDT@tron")]);
        let right = stable_route_id(&[asset("AMD"), asset("USDT@ethereum")]);
        assert_ne!(left, right);
    }

    #[test]
    fn amount_rejects_lossy_or_malformed_values() {
        assert!(Amount::new("10.25", asset("USDT@tron")).is_ok());
        assert!(Amount::new("1e3", asset("USDT@tron")).is_err());
        assert!(Amount::new("-1", asset("USDT@tron")).is_err());
        assert_eq!(
            Amount::new(" 10.25 ", asset("USDT@tron")).unwrap().value,
            "10.25"
        );
        assert_eq!(Amount::new("+10", asset("USDT@tron")).unwrap().value, "10");
    }

    #[test]
    fn quote_input_is_truncated_to_token_precision() {
        assert_eq!(
            truncate_decimal("11.77777228", Some(6)).unwrap(),
            "11.777772"
        );
        assert_eq!(truncate_decimal("11.777", Some(6)).unwrap(), "11.777");
        assert!(truncate_decimal("not-an-amount", Some(6)).is_err());
    }

    #[test]
    fn converts_between_human_and_token_base_units_without_floating_point() {
        assert_eq!(decimal_to_atomic("881.4", Some(6)).unwrap(), "881400000");
        assert_eq!(decimal_to_atomic("0.000001", Some(6)).unwrap(), "1");
        assert_eq!(atomic_to_decimal("881400000", 6).unwrap(), "881.4");
        assert_eq!(atomic_to_decimal("1", 6).unwrap(), "0.000001");
        assert!(decimal_to_atomic("1.000001", Some(6)).is_ok());
        assert!(decimal_to_atomic("1.0000001", Some(6)).is_err());
    }

    #[test]
    fn near_token_matching_requires_symbol_and_chain() {
        let token = NearToken {
            asset_id: "nep141:usdt.tron".into(),
            blockchain: "tron".into(),
            symbol: "USDT".into(),
            decimals: Some(6),
            contract_address: None,
        };
        assert!(token.matches(&asset("USDT@tron")));
        assert!(!token.matches(&asset("USDT@ethereum")));

        let xrp_token = NearToken {
            asset_id: "nep141:xrp".into(),
            blockchain: "xrp".into(),
            symbol: "XRP".into(),
            decimals: Some(6),
            contract_address: None,
        };
        assert!(xrp_token.matches(&asset("XRP@xrpl")));
    }

    #[tokio::test]
    async fn near_fee_asset_lookup_rejects_ambiguous_network_tickers() {
        let provider = NearIntentsProvider::new("https://example.test", None).unwrap();
        provider.set_supported_tokens(vec![
            NearToken {
                asset_id: "usdt-first".into(),
                blockchain: "tron".into(),
                symbol: "USDT".into(),
                decimals: Some(6),
                contract_address: Some("token-one".into()),
            },
            NearToken {
                asset_id: "usdt-second".into(),
                blockchain: "tron".into(),
                symbol: "USDT".into(),
                decimals: Some(6),
                contract_address: Some("token-two".into()),
            },
        ]);
        assert!(provider
            .unique_token_for_asset(&asset("USDT@tron"))
            .await
            .is_err());
    }

    #[test]
    fn near_wrap_token_is_advertised_and_matched_as_near_only_on_near() {
        let token: NearToken = serde_json::from_value(json!({
            "assetId": "nep141:wrap.near",
            "blockchain": "near",
            "symbol": "wNEAR",
            "decimals": 24,
            "contractAddress": "wrap.near"
        }))
        .unwrap();
        assert_eq!(token.asset().unwrap(), asset("NEAR@near"));
        assert!(token.matches(&asset("NEAR@near")));
        assert!(!token.matches(&asset("NEAR@ethereum")));
        assert_eq!(token.decimals, Some(24));

        for (asset_id, blockchain, symbol) in [
            ("nep141:meta-pool.near", "near", "stNEAR"),
            ("nep141:other.near", "near", "wNEAR"),
            ("nep141:wrap.near", "eth", "wNEAR"),
        ] {
            let other = NearToken {
                asset_id: asset_id.into(),
                blockchain: blockchain.into(),
                symbol: symbol.into(),
                ..token.clone()
            };
            assert!(
                !other.matches(&asset("NEAR@near")),
                "{asset_id}@{blockchain}"
            );
            assert_eq!(other.asset().unwrap().symbol, symbol.to_ascii_uppercase());
        }
    }

    #[test]
    fn near_ton_catalog_uses_gram_for_the_native_coin_only() {
        let token: NearToken = serde_json::from_value(json!({
            "assetId": "nep245:v2_1.omni.hot.tg:1117_", "blockchain": "ton",
            "symbol": "GRAM", "decimals": 9
        }))
        .unwrap();
        assert_eq!(token.asset().unwrap(), asset("TON@ton"));
        assert!(token.matches(&asset("TON@ton")));
        assert!(!token.matches(&asset("TON@ethereum")));
        let other = NearToken {
            asset_id: "nep245:another-gram-token".into(),
            ..token
        };
        assert!(other.asset().is_err());
        assert!(!other.matches(&asset("TON@ton")));
        let provider = NearIntentsProvider::new("https://example.test", None).unwrap();
        assert!(provider.supports_pair(&asset("TON@ton"), &asset("USDT@tron")));
        assert!(provider.supports_pair(&asset("USDT@tron"), &asset("TON@ton")));
    }

    #[test]
    fn near_token_accepts_the_official_address_field() {
        let token: NearToken = serde_json::from_value(json!({
            "assetId": "nep141:usdt.tron",
            "blockchain": "tron",
            "symbol": "USDT",
            "decimals": 6,
            "address": "usdt.tron"
        }))
        .unwrap();
        assert_eq!(token.contract_address.as_deref(), Some("usdt.tron"));
    }

    #[test]
    fn near_provider_uses_versioned_api_without_duplicate_version_segments() {
        let provider = NearIntentsProvider::new("https://1click.chaindefuser.com", None).unwrap();
        assert_eq!(
            provider.endpoint("tokens"),
            "https://1click.chaindefuser.com/v0/tokens"
        );
        let provider = NearIntentsProvider::new("https://example.test/v0/", None).unwrap();
        assert_eq!(provider.endpoint("quote"), "https://example.test/v0/quote");
    }

    #[tokio::test]
    async fn near_wrap_catalog_produces_near_to_eth_and_stablecoin_search_routes() {
        let app = axum::Router::new().route(
            "/v0/quote",
            axum::routing::post(|axum::Json(body): axum::Json<Value>| async move {
                assert_eq!(body["dry"], true);
                assert_eq!(body["originAsset"], "nep141:wrap.near");
                if body["destinationAsset"] == "nep141:eth.omft.near" {
                    assert_eq!(
                        body["recipient"],
                        "0x8ba1f109551bD432803012645Ac136ddd64DBA72"
                    );
                    return axum::Json(json!({"quote":{"amountOut":"1000000000000000"}}));
                }
                assert!(matches!(
                    body["destinationAsset"].as_str(),
                    Some("nep141:usdc.near" | "nep141:usdt.near")
                ));
                assert_eq!(body["amount"], "1250000000000000000000000");
                assert_eq!(body["refundTo"], "intents.near");
                assert_eq!(body["recipient"], "intents.near");
                axum::Json(json!({"quote": {"amountOut": "6687500"}}))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let provider = NearIntentsProvider::new(format!("http://{address}"), None)
            .unwrap()
            .with_quote_addresses(
                "0x8ba1f109551bD432803012645Ac136ddd64DBA72",
                "0x8ba1f109551bD432803012645Ac136ddd64DBA72",
            )
            .unwrap();
        provider.set_supported_tokens(
            serde_json::from_value(json!([
                {"assetId": "nep141:wrap.near", "blockchain": "near", "symbol": "wNEAR", "decimals": 24, "contractAddress": "wrap.near"},
                {"assetId":"nep141:eth.omft.near","blockchain":"eth","symbol":"ETH","decimals":18},
                {"assetId": "nep141:usdc.near", "blockchain": "near", "symbol": "USDC", "decimals": 6},
                {"assetId": "nep141:usdt.near", "blockchain": "near", "symbol": "USDT", "decimals": 6}
            ]))
            .unwrap(),
        );
        let service =
            crate::p2p::P2pSearchService::with_sources(Vec::new(), Duration::from_secs(1))
                .with_route_providers(vec![Arc::new(provider)]);
        // Cover both an explicitly selected source network and automatic discovery.
        for (target, source_network) in [
            ("ETH", Some("near")),
            ("USDC", Some("near")),
            ("USDC", None),
            ("USDT", Some("near")),
            ("USDT", None),
        ] {
            let network = if target == "ETH" { "ethereum" } else { "near" };
            let response = service
                .search_routes(
                    serde_json::from_value(json!({
                        "source_fiat": "NEAR", "target_fiat": target, "source_amount": 1.25,
                        "source_network": source_network, "target_network": network,
                        "sources": "near-intents", "exchange_mode": "swap"
                    }))
                    .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(
                response.routes.len(),
                1,
                "source network: {source_network:?}"
            );
            let route = &response.routes[0];
            assert_eq!(route.route_provider.as_deref(), Some("near-intents"));
            assert_eq!(
                route.route_path,
                ["NEAR@near".to_owned(), format!("{target}@{network}")]
            );
            assert_eq!(route.source_amount, "1.25");
            assert_eq!(
                route.target_amount,
                if target == "ETH" { "0.001" } else { "6.6875" }
            );
        }
        server.abort();
    }

    #[tokio::test]
    async fn near_public_capabilities_load_the_token_catalog_on_first_use() {
        let app = axum::Router::new().route(
            "/v0/tokens",
            axum::routing::get(|| async {
                axum::Json(vec![serde_json::json!({
                    "assetId": "nep141:usdt.tron",
                    "blockchain": "tron",
                    "symbol": "USDT",
                    "decimals": 6
                })])
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let provider = NearIntentsProvider::new(format!("http://{address}"), None).unwrap();

        let assets = provider.supported_assets().await;
        assert_eq!(assets, vec![asset("USDT@tron")]);

        server.abort();
        assert_eq!(provider.supported_assets().await, vec![asset("USDT@tron")]);
    }

    #[test]
    fn quote_address_maps_are_canonicalized_by_network() {
        let provider = NearIntentsProvider::new("https://example.test", None)
            .unwrap()
            .with_quote_network_addresses(
                &["eth=destination".into(), "avax=destination-avax".into()],
                &["eth=refund".into(), "avax=refund-avax".into()],
            )
            .unwrap();

        assert_eq!(
            provider.quote_recipients.get("ethereum"),
            Some(&"destination".to_string())
        );
        assert_eq!(
            provider.quote_recipients.get("avalanche-c"),
            Some(&"destination-avax".to_string())
        );
        assert_eq!(
            provider.quote_refunds.get("avalanche-c"),
            Some(&"refund-avax".to_string())
        );
    }

    #[test]
    fn near_preview_addresses_never_reuse_an_evm_address_on_other_chains() {
        let evm_address = "0x8ba1f109551bD432803012645Ac136ddd64DBA72";
        let fallback = Some(evm_address);
        let addresses = HashMap::new();
        for (network, expected) in [
            ("near", "intents.near"),
            ("tron", "T9yD14Nj9j7xAB4dbGeiX9h8unkKHxuWwb"),
            ("ton", "EQAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAM9c"),
            (
                "sui",
                "0x0000000000000000000000000000000000000000000000000000000000000001",
            ),
            (
                "aptos",
                "0x0000000000000000000000000000000000000000000000000000000000000001",
            ),
            (
                "cardano",
                "addr1vyqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqkdl5mw",
            ),
            ("base", evm_address),
        ] {
            let address = NearIntentsProvider::preview_address(
                &addresses,
                fallback,
                &Asset::new("TOKEN", Some(network)).unwrap(),
                "refund address",
            )
            .unwrap();
            assert_eq!(address, expected, "network: {network}");
        }
        assert!(NearIntentsProvider::preview_address(
            &addresses,
            fallback,
            &asset("TOKEN@unknown-chain"),
            "refund address",
        )
        .is_err());
        let evm_addresses = HashMap::from([("ethereum".into(), evm_address.into())]);
        assert_eq!(
            NearIntentsProvider::preview_address(
                &evm_addresses,
                Some("So11111111111111111111111111111111111111112"),
                &asset("USDT@base"),
                "recipient",
            )
            .unwrap(),
            evm_address
        );
    }

    #[tokio::test]
    async fn near_minimum_limits_preserve_origin_chain_refunds_and_do_not_hide_invalid_requests() {
        for (message, status, unavailable, expected_reason) in [
            (
                "Temporary swap limits: minimum swap amount is $1,000",
                StatusCode::BAD_REQUEST,
                true,
                Some("Temporary swap limits: minimum swap amount is $1,000"),
            ),
            (
                "Amount is too low for bridge, try at least 300001",
                StatusCode::BAD_REQUEST,
                true,
                Some("minimum swap amount is 0.300001 TRX (1Click bridge limit; 300001 atomic units)"),
            ),
            (
                "Quoting for this pair is not available",
                StatusCode::BAD_REQUEST,
                true,
                Some("TRX@tron -> USDT@ethereum"),
            ),
            (
                "Quoting for this pair is not available",
                StatusCode::UNAUTHORIZED,
                false,
                None,
            ),
            ("refundTo is not valid", StatusCode::BAD_REQUEST, false, None),
            (
                "Temporary swap limits: minimum swap amount is $1,000",
                StatusCode::UNAUTHORIZED,
                false,
                None,
            ),
        ] {
            let app = axum::Router::new().route(
                "/v0/quote",
                axum::routing::post(move |axum::Json(body): axum::Json<Value>| async move {
                    assert_eq!(body["dry"], true);
                    assert_eq!(body["refundTo"], "T9yD14Nj9j7xAB4dbGeiX9h8unkKHxuWwb");
                    assert_eq!(body["refundType"], "ORIGIN_CHAIN");
                    assert_eq!(body["recipientType"], "DESTINATION_CHAIN");
                    (status, axum::Json(json!({"message": message})))
                }),
            );
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
            let provider = NearIntentsProvider::new(format!("http://{address}"), None)
                .unwrap()
                .with_quote_addresses(
                    "0x8ba1f109551bD432803012645Ac136ddd64DBA72",
                    "0x8ba1f109551bD432803012645Ac136ddd64DBA72",
                )
                .unwrap();
            provider.set_supported_tokens(vec![
                NearToken {
                    asset_id: "trx".into(),
                    blockchain: "tron".into(),
                    symbol: "TRX".into(),
                    decimals: Some(6),
                    contract_address: None,
                },
                NearToken {
                    asset_id: "usdt".into(),
                    blockchain: "eth".into(),
                    symbol: "USDT".into(),
                    decimals: Some(6),
                    contract_address: None,
                },
            ]);
            let from = asset("TRX@tron");
            let error = QuoteProvider::quote(
                &provider,
                from.clone(),
                asset("USDT@ethereum"),
                Amount::new("100", from).unwrap(),
            )
            .await
            .unwrap_err();
            assert_eq!(
                error.downcast_ref::<QuoteUnavailable>().is_some(),
                unavailable,
                "status: {status}, message: {message}"
            );
            if let Some(expected_reason) = expected_reason {
                let unavailable = error.downcast_ref::<QuoteUnavailable>().unwrap();
                assert!(
                    unavailable.reason.contains(expected_reason),
                    "unexpected reason: {}",
                    unavailable.reason
                );
            }
            server.abort();
        }
    }

    #[test]
    fn quote_parser_keeps_output_and_expiry() {
        let parsed = parse_near_quote_with_decimals(
            json!({
                "quoteId": "q-1",
                "amountOut": "881.4",
                "deadline": "2030-01-01T00:00:00Z",
                "depositAddress": "0xabc"
            }),
            asset("USDT@tron"),
            asset("XRP@xrpl"),
            Amount::new("1000", asset("USDT@tron")).unwrap(),
            false,
            None,
            None,
        )
        .unwrap();
        assert_eq!(parsed.quote_id, "q-1");
        assert_eq!(parsed.output.value, "881.4");
        assert!(parsed.available);
        assert_eq!(parsed.deposit_address.as_deref(), Some("0xabc"));
    }

    #[test]
    fn quote_parser_supports_current_nested_base_unit_response() {
        let parsed = parse_near_quote_with_decimals(
            json!({
                "quoteId": "q-2",
                "amountOut": "881400000",
                "deadline": "2030-01-01T00:00:00Z",
                "depositAddress": "0xabc"
            }),
            asset("USDT@tron"),
            asset("XRP@xrpl"),
            Amount::new("1000", asset("USDT@tron")).unwrap(),
            false,
            Some(6),
            Some(6),
        )
        .unwrap();
        assert_eq!(parsed.quote_id, "q-2");
        assert_eq!(parsed.output.value, "881.4");
    }

    #[tokio::test]
    async fn registry_emits_disabled_tombstones_for_removed_routes() {
        let registry = RouteRegistry::default();
        let edge = RouteEdge::new(
            EdgeKind::P2pBuy,
            asset("AMD"),
            asset("USDT@binance"),
            "binance",
        )
        .unwrap();
        let definition = RouteDefinition {
            capability: RouteCapability::from_edges(std::slice::from_ref(&edge)).unwrap(),
            edges: vec![edge],
        };
        let first = registry.reconcile_definitions(vec![definition]).await;
        assert_eq!(first.upsert.len(), 1);
        let second = registry.reconcile_definitions(Vec::new()).await;
        assert_eq!(second.disable.len(), 1);
        assert!(!second.disable[0].enabled);
    }

    #[tokio::test]
    async fn route_quote_keeps_fees_private_and_calls_each_edge() {
        struct FixedSource;

        #[async_trait]
        impl EdgeQuoteSource for FixedSource {
            async fn quote_edge(&self, edge: &RouteEdge, input: Amount) -> Result<EdgePrice> {
                let output = if edge.kind == EdgeKind::P2pBuy {
                    Amount::new("100", edge.to.clone())?
                } else {
                    Amount::new("95", edge.to.clone())?
                };
                Ok(EdgePrice {
                    output,
                    fee: Some(Amount::new("1", input.asset)?),
                    available: true,
                })
            }
        }

        let edges = vec![
            RouteEdge::new(
                EdgeKind::P2pBuy,
                asset("AMD"),
                asset("USDT@binance"),
                "binance",
            )
            .unwrap(),
            RouteEdge::new(
                EdgeKind::Withdraw,
                asset("USDT@binance"),
                asset("USDT@tron"),
                "binance",
            )
            .unwrap(),
        ];
        let capability = RouteCapability::from_edges(&edges).unwrap();
        let registry = RouteRegistry::default();
        registry
            .reconcile_definitions(vec![RouteDefinition {
                capability: capability.clone(),
                edges,
            }])
            .await;
        let service = RouteQuoteService::new(registry, Arc::new(FixedSource));
        let quote = service
            .quote(&capability.id, Amount::new("500000", asset("AMD")).unwrap())
            .await
            .unwrap();
        assert_eq!(quote.output.value, "95");
        assert_eq!(quote.fees.len(), 2);
        assert!(quote.available);
        assert!(quote.expires_at > Utc::now());
    }

    #[tokio::test]
    async fn unavailable_edge_returns_unavailable_quote_without_pricing_later_edges() {
        struct UnavailableSource;

        #[async_trait]
        impl EdgeQuoteSource for UnavailableSource {
            async fn quote_edge(&self, edge: &RouteEdge, _input: Amount) -> Result<EdgePrice> {
                assert_eq!(edge.kind, EdgeKind::P2pBuy);
                Ok(EdgePrice {
                    output: Amount::new("0", edge.to.clone())?,
                    fee: None,
                    available: false,
                })
            }
        }

        let edges = vec![RouteEdge::new(
            EdgeKind::P2pBuy,
            asset("AMD"),
            asset("USDT@binance"),
            "binance",
        )
        .unwrap()];
        let capability = RouteCapability::from_edges(&edges).unwrap();
        let registry = RouteRegistry::default();
        registry
            .reconcile_definitions(vec![RouteDefinition {
                capability: capability.clone(),
                edges,
            }])
            .await;
        let service = RouteQuoteService::new(registry, Arc::new(UnavailableSource));
        let quote = service
            .quote(&capability.id, Amount::new("500000", asset("AMD")).unwrap())
            .await
            .unwrap();
        assert!(!quote.available);
        assert_eq!(quote.output.value, "0");
    }

    #[tokio::test]
    async fn near_provider_checks_token_location_before_quoting() {
        let provider = NearIntentsProvider::new("http://127.0.0.1:1", None).unwrap();
        provider.set_supported_tokens(vec![NearToken {
            asset_id: "nep141:usdt.tron".into(),
            blockchain: "tron".into(),
            symbol: "USDT".into(),
            decimals: Some(6),
            contract_address: None,
        }]);
        assert!(
            provider
                .route_available(&asset("USDT@tron"), &asset("USDT@tron"))
                .await
        );
        assert!(
            !provider
                .route_available(&asset("USDT@tron"), &asset("XRP@xrpl"))
                .await
        );
    }

    #[test]
    fn deployment_edges_require_explicit_provider_and_preserve_kind() {
        let edges = parse_route_edges(&["USDT@binance>USDT@tron|binance|1.5".into()]).unwrap();
        assert_eq!(edges[0].kind, EdgeKind::Withdraw);
        assert_eq!(edges[0].provider, "binance");
        assert_eq!(edges[0].fee.as_ref().unwrap().value, "1.5");
        assert_eq!(edges[0].fee.as_ref().unwrap().asset, asset("USDT@binance"));
        assert!(parse_route_edges(&["USDT@binance>USDT@tron".into()]).is_err());
        assert!(parse_route_edges(&["USDT@binance>USDT@tron|binance|1|extra".into()]).is_err());
    }
}

#[cfg(test)]
mod cow_tests;
