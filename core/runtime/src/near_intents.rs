use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use async_trait::async_trait;
use chrono::Utc;
use reqwest::Client;
use serde_json::{json, Value};
use tokio::sync::RwLock;

use crate::route_engine::{
    atomic_to_decimal, canonical_network_id, decimal_to_atomic, ensure_success, first_string,
    parse_near_quote_with_decimals, parse_network_addresses, truncate_decimal, Amount, Asset,
    NearPairUnavailable, NearQuote, NearQuoteHttpError, NearQuoteRequest, NearSwapStatus,
    NearToken, PublicRouteProvider, PublicRouteQuote, QuoteProvider, QuoteUnavailable,
    DEFAULT_INTENTS_URL, DEFAULT_QUOTE_TTL, DEFAULT_QUOTE_WAITING_TIME_MS, DEFAULT_SLIPPAGE_BPS,
};

// This jetton is distinct from the native TON (GRAM) asset ending in "1117_".
// A booked exact-output payment can still ask 1Click for this precise ID when
// the discovery feed omits it. Never add it to the list of discoverable tokens.
const TON_USDT_ID: &str =
    "nep245:v2_1.omni.hot.tg:1117_3tsdfyziyc7EJbP2aULWSKU4toBaAcN4FdTgfm5W1mC4ouR";

impl NearToken {
    pub fn matches(&self, asset: &Asset) -> bool {
        self.asset().is_ok_and(|candidate| {
            candidate.symbol.eq_ignore_ascii_case(&asset.symbol)
                && asset.location.as_deref().is_some_and(|network| {
                    candidate.location.as_deref() == Some(canonical_network_id(network).as_str())
                })
        })
    }

    pub fn asset(&self) -> Result<Asset> {
        if canonical_network_id(&self.blockchain) == "ton"
            && matches!(self.symbol.to_ascii_uppercase().as_str(), "TON" | "GRAM")
            && self.asset_id != "nep245:v2_1.omni.hot.tg:1117_"
            && !(self.asset_id.starts_with("1cs_v1:") && self.asset_id.contains(":native:"))
        {
            bail!("GRAM on TON must identify the native coin, not an unrelated jetton");
        }
        Asset::new(
            self.asset_symbol(),
            Some(&canonical_network_id(&self.blockchain)),
        )
    }

    fn asset_symbol(&self) -> &str {
        // The native coin is GRAM; TON remains the network identifier.
        if self.asset_id == "nep245:v2_1.omni.hot.tg:1117_"
            && canonical_network_id(&self.blockchain) == "ton"
            && self.symbol.eq_ignore_ascii_case("GRAM")
        {
            return "GRAM";
        }
        // 1Click accepts NEAR deposits through the canonical wrap.near token.
        // Keep its API identifier and precision, but advertise the native ticker
        // used by our network catalog and wallet route queries.
        if self.asset_id == "nep141:wrap.near"
            && canonical_network_id(&self.blockchain) == "near"
            && self.symbol.eq_ignore_ascii_case("wNEAR")
        {
            return "NEAR";
        }
        // Native-coin entries can include the bridge's name in their display
        // ticker (e.g. BTC(OMNI)); the asset remains the network's native coin.
        if self.asset_id.starts_with("1cs_v1:")
            && self.asset_id.contains(":native:")
            && self
                .contract_address
                .as_deref()
                .is_none_or(|address| address == "coin")
        {
            self.symbol.split('(').next().unwrap_or(&self.symbol).trim()
        } else {
            &self.symbol
        }
    }
}

/// NEAR Intents 1-Click provider.  The provider is read-only by default:
/// `quote` requests a dry quote, while `executable_quote` must be called
/// explicitly by the later execution flow.
#[derive(Clone)]
pub struct NearIntentsProvider {
    client: Client,
    base_url: String,
    jwt: Option<String>,
    pub slippage_bps: u32,
    quote_ttl: Duration,
    tokens: Arc<RwLock<Vec<NearToken>>>,
    pub quote_recipient: Option<String>,
    pub quote_refund_to: Option<String>,
    pub quote_recipients: Arc<HashMap<String, String>>,
    pub quote_refunds: Arc<HashMap<String, String>>,
}

