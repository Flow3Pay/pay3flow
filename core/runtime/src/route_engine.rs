use std::collections::HashMap;
use std::fmt::{Display, Formatter};
use std::time::Duration;
use uuid::Uuid;

use anyhow::{bail, Context, Result};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::Value;
pub const DEFAULT_INTENTS_URL: &str = "https://1click.chaindefuser.com";
pub const DEFAULT_SLIPPAGE_BPS: u32 = 100;
pub const DEFAULT_QUOTE_TTL: Duration = Duration::from_secs(180);
pub const DEFAULT_QUOTE_WAITING_TIME_MS: u64 = 1_000;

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
pub struct QuoteUnavailable {
    pub provider: &'static str,
    pub reason: String,
}

/// 1Click declined the pair before issuing any deposit instructions.
#[derive(Debug, thiserror::Error)]
#[error("1Click cannot quote {from} -> {to}")]
pub struct NearPairUnavailable {
    pub from: Asset,
    pub to: Asset,
}

#[derive(Debug, thiserror::Error)]
#[error("request NEAR Intents quote failed with HTTP {status}: {detail}")]
pub struct NearQuoteHttpError {
    pub status: reqwest::StatusCode,
    pub detail: String,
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
pub struct TokenFile {
    p2p_assets: Vec<String>,
    intent_assets: Vec<Asset>,
    pub relay: HashMap<String, RelayToken>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelayToken {
    pub address: String,
    pub decimals: u8,
}

pub fn token_file() -> TokenFile {
    toml::from_str(include_str!("../Tokenfile")).expect("invalid embedded Tokenfile")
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

pub fn parse_network_addresses(entries: &[String]) -> Result<HashMap<String, String>> {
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

pub fn parse_near_quote_with_decimals(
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

pub fn decimal_to_atomic(value: &str, decimals: Option<u8>) -> Result<String> {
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

pub fn truncate_decimal(value: &str, decimals: Option<u8>) -> Result<String> {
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

pub fn atomic_to_decimal(value: &str, decimals: u8) -> Result<String> {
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

pub fn first_string(value: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| {
        value.get(*key).and_then(|value| match value {
            Value::String(value) => Some(value.clone()),
            Value::Number(value) => Some(value.to_string()),
            _ => None,
        })
    })
}

pub fn ensure_success(status: StatusCode, operation: &str) -> Result<()> {
    if status.is_success() {
        Ok(())
    } else {
        bail!("{operation} failed with HTTP {status}")
    }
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

pub use crate::near_intents::NearIntentsProvider;