impl NearIntentsProvider {
    pub fn new(base_url: impl Into<String>, jwt: Option<String>) -> Result<Self> {
        let client = Client::builder()
            .timeout(Duration::from_secs(20))
            .user_agent("Pay3Flow-NEAR-Intents/0.1")
            .build()
            .context("failed to build NEAR Intents client")?;
        Ok(Self {
            client,
            base_url: base_url.into().trim_end_matches('/').to_string(),
            jwt,
            slippage_bps: DEFAULT_SLIPPAGE_BPS,
            quote_ttl: DEFAULT_QUOTE_TTL,
            tokens: Arc::new(RwLock::new(Vec::new())),
            quote_recipient: None,
            quote_refund_to: None,
            quote_recipients: Arc::new(HashMap::new()),
            quote_refunds: Arc::new(HashMap::new()),
        })
    }

    pub fn with_default_url() -> Result<Self> {
        Self::new(DEFAULT_INTENTS_URL, None)
    }

    pub fn with_slippage_bps(mut self, slippage_bps: u32) -> Result<Self> {
        if slippage_bps > 10_000 {
            bail!("slippage must be at most 10000 basis points");
        }
        self.slippage_bps = slippage_bps;
        Ok(self)
    }

    /// Configure valid destination and refund addresses for dry quotes made
    /// through the `QuoteProvider` trait.  The 1Click API validates these
    /// addresses even when `dry=true`; executable quotes receive their
    /// addresses directly through `NearQuoteRequest`.
    pub fn with_quote_addresses(
        mut self,
        recipient: impl Into<String>,
        refund_to: impl Into<String>,
    ) -> Result<Self> {
        let recipient = recipient.into();
        let refund_to = refund_to.into();
        if recipient.trim().is_empty() || refund_to.trim().is_empty() {
            bail!("NEAR Intents quote addresses cannot be empty");
        }
        self.quote_recipient = Some(recipient);
        self.quote_refund_to = Some(refund_to);
        Ok(self)
    }

    pub fn with_quote_network_addresses(
        mut self,
        recipients: &[String],
        refunds: &[String],
    ) -> Result<Self> {
        self.quote_recipients = Arc::new(parse_network_addresses(recipients)?);
        self.quote_refunds = Arc::new(parse_network_addresses(refunds)?);
        Ok(self)
    }

    pub fn preview_address(
        addresses: &HashMap<String, String>,
        fallback: Option<&str>,
        asset: &Asset,
        label: &str,
    ) -> Result<String> {
        let network = canonical_network_id(asset.location.as_deref().unwrap_or_default());
        addresses
            .get(&network)
            .cloned()
            .or_else(|| {
                fallback
                    .filter(|address| Self::fallback_matches_network(address, &network))
                    .map(str::to_owned)
            })
            .or_else(|| {
                addresses
                    .get("ethereum")
                    .filter(|address| Self::fallback_matches_network(address, &network))
                    .cloned()
            })
            .or_else(|| Self::default_preview_address(&network).map(str::to_owned))
            .with_context(|| format!("NEAR Intents quote {label} is not configured for {asset}"))
    }

    fn fallback_matches_network(address: &str, network: &str) -> bool {
        // A legacy global address is useful only on chains with the same
        // address format. Never send an EVM fallback as a TRON/ADA/APT refund.
        match network {
            "ethereum" | "base" | "bnb-smart-chain" | "arbitrum-one" | "optimism"
            | "polygon-pos" | "avalanche-c" | "gnosis" | "scroll" | "plasma" | "monad"
            | "xlayer" | "bera" | "berachain" | "abs" | "abstract" | "hood" | "robinhood"
            | "adi" => {
                address.len() == 42
                    && address.starts_with("0x")
                    && address[2..].bytes().all(|byte| byte.is_ascii_hexdigit())
            }
            "solana" => {
                (32..=44).contains(&address.len())
                    && address.bytes().all(|byte| {
                        b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
                            .contains(&byte)
                    })
            }
            "near" => address.ends_with(".near"),
            "sui" => {
                address.len() == 66
                    && address.starts_with("0x")
                    && address[2..].bytes().all(|byte| byte.is_ascii_hexdigit())
            }
            "bitcoin" => {
                address.starts_with("bc1") || address.starts_with('1') || address.starts_with('3')
            }
            _ => false,
        }
    }

    fn default_preview_address(network: &str) -> Option<&'static str> {
        // Syntax-valid placeholders for dry quotes only. Execution requests
        // always carry the user's own recipient and refund wallet addresses.
        match network {
            "near" => Some("intents.near"),
            "tron" => Some("T9yD14Nj9j7xAB4dbGeiX9h8unkKHxuWwb"),
            "ton" => Some("EQAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAM9c"),
            "aptos" | "sui" => {
                Some("0x0000000000000000000000000000000000000000000000000000000000000001")
            }
            "cardano" => Some("addr1vyqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqkdl5mw"),
            _ => None,
        }
    }

    pub async fn load_supported_tokens(&self) -> Result<Vec<NearToken>> {
        let mut request = self.client.get(self.endpoint("tokens"));
        if let Some(jwt) = &self.jwt {
            request = request.bearer_auth(jwt);
        }
        let response = request.send().await.context("fetch NEAR Intents tokens")?;
        ensure_success(response.status(), "fetch NEAR Intents tokens")?;
        let tokens = response
            .json::<Vec<NearToken>>()
            .await
            .context("decode NEAR Intents token list")?
            .into_iter()
            .collect::<Vec<_>>();
        *self.tokens.write().await = tokens.clone();
        Ok(tokens)
    }

    pub async fn supported_tokens(&self) -> Vec<NearToken> {
        self.tokens.read().await.clone()
    }

    #[doc(hidden)]
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_supported_tokens(&self, tokens: Vec<NearToken>) {
        if let Ok(mut guard) = self.tokens.try_write() {
            *guard = tokens;
        }
    }

    pub async fn route_available(&self, from: &Asset, to: &Asset) -> bool {
        let tokens = self.tokens.read().await;
        tokens.iter().any(|token| token.matches(from))
            && tokens.iter().any(|token| token.matches(to))
    }

    pub async fn token_for_asset(&self, asset: &Asset) -> Result<NearToken> {
        self.tokens
            .read()
            .await
            .iter()
            .find(|token| token.matches(asset))
            .cloned()
            .with_context(|| format!("unsupported NEAR Intents asset {asset}"))
    }

    pub async fn unique_token_for_asset(&self, asset: &Asset) -> Result<NearToken> {
        let tokens = self.tokens.read().await;
        let mut matches = tokens.iter().filter(|token| token.matches(asset));
        let token = matches
            .next()
            .cloned()
            .with_context(|| format!("unsupported NEAR Intents asset {asset}"))?;
        if matches.next().is_some() {
            bail!("NEAR Intents asset {asset} is ambiguous");
        }
        Ok(token)
    }

    pub async fn token_for_asset_id(&self, asset: &Asset, asset_id: &str) -> Result<NearToken> {
        self.tokens
            .read()
            .await
            .iter()
            .find(|token| token.matches(asset) && token.asset_id == asset_id)
            .cloned()
            .with_context(|| format!("unsupported NEAR Intents asset identity for {asset}"))
    }

    pub async fn executable_quote(&self, request: NearQuoteRequest) -> Result<NearQuote> {
        self.request_quote(NearQuoteRequest {
            dry: false,
            ..request
        })
        .await
    }

    pub async fn dry_executable_quote(&self, request: NearQuoteRequest) -> Result<NearQuote> {
        self.request_quote(NearQuoteRequest {
            dry: true,
            ..request
        })
        .await
    }

    pub async fn submit_deposit_tx(&self, tx_hash: &str, deposit_address: &str) -> Result<()> {
        self.submit_deposit_tx_with_memo(tx_hash, deposit_address, None)
            .await
    }

    pub async fn submit_deposit_tx_with_memo(
        &self,
        tx_hash: &str,
        deposit_address: &str,
        deposit_memo: Option<&str>,
    ) -> Result<()> {
        let mut body = json!({ "txHash": tx_hash, "depositAddress": deposit_address });
        if let Some(memo) = deposit_memo {
            body["depositMemo"] = json!(memo);
        }
        let mut request = self
            .client
            .post(self.endpoint("deposit/submit"))
            .json(&body);
        if let Some(jwt) = &self.jwt {
            request = request.bearer_auth(jwt);
        }
        let response = request
            .send()
            .await
            .context("submit NEAR Intents deposit transaction")?;
        ensure_success(response.status(), "submit NEAR Intents deposit transaction")?;
        Ok(())
    }

    pub async fn status(&self, deposit_address: &str) -> Result<NearSwapStatus> {
        self.status_with_memo(deposit_address, None).await
    }

    pub async fn status_with_memo(
        &self,
        deposit_address: &str,
        deposit_memo: Option<&str>,
    ) -> Result<NearSwapStatus> {
        let mut request = self
            .client
            .get(self.endpoint("status"))
            .query(&[("depositAddress", deposit_address)]);
        if let Some(deposit_memo) = deposit_memo {
            request = request.query(&[("depositMemo", deposit_memo)]);
        }
        if let Some(jwt) = &self.jwt {
            request = request.bearer_auth(jwt);
        }
        let response = request.send().await.context("fetch NEAR Intents status")?;
        ensure_success(response.status(), "fetch NEAR Intents status")?;
        let raw = response
            .json::<Value>()
            .await
            .context("decode NEAR Intents status")?;
        // 1Click reports the delivered amount under `swapDetails`, not at the
        // top level. Reading only the old shape made a SUCCESS swap look pending
        // forever and kept the other deal leg locked.
        let details = raw.get("swapDetails").unwrap_or(&Value::Null);
        Ok(NearSwapStatus {
            status: raw
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("UNKNOWN")
                .to_string(),
            output_amount: first_string(details, &["amountOut", "amount_out"])
                .or_else(|| first_string(&raw, &["amountOut", "amount_out"])),
            raw,
        })
    }

    pub async fn request_quote(&self, request: NearQuoteRequest) -> Result<NearQuote> {
        let exact_output = request.amount.asset == request.to;
        if !exact_output && request.amount.asset != request.from {
            bail!("quote amount asset must equal the origin or destination asset");
        }
        if !request.from.qualified() || !request.to.qualified() {
            bail!("NEAR Intents assets must include a blockchain location");
        }
        let pinned_ton_usdt = exact_output
            && request.origin_asset_id.is_some()
            && request.destination_asset_id.as_deref() == Some(TON_USDT_ID)
            && request.to.symbol == "USDT"
            && request.to.location.as_deref() == Some("ton");
        if pinned_ton_usdt && self.tokens.read().await.is_empty() {
            self.load_supported_tokens().await?;
        }
        let (origin_asset, origin_decimals, destination_asset, destination_decimals) = {
            let tokens = self.tokens.read().await;
            let origin = tokens
                .iter()
                .find(|token| {
                    token.matches(&request.from)
                        && request
                            .origin_asset_id
                            .as_deref()
                            .is_none_or(|asset_id| token.asset_id == asset_id)
                })
                .with_context(|| format!("unsupported NEAR Intents origin {}", request.from))?;
            let destination = tokens.iter().find(|token| {
                token.matches(&request.to)
                    && request
                        .destination_asset_id
                        .as_deref()
                        .is_none_or(|asset_id| token.asset_id == asset_id)
            });
            let (destination_id, decimals) = match destination {
                Some(token) if pinned_ton_usdt && token.decimals != Some(6) => {
                    bail!("unexpected TON USDT precision");
                }
                Some(token) => (token.asset_id.clone(), token.decimals),
                None if pinned_ton_usdt && !tokens.iter().any(|t| t.asset_id == TON_USDT_ID) => {
                    tracing::debug!("near_intents.pinned_ton_usdt_missing_from_catalog");
                    (TON_USDT_ID.to_owned(), Some(6))
                }
                None => bail!("unsupported NEAR Intents destination {}", request.to),
            };
            (
                origin.asset_id.clone(),
                origin.decimals,
                destination_id,
                decimals,
            )
        };
        let amount_decimals = if exact_output {
            destination_decimals
        } else {
            origin_decimals
        };
        let amount_value = truncate_decimal(&request.amount.value, amount_decimals)?;
        let quoted_amount = Amount::new(amount_value, request.amount.asset.clone())?;
        let atomic_amount = decimal_to_atomic(&quoted_amount.value, amount_decimals)?;
        for fee in &request.app_fees {
            if fee.recipient.trim().is_empty() {
                bail!("NEAR Intents app fee recipient cannot be empty");
            }
            if fee.fee_bps > 10_000 {
                bail!("NEAR Intents app fee must be at most 10000 basis points");
            }
        }
        let mut body = json!({
            "dry": request.dry,
            "swapType": if exact_output { "EXACT_OUTPUT" } else { "EXACT_INPUT" },
            "slippageTolerance": request.slippage_bps,
            "originAsset": origin_asset,
            "destinationAsset": destination_asset,
            "amount": atomic_amount,
            "depositType": "ORIGIN_CHAIN",
            "refundTo": request.refund_to,
            "refundType": "ORIGIN_CHAIN",
            "recipient": request.recipient,
            "recipientType": "DESTINATION_CHAIN",
            "deadline": (Utc::now() + chrono::Duration::from_std(self.quote_ttl)?).to_rfc3339(),
            "quoteWaitingTimeMs": DEFAULT_QUOTE_WAITING_TIME_MS,
        });
        let app_fees = request
            .app_fees
            .iter()
            .map(|fee| json!({"recipient": fee.recipient, "fee": fee.fee_bps}))
            .collect::<Vec<_>>();
        if !app_fees.is_empty() {
            body["appFees"] = Value::Array(app_fees);
        }
        let mut builder = self.client.post(self.endpoint("quote"));
        if let Some(jwt) = &self.jwt {
            builder = builder.bearer_auth(jwt);
        }
        let response = builder
            .json(&body)
            .send()
            .await
            .context("request NEAR Intents quote")?;
        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            let message = serde_json::from_str::<Value>(&body).ok().and_then(|body| {
                body.get("message")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            });
            if status == reqwest::StatusCode::BAD_REQUEST {
                if let Some(message) = &message {
                    if message == "Quoting for this pair is not available" {
                        tracing::debug!(%origin_asset, %destination_asset, dry=request.dry,
                            exact_output, "near_intents.pair_unavailable");
                        let pair = NearPairUnavailable {
                            from: request.from,
                            to: request.to,
                        };
                        let unavailable = QuoteUnavailable {
                            provider: "near-intents",
                            reason: pair.to_string(),
                        };
                        return Err(anyhow::Error::new(pair).context(unavailable));
                    }
                    // 1Click rejects amounts below a chain minimum (BNB, TRON)
                    // and, separately, amounts below a bridge's fixed-fee floor.
                    // Both are valid answers for this exact amount, not provider
                    // outages, so keep them retry-visible without failing the
                    // provider.
                    if message.starts_with("Temporary swap limits: minimum swap amount") {
                        return Err(QuoteUnavailable {
                            provider: "near-intents",
                            reason: message.clone(),
                        }
                        .into());
                    }
                    if let Some(minimum) =
                        message.strip_prefix("Amount is too low for bridge, try at least ")
                    {
                        let minimum = minimum.trim();
                        // The bridge floor is expressed in the quoted asset's
                        // atomic units: origin for EXACT_INPUT, destination for
                        // EXACT_OUTPUT.
                        let (decimals, asset) = if exact_output {
                            (destination_decimals, &request.to)
                        } else {
                            (origin_decimals, &request.from)
                        };
                        let formatted = match decimals {
                            Some(decimals) => atomic_to_decimal(minimum, decimals)
                                .unwrap_or_else(|_| minimum.to_string()),
                            None => minimum.to_string(),
                        };
                        return Err(QuoteUnavailable {
                            provider: "near-intents",
                            reason: format!(
                                "minimum swap amount is {formatted} {} (1Click bridge limit; {minimum} atomic units)",
                                asset.symbol
                            ),
                        }
                        .into());
                    }
                }
            }
            let detail = body.chars().take(500).collect::<String>();
            return Err(NearQuoteHttpError { status, detail }.into());
        }
        let raw = response
            .json::<Value>()
            .await
            .context("decode NEAR Intents quote")?;
        let quote_payload = raw.get("quote").cloned().unwrap_or_else(|| raw.clone());
        let input = if exact_output {
            let value = first_string(&quote_payload, &["amountIn", "amount_in"])
                .or_else(|| first_string(&raw, &["amountIn", "amount_in"]))
                .context("NEAR Intents exact-output quote has no input amount")?;
            let value = origin_decimals
                .map(|decimals| atomic_to_decimal(&value, decimals))
                .transpose()?
                .unwrap_or(value);
            Amount::new(value, request.from.clone())?
        } else {
            Amount::new(quoted_amount.value, request.from.clone())?
        };
        let mut quote = parse_near_quote_with_decimals(
            quote_payload,
            request.from,
            request.to,
            input,
            request.dry,
            destination_decimals,
            origin_decimals,
        )?;
        quote.raw = raw;
        Ok(quote)
    }

    pub fn endpoint(&self, path: &str) -> String {
        let base = self
            .base_url
            .strip_suffix("/v0")
            .unwrap_or(&self.base_url)
            .trim_end_matches('/');
        format!("{base}/v0/{path}")
    }
}

#[async_trait]
impl QuoteProvider for NearIntentsProvider {
    async fn quote(&self, from: Asset, to: Asset, amount: Amount) -> Result<NearQuote> {
        let recipient = Self::preview_address(
            &self.quote_recipients,
            self.quote_recipient.as_deref(),
            &to,
            "recipient",
        )?;
        let refund_to = Self::preview_address(
            &self.quote_refunds,
            self.quote_refund_to.as_deref(),
            &from,
            "refund address",
        )?;
        let request = NearQuoteRequest {
            from: from.clone(),
            to,
            origin_asset_id: None,
            destination_asset_id: None,
            amount,
            recipient,
            refund_to,
            slippage_bps: self.slippage_bps,
            app_fees: Vec::new(),
            dry: true,
        };
        self.request_quote(request).await
    }
}

#[async_trait]
impl PublicRouteProvider for NearIntentsProvider {
    fn name(&self) -> &str {
        "near-intents"
    }

    fn supports_pair(&self, from: &Asset, to: &Asset) -> bool {
        Self::preview_address(
            &self.quote_refunds,
            self.quote_refund_to.as_deref(),
            from,
            "refund address",
        )
        .is_ok()
            && Self::preview_address(
                &self.quote_recipients,
                self.quote_recipient.as_deref(),
                to,
                "recipient",
            )
            .is_ok()
    }

    async fn supported_assets(&self) -> Vec<Asset> {
        let cached = self.tokens.read().await.clone();
        let tokens = if cached.is_empty() {
            match self.load_supported_tokens().await {
                Ok(tokens) => tokens,
                Err(error) => {
                    tracing::warn!(%error, "NEAR Intents token catalog is unavailable");
                    Vec::new()
                }
            }
        } else {
            cached
        };
        tokens
            .iter()
            .filter_map(|token| token.asset().ok())
            .collect()
    }

    async fn quote(&self, from: Asset, to: Asset, amount: Amount) -> Result<PublicRouteQuote> {
        let quote = QuoteProvider::quote(self, from, to, amount).await?;
        Ok(PublicRouteQuote {
            provider: self.name().to_string(),
            quote_id: None,
            description: None,
            source_url: None,
            from: quote.from.clone(),
            to: quote.to.clone(),
            input: quote.input,
            output: quote.output,
            fees: quote.fee.into_iter().collect(),
            expires_at: quote.expires_at,
            path: vec![quote.from, quote.to],
        })
    }
}
