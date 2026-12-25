use std::collections::BTreeMap;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use async_trait::async_trait;
use futures::{stream, StreamExt};
use hmac::{Hmac, Mac};
use reqwest::{Client, Method};
use serde_json::{Number, Value};
use sha2::Sha512;

use crate::p2p::futures::{FuturesTicker, PerpetualMarketSource};
use crate::p2p::service::{
    Advertiser, P2pOffer, P2pOfferMarket, P2pSearchQuery, P2pSide, P2pSource,
};
use crate::p2p::spot::{CryptoMarketSource, CryptoTicker};
use crate::provider_adapter::{
    environment_variable, MarketAdapterConfig, OfferMapping, P2pAdapterConfig, P2pAdapterMarket,
    P2pOperation, RateTableConfig, ValueCondition,
};
use crate::providers::{ProviderAdapterRecord, ProviderExchangeMethod};
use crate::route_engine::canonical_network_id;

pub(crate) struct DeclarativeP2pSource {
    client: Client,
    slug: String,
    source_url: String,
    display_name: String,
    config: P2pAdapterConfig,
}

impl DeclarativeP2pSource {
    pub(crate) fn from_record(client: Client, record: &ProviderAdapterRecord) -> Option<Self> {
        let config = record.config.as_ref()?.p2p.clone()?;
        let method = match config.market {
            P2pAdapterMarket::P2p => ProviderExchangeMethod::P2p,
            P2pAdapterMarket::DirectExchange => ProviderExchangeMethod::Exchanger,
        };
        record.supports(method).then(|| Self {
            client,
            slug: record.slug.clone(),
            source_url: record.source_url.clone(),
            display_name: record.display_name.clone(),
            config,
        })
    }

    fn operation(&self, side: P2pSide) -> Result<&P2pOperation> {
        match side {
            P2pSide::BuyCrypto => self.config.buy.as_ref(),
            P2pSide::SellCrypto => self.config.sell.as_ref(),
        }
        .ok_or_else(|| anyhow!("{} does not support this operation", self.slug))
    }

    fn supports_fiat(&self, fiat: &str) -> bool {
        self.config.supports_fiat(fiat)
    }

    pub(crate) fn supports_query(&self, query: &P2pSearchQuery) -> bool {
        self.supports_fiat(&query.fiat)
            && self.config.supports_asset(&query.asset)
            && !query.amount.is_some_and(|amount| {
                self.config
                    .default_min_fiat
                    .is_some_and(|minimum| amount < minimum)
                    || self
                        .config
                        .default_max_fiat
                        .is_some_and(|maximum| amount > maximum)
            })
            && self.operation(query.side).is_ok()
    }

    fn template_values<'a>(
        &'a self,
        query: &'a P2pSearchQuery,
        operation: &P2pOperation,
    ) -> Result<TemplateValues<'a>> {
        let asset = self
            .config
            .asset_codes
            .get(&query.asset)
            .map(String::as_str)
            .unwrap_or(&query.asset);
        let amount = match operation.amount_mode.as_str() {
            "query_or_empty" => query.amount,
            "fiat_probe" => query.amount.or(self.config.fiat_probe_amount),
            "asset_probe" => query.asset_amount.or(self.config.asset_probe_amount),
            mode => bail!("unsupported amount mode `{mode}`"),
        };
        Ok(TemplateValues {
            fiat: &query.fiat,
            asset,
            amount,
            limit: self.config.page_size.unwrap_or_else(|| {
                self.config
                    .max_results
                    .as_ref()
                    .map_or(query.fetch_limit(), |limit| {
                        limit.request_limit(query.fetch_limit())
                    })
            }),
            page: 1,
        })
    }

    fn into_offer(
        &self,
        item: &Value,
        query: &P2pSearchQuery,
        mapping: &OfferMapping,
    ) -> Result<P2pOffer> {
        let operation = self.operation(query.side)?;
        for condition in &operation.item_conditions {
            if !condition_matches(item, condition) {
                bail!("unexpected P2P ad field at {}", condition.pointer);
            }
        }
        let fiat = optional_string(item, mapping.fiat_pointer.as_deref())
            .unwrap_or_else(|| query.fiat.clone());
        let remote_asset = optional_string(item, mapping.asset_pointer.as_deref())
            .unwrap_or_else(|| query.asset.clone());
        let asset = self
            .config
            .asset_codes
            .iter()
            .find_map(|(canonical, remote)| (remote == &remote_asset).then(|| canonical.clone()))
            .unwrap_or(remote_asset);
        let network = optional_string(item, mapping.network_pointer.as_deref())
            .or_else(|| mapping.network.clone())
            .or_else(|| mapping.network_by_asset.get(&query.asset).cloned())
            .map(|network| canonical_network_id(&network));
        let input_amount = self.template_values(query, operation)?.amount;
        let price = mapped_price(item, mapping, query.side, input_amount)?;
        let available_asset = mapped_number_string(
            item,
            mapping.available_asset_pointer.as_deref(),
            self.config.default_available_asset,
            "available asset",
        )?;
        let min_fiat = mapped_number_string(
            item,
            mapping.min_fiat_pointer.as_deref(),
            self.config.default_min_fiat,
            "minimum fiat",
        )?;
        let max_fiat = mapped_number_string(
            item,
            mapping.max_fiat_pointer.as_deref(),
            self.config.default_max_fiat,
            "maximum fiat",
        )?;
        let advertiser_id = optional_string(item, mapping.advertiser_id_pointer.as_deref());
        let user_type = if self.config.market == P2pAdapterMarket::DirectExchange {
            Some("service".into())
        } else {
            optional_string(item, mapping.advertiser_user_type_pointer.as_deref())
        };
        let is_merchant = mapping.merchant_default
            || mapping
                .merchant_conditions
                .iter()
                .any(|condition| condition_matches(item, condition));
        let is_verified = mapping.verified_default
            || (mapping.verified_from_merchant && is_merchant)
            || mapping
                .verified_conditions
                .iter()
                .any(|condition| condition_matches(item, condition));
        let variables = LinkVariables {
            fiat: &fiat,
            asset: &asset,
            side: query.side,
        };
        let advertiser_profile_template = if is_merchant {
            mapping.merchant_profile_url_template.as_deref()
        } else {
            None
        }
        .or(mapping.advertiser_profile_url_template.as_deref());
        let advertiser_profile_url = advertiser_profile_template
            .map(|template| render_link(template, item, &variables))
            .transpose()?;
        let source_url = mapping
            .source_url_template
            .as_deref()
            .map(|template| render_link(template, item, &variables))
            .transpose()?
            .unwrap_or_else(|| self.source_url.clone());

        Ok(P2pOffer {
            market: match self.config.market {
                P2pAdapterMarket::P2p => P2pOfferMarket::P2p,
                P2pAdapterMarket::DirectExchange => P2pOfferMarket::DirectExchange,
            },
            source: self.slug.clone(),
            ad_id: optional_string(item, mapping.ad_id_pointer.as_deref()).unwrap_or_else(|| {
                format!("{}-{}-{}-{}", self.slug, side_name(query.side), fiat, asset)
            }),
            side: query.side,
            fiat,
            asset,
            network,
            price,
            available_asset,
            min_fiat,
            max_fiat,
            payment_methods: payment_methods(item, mapping),
            pay_time_limit_minutes: optional_u64(item, mapping.pay_time_limit_pointer.as_deref())
                .and_then(|value| u32::try_from(value).ok()),
            advertiser: Advertiser {
                id: advertiser_id,
                nickname: optional_string(item, mapping.advertiser_nickname_pointer.as_deref())
                    .unwrap_or_else(|| self.display_name.clone()),
                user_type,
                is_merchant,
                is_verified,
                completed_orders_30d: optional_u64(
                    item,
                    mapping.completed_orders_pointer.as_deref(),
                ),
                completion_rate_30d: optional_rate(
                    item,
                    mapping.completion_rate_pointer.as_deref(),
                ),
                positive_rate: optional_rate(item, mapping.positive_rate_pointer.as_deref()),
            },
            advertiser_profile_url,
            source_url,
            source_url_is_exact: mapping.source_url_is_exact,
        })
    }

    fn rate_table_offer(
        &self,
        response: &Value,
        query: &P2pSearchQuery,
        table: &RateTableConfig,
    ) -> Result<Option<P2pOffer>> {
        let remote_fiat = table
            .fiat_codes
            .get(&query.fiat)
            .map(String::as_str)
            .unwrap_or(&query.fiat);
        let fiat_rate = response
            .pointer(&table.fiat_items_pointer)
            .and_then(Value::as_array)
            .and_then(|items| {
                items.iter().find_map(|item| {
                    (optional_string(item, Some(&table.fiat_code_pointer)).as_deref()
                        == Some(remote_fiat))
                    .then(|| required_number(item, &table.fiat_rate_pointer, "fiat rate"))
                })
            })
            .transpose()?;
        let asset_index = response
            .pointer(&table.asset_items_pointer)
            .and_then(Value::as_array)
            .and_then(|items| {
                items.iter().position(|item| {
                    optional_string(item, Some(&table.asset_code_pointer)).as_deref()
                        == Some(query.asset.as_str())
                })
            });
        let asset_rate = asset_index
            .and_then(|index| {
                response
                    .pointer(&table.asset_rates_pointer)
                    .and_then(Value::as_array)
                    .and_then(|rates| rates.get(index))
                    .and_then(value_number)
            })
            .filter(|rate| rate.is_finite() && *rate > 0.0);
        let Some(price) = fiat_rate
            .zip(asset_rate)
            .map(|(fiat_rate, asset_rate)| fiat_rate * asset_rate)
            .filter(|price| price.is_finite() && *price > 0.0)
        else {
            return Ok(None);
        };

        Ok(Some(P2pOffer {
            market: P2pOfferMarket::DirectExchange,
            source: self.slug.clone(),
            ad_id: format!(
                "{}-{}-{}-{}",
                self.slug,
                side_name(query.side),
                query.fiat,
                query.asset
            ),
            side: query.side,
            fiat: query.fiat.clone(),
            asset: query.asset.clone(),
            network: None,
            price: number_to_string(price),
            available_asset: number_to_string(
                self.config
                    .default_available_asset
                    .unwrap_or(1_000_000_000.0),
            ),
            min_fiat: number_to_string(self.config.default_min_fiat.unwrap_or(1.0)),
            max_fiat: number_to_string(self.config.default_max_fiat.unwrap_or(1_000_000_000.0)),
            payment_methods: Vec::new(),
            pay_time_limit_minutes: None,
            advertiser: Advertiser {
                id: None,
                nickname: self.display_name.clone(),
                user_type: Some("service".into()),
                is_merchant: true,
                is_verified: true,
                completed_orders_30d: None,
                completion_rate_30d: None,
                positive_rate: None,
            },
            advertiser_profile_url: None,
            source_url: table
                .source_url
                .clone()
                .unwrap_or_else(|| self.source_url.clone()),
            source_url_is_exact: false,
        }))
    }
}

#[async_trait]
impl P2pSource for DeclarativeP2pSource {
    fn name(&self) -> &str {
        &self.slug
    }

    fn market(&self) -> P2pOfferMarket {
        match self.config.market {
            P2pAdapterMarket::P2p => P2pOfferMarket::P2p,
            P2pAdapterMarket::DirectExchange => P2pOfferMarket::DirectExchange,
        }
    }

    fn timeout(&self, _default: Duration) -> Duration {
        Duration::from_millis(self.config.timeout_ms)
    }

    async fn search(&self, query: &P2pSearchQuery) -> Result<Vec<P2pOffer>> {
        if !self.supports_query(query) {
            return Ok(Vec::new());
        }

        let operation = self.operation(query.side)?;
        let values = self.template_values(query, operation)?;
        let endpoint_template = operation
            .endpoint
            .as_deref()
            .unwrap_or(&self.config.endpoint);
        if let Some(table) = &self.config.rate_table {
            let endpoint = render_request_string(endpoint_template, &values);
            let response = send_json(
                &self.client,
                &self.config.method,
                &endpoint,
                &self.config.headers,
                self.config.auth.as_ref(),
                &operation.query,
                operation.request_json.as_deref(),
                &values,
                &self.slug,
            )
            .await?;
            validate_response(
                &response,
                operation.success_pointer.as_deref(),
                operation.success_value.as_deref(),
                operation.success_missing_allowed,
                operation.error_pointer.as_deref(),
                &self.slug,
            )?;
            return self
                .rate_table_offer(&response, query, table)
                .map(|offer| offer.into_iter().collect());
        }
        let mapping = operation
            .offer
            .as_ref()
            .or(self.config.offer.as_ref())
            .ok_or_else(|| anyhow!("{} has no offer mapping for this operation", self.slug))?;
        let request_templates = operation
            .request_json
            .iter()
            .chain(operation.request_json_variants.iter())
            .map(String::as_str)
            .collect::<Vec<_>>();
        let request_templates = if request_templates.is_empty() {
            vec![None]
        } else {
            request_templates.into_iter().map(Some).collect()
        };
        let mut offers = Vec::new();
        let mut first_error = None;
        let mut skipped = 0;
        let wanted = self
            .config
            .max_results
            .as_ref()
            .map_or(query.fetch_limit(), |limit| {
                limit.item_limit(query.fetch_limit())
            });
        for request_json in request_templates {
            let template_start = offers.len();
            let pages = self
                .config
                .page_size
                .map_or(1, |size| wanted.min(query.fetch_limit()).div_ceil(size));
            // Pages are independent reads, so a few fetch at once; `buffered`
            // keeps them in page order.
            let fetched = stream::iter(1..=pages)
                .map(|page| {
                    let page_values = TemplateValues { page, ..values };
                    async move {
                        let endpoint = render_request_string(endpoint_template, &page_values);
                        let response = send_json(
                            &self.client,
                            &self.config.method,
                            &endpoint,
                            &self.config.headers,
                            self.config.auth.as_ref(),
                            &operation.query,
                            request_json,
                            &page_values,
                            &self.slug,
                        )
                        .await?;
                        validate_response(
                            &response,
                            operation.success_pointer.as_deref(),
                            operation.success_value.as_deref(),
                            operation.success_missing_allowed,
                            operation.error_pointer.as_deref(),
                            &self.slug,
                        )?;
                        Ok::<_, anyhow::Error>((page_values.limit, response))
                    }
                })
                .buffered(PAGE_CONCURRENCY);
            tokio::pin!(fetched);
            while let Some(result) = fetched.next().await {
                let (limit, response) = result?;
                let items = response_items(&response, operation.items_pointer.as_deref())?;
                let count = items.len();
                // Rapira can mix null quantities with usable ads on the same page.
                // Count only successfully mapped offers against the result limit.
                for item in items {
                    if offers.len() - template_start >= wanted {
                        break;
                    }
                    match self.into_offer(item, query, mapping) {
                        Ok(offer) => offers.push(offer),
                        // Direct exchanger snapshots must be complete before caching.
                        Err(error) if self.config.market == P2pAdapterMarket::DirectExchange => {
                            return Err(error);
                        }
                        Err(error) => {
                            first_error.get_or_insert(error);
                            skipped += 1;
                        }
                    }
                }
                if offers.len() - template_start >= wanted || count < limit {
                    break;
                }
            }
        }
        if let Some(error) = first_error {
            // A broken mapping must still surface as a source failure.
            if offers.is_empty() {
                return Err(error);
            }
            tracing::debug!(
                source = %self.slug, asset = %query.asset, fiat = %query.fiat, side = ?query.side,
                skipped, accepted = offers.len(), %error, "p2p.offers.skipped_invalid"
            );
        }
        Ok(offers)
    }
}

/// Pages of one provider fetched at a time; enough to hide latency without
/// tripping per-provider rate limits.
const PAGE_CONCURRENCY: usize = 4;

pub(crate) struct DeclarativeMarketSource {
    client: Client,
    slug: String,
    config: MarketAdapterConfig,
}

impl DeclarativeMarketSource {
    pub(crate) fn from_record(client: Client, record: &ProviderAdapterRecord) -> Option<Self> {
        let config = record.config.as_ref()?.market.clone()?;
        record
            .supports(ProviderExchangeMethod::Exchanger)
            .then(|| Self {
                client,
                slug: record.slug.clone(),
                config,
            })
    }

    pub(crate) fn from_futures_record(
        client: Client,
        record: &ProviderAdapterRecord,
    ) -> Option<Self> {
        let config = record.config.as_ref()?.futures.clone()?;
        record
            .supports(ProviderExchangeMethod::Exchanger)
            .then(|| Self {
                client,
                slug: record.slug.clone(),
                config,
            })
    }
}

#[async_trait]
impl CryptoMarketSource for DeclarativeMarketSource {
    fn name(&self) -> &str {
        &self.slug
    }

    fn timeout(&self, _default: Duration) -> Duration {
        Duration::from_millis(self.config.timeout_ms)
    }

    async fn tickers(&self) -> Result<Vec<CryptoTicker>> {
        if self.config.symbols.is_empty() {
            return self.fetch_tickers("").await;
        }
        // Dropping this stream cancels all HTTP requests; no detached tasks survive
        // the source timeout. Divide its budget across bounded batches.
        let batches = self.config.symbols.len().div_ceil(4) as u64;
        let request_timeout = Duration::from_millis(self.config.timeout_ms / (batches + 1));
        let requests = self
            .config
            .symbols
            .iter()
            .map(|symbol| async move {
                tokio::time::timeout(request_timeout, self.fetch_tickers(symbol))
                    .await
                    .with_context(|| format!("{} market {symbol} timed out", self.slug))?
            })
            .collect::<Vec<_>>();
        let results = stream::iter(requests)
            .buffer_unordered(4)
            .collect::<Vec<_>>()
            .await;
        let mut tickers = Vec::new();
        let mut failures = 0;
        for result in results {
            match result {
                Ok(quotes) => tickers.extend(quotes),
                Err(error) => {
                    failures += 1;
                    tracing::warn!(provider = %self.slug, error = %error, "spot snapshot unavailable");
                }
            }
        }
        if failures == self.config.symbols.len() {
            bail!("{}: all market snapshots failed", self.slug);
        }
        Ok(tickers)
    }
}

impl DeclarativeMarketSource {
    async fn fetch_tickers(&self, requested_symbol: &str) -> Result<Vec<CryptoTicker>> {
        let values = TemplateValues {
            fiat: "",
            asset: requested_symbol,
            amount: None,
            limit: 100,
            page: 1,
        };
        let response = send_json(
            &self.client,
            &self.config.method,
            &self.config.endpoint,
            &self.config.headers,
            None,
            &self.config.query,
            self.config.request_json.as_deref(),
            &values,
            &self.slug,
        )
        .await?;
        validate_response(
            &response,
            self.config.success_pointer.as_deref(),
            self.config.success_value.as_deref(),
            self.config.success_missing_allowed,
            self.config.error_pointer.as_deref(),
            &self.slug,
        )?;
        let tickers = response_items(&response, self.config.items_pointer.as_deref())?
            .into_iter()
            .filter_map(|item| {
                let mut symbol =
                    required_string(item, &self.config.symbol_pointer, "symbol").ok()?;
                if let Some(suffix) = &self.config.symbol_suffix_remove {
                    symbol = symbol.strip_suffix(suffix).unwrap_or(&symbol).to_owned();
                }
                if let Some(remove) = &self.config.symbol_remove {
                    symbol = symbol.replace(remove, "");
                }
                let bid = required_number(item, &self.config.bid_pointer, "bid").ok()?;
                let ask = required_number(item, &self.config.ask_pointer, "ask").ok()?;
                (bid > 0.0
                    && ask >= bid
                    && (requested_symbol.is_empty() || symbol == requested_symbol))
                    .then(|| CryptoTicker {
                        symbol: self
                            .config
                            .symbol_aliases
                            .get(&symbol)
                            .cloned()
                            .unwrap_or(symbol),
                        bid,
                        ask,
                    })
            })
            .collect::<Vec<_>>();
        Ok(tickers)
    }
}

#[async_trait]
impl PerpetualMarketSource for DeclarativeMarketSource {
    fn name(&self) -> &str {
        &self.slug
    }

    fn timeout(&self, _default: Duration) -> Duration {
        Duration::from_millis(self.config.timeout_ms)
    }

    async fn perpetual_tickers(&self) -> Result<Vec<FuturesTicker>> {
        self.fetch_tickers("").await.map(|tickers| {
            tickers
                .into_iter()
                .map(|ticker| FuturesTicker {
                    symbol: ticker.symbol,
                    bid: ticker.bid,
                    ask: ticker.ask,
                })
                .collect()
        })
    }
}

#[derive(Clone, Copy)]
struct TemplateValues<'a> {
    fiat: &'a str,
    asset: &'a str,
    amount: Option<f64>,
    limit: usize,
    page: usize,
}

async fn send_json(
    client: &Client,
    method: &str,
    endpoint: &str,
    headers: &BTreeMap<String, String>,
    auth: Option<&crate::provider_adapter::HmacAuthConfig>,
    query: &BTreeMap<String, String>,
    request_json: Option<&str>,
    values: &TemplateValues<'_>,
    source: &str,
) -> Result<Value> {
    let method = Method::from_bytes(method.as_bytes()).context("invalid Providerfile method")?;
    let mut request = client.request(method, endpoint);
    for (name, value) in headers {
        let value = if let Some(variable) = environment_variable(value) {
            std::env::var(variable)
                .with_context(|| format!("{source} requires environment variable `{variable}`"))?
        } else {
            value.clone()
        };
        request = request.header(name, value);
    }
    if !query.is_empty() {
        let query = query
            .iter()
            .map(|(key, value)| (key, render_request_string(value, values)))
            .collect::<Vec<_>>();
        request = request.query(&query);
    }
    let mut request_body = None;
    if let Some(template) = request_json {
        let mut body: Value = serde_json::from_str(template)
            .with_context(|| format!("invalid request template for {source}"))?;
        render_request_json(&mut body, values)?;
        request = request.json(&body);
        request_body = Some(body);
    }
    if let Some(auth) = auth {
        let public_key = std::env::var(&auth.public_key_env).with_context(|| {
            format!(
                "{source} requires environment variable `{}`",
                auth.public_key_env
            )
        })?;
        let private_key = std::env::var(&auth.private_key_env).with_context(|| {
            format!(
                "{source} requires environment variable `{}`",
                auth.private_key_env
            )
        })?;
        let timestamp = chrono::Utc::now().timestamp().to_string();
        let body = request_body
            .as_ref()
            .map(serde_json::to_vec)
            .transpose()
            .context("failed to serialize authenticated request body")?
            .unwrap_or_default();
        let mut mac = Hmac::<Sha512>::new_from_slice(private_key.as_bytes())
            .map_err(|_| anyhow!("invalid HMAC key for {source}"))?;
        mac.update(timestamp.as_bytes());
        mac.update(&body);
        let signature = crate::core::hex::to_hex(&mac.finalize().into_bytes());
        request = request
            .header(&auth.public_key_header, public_key)
            .header(&auth.timestamp_header, timestamp)
            .header(&auth.signature_header, signature);
    }
    let response = request
        .send()
        .await
        .with_context(|| format!("{source} request failed"))?;
    let status = response.status();
    let bytes = response
        .bytes()
        .await
        .with_context(|| format!("cannot read {source} response"))?;
    let body: Value = serde_json::from_slice(&bytes)
        .with_context(|| format!("{source} returned invalid JSON with HTTP {status}"))?;
    if !status.is_success() {
        bail!("{source} returned HTTP {status}: {}", compact_json(&body));
    }
    Ok(body)
}

fn render_request_json(value: &mut Value, values: &TemplateValues<'_>) -> Result<()> {
    match value {
        Value::String(template) if template == "{{amount_number}}" => {
            let amount = values
                .amount
                .ok_or_else(|| anyhow!("numeric amount placeholder has no value"))?;
            *value = Value::Number(
                Number::from_f64(amount).ok_or_else(|| anyhow!("amount is not finite"))?,
            );
        }
        Value::String(template) if template == "{{limit_number}}" => {
            *value = Value::Number(Number::from(values.limit));
        }
        Value::String(template) if template == "{{page_number}}" => {
            *value = Value::Number(Number::from(values.page));
        }
        Value::String(template) => *template = render_request_string(template, values),
        Value::Array(values_json) => {
            for value in values_json {
                render_request_json(value, values)?;
            }
        }
        Value::Object(values_json) => {
            for value in values_json.values_mut() {
                render_request_json(value, values)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn render_request_string(template: &str, values: &TemplateValues<'_>) -> String {
    if !template.contains("{{") {
        return template.to_owned();
    }
    let amount = values.amount.map(number_to_string);
    let limit = values.limit.to_string();
    let page = values.page.to_string();
    let replacement = |placeholder: &str| -> Option<&str> {
        Some(match placeholder {
            "{{fiat}}" => values.fiat,
            "{{asset}}" => values.asset,
            "{{amount}}" | "{{amount_number}}" => amount.as_deref().unwrap_or(""),
            "{{limit}}" | "{{limit_number}}" => &limit,
            "{{page}}" | "{{page_number}}" => &page,
            _ => return None,
        })
    };

    let mut out = String::with_capacity(template.len() + 16);
    let mut cursor = 0;
    while let Some(start) = template[cursor..].find("{{").map(|offset| cursor + offset) {
        let Some(end) = template[start..]
            .find("}}")
            .map(|offset| start + offset + 2)
        else {
            break;
        };
        match replacement(&template[start..end]) {
            Some(value) => {
                out.push_str(&template[cursor..start]);
                out.push_str(value);
                cursor = end;
            }
            // An unknown placeholder is literal text; keep scanning after it.
            None => {
                out.push_str(&template[cursor..end]);
                cursor = end;
            }
        }
    }
    out.push_str(&template[cursor..]);
    out
}

fn validate_response(
    response: &Value,
    success_pointer: Option<&str>,
    success_value: Option<&str>,
    success_missing_allowed: bool,
    error_pointer: Option<&str>,
    source: &str,
) -> Result<()> {
    let Some(pointer) = success_pointer else {
        return Ok(());
    };
    let expected = success_value.expect("validated success pair");
    let actual = response.pointer(pointer).and_then(scalar_string);
    if actual.is_none() && success_missing_allowed {
        return Ok(());
    }
    let actual = actual.unwrap_or_default();
    if actual == expected {
        return Ok(());
    }
    let error = error_pointer
        .and_then(|pointer| response.pointer(pointer))
        .and_then(scalar_string)
        .unwrap_or_else(|| compact_json(response));
    bail!("{source} response condition failed ({actual} != {expected}): {error}")
}

fn response_items<'a>(response: &'a Value, pointer: Option<&str>) -> Result<Vec<&'a Value>> {
    let value = pointer
        .map(|pointer| {
            response
                .pointer(pointer)
                .ok_or_else(|| anyhow!("response does not contain `{pointer}`"))
        })
        .transpose()?
        .unwrap_or(response);
    match value {
        Value::Null => Ok(Vec::new()),
        Value::Array(items) => Ok(items.iter().collect()),
        Value::Object(_) => Ok(vec![value]),
        _ => bail!("configured items value is neither an object nor an array"),
    }
}

fn mapped_price(
    item: &Value,
    mapping: &OfferMapping,
    side: P2pSide,
    input_amount: Option<f64>,
) -> Result<String> {
    let mut price = if let Some(pointer) = mapping.price_pointer.as_deref() {
        required_number(item, pointer, "price")?
    } else {
        let fiat = required_number(
            item,
            mapping
                .fiat_amount_pointer
                .as_deref()
                .expect("validated fiat amount pointer"),
            "fiat amount",
        )?;
        let asset = required_number(
            item,
            mapping
                .asset_amount_pointer
                .as_deref()
                .expect("validated asset amount pointer"),
            "asset amount",
        )?;
        fiat / asset
    };
    if mapping.price_inverted {
        price = 1.0 / price;
    }
    if let Some(pointer) = mapping.output_fee_pointer.as_deref() {
        let fee = required_number(item, pointer, "output fee")?;
        if fee < 0.0 {
            bail!("mapped output fee must not be negative");
        }
        let input = input_amount
            .filter(|amount| amount.is_finite() && *amount > 0.0)
            .ok_or_else(|| anyhow!("an input amount is required to apply the output fee"))?;
        let net_output = match side {
            P2pSide::BuyCrypto => input / price - fee,
            P2pSide::SellCrypto => input * price - fee,
        };
        if !net_output.is_finite() || net_output <= 0.0 {
            bail!("mapped output fee consumes the quoted output");
        }
        price = match side {
            P2pSide::BuyCrypto => input / net_output,
            P2pSide::SellCrypto => net_output / input,
        };
    }
    if !price.is_finite() || price <= 0.0 {
        bail!("mapped price is not a positive finite number");
    }
    Ok(number_to_string(price))
}

fn mapped_number_string(
    item: &Value,
    pointer: Option<&str>,
    fallback: Option<f64>,
    field: &str,
) -> Result<String> {
    if let Some(value) = pointer.and_then(|pointer| item.pointer(pointer)) {
        let number = value_number(value).ok_or_else(|| anyhow!("invalid {field}"))?;
        return Ok(number_to_string(number));
    }
    fallback
        .map(number_to_string)
        .ok_or_else(|| anyhow!("missing {field}"))
}

fn payment_methods(item: &Value, mapping: &OfferMapping) -> Vec<String> {
    let Some(value) = mapping
        .payment_methods_pointer
        .as_deref()
        .and_then(|pointer| item.pointer(pointer))
    else {
        return Vec::new();
    };
    let values = value
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_else(|| std::slice::from_ref(value));
    values
        .iter()
        .flat_map(|value| {
            if let Some(value) = scalar_string(value).filter(|value| !value.is_empty()) {
                // Several venues, including MEXC, return opaque payment
                // method IDs as one comma-separated scalar (`"1,12,14"`).
                // Keep named methods intact, but expose numeric IDs
                // individually so unknown-method matching can recognize them.
                if value.contains(',') {
                    let parts = value
                        .split(',')
                        .map(str::trim)
                        .filter(|part| !part.is_empty())
                        .collect::<Vec<_>>();
                    if !parts.is_empty()
                        && parts
                            .iter()
                            .all(|part| part.bytes().all(|byte| byte.is_ascii_digit()))
                    {
                        return parts.into_iter().map(str::to_owned).collect::<Vec<_>>();
                    }
                }
                return vec![value];
            }
            mapping
                .payment_method_value_pointer
                .as_deref()
                .and_then(|pointer| value.pointer(pointer))
                .and_then(scalar_string)
                .filter(|value| !value.is_empty())
                .or_else(|| {
                    mapping
                        .payment_method_fallback_pointer
                        .as_deref()
                        .and_then(|pointer| value.pointer(pointer))
                        .and_then(scalar_string)
                        .filter(|value| !value.is_empty())
                })
                .into_iter()
                .collect::<Vec<_>>()
        })
        .collect()
}

fn condition_matches(item: &Value, condition: &ValueCondition) -> bool {
    let Some(value) = item.pointer(&condition.pointer) else {
        return false;
    };
    match condition.operator.as_str() {
        "truthy" => match value {
            Value::Bool(value) => *value,
            Value::Number(value) => value.as_f64().is_some_and(|value| value != 0.0),
            Value::String(value) => matches!(value.to_ascii_lowercase().as_str(), "true" | "1"),
            _ => false,
        },
        "non_empty" => match value {
            Value::String(value) => !value.is_empty(),
            Value::Array(value) => !value.is_empty(),
            Value::Object(value) => !value.is_empty(),
            Value::Null => false,
            _ => true,
        },
        "equals" => scalar_string(value).as_deref() == condition.value.as_deref(),
        "equals_ci" => scalar_string(value)
            .zip(condition.value.clone())
            .is_some_and(|(actual, expected)| actual.eq_ignore_ascii_case(&expected)),
        "not_equals" => scalar_string(value).as_deref() != condition.value.as_deref(),
        "not_equals_ci" => scalar_string(value)
            .zip(condition.value.clone())
            .is_some_and(|(actual, expected)| !actual.eq_ignore_ascii_case(&expected)),
        _ => false,
    }
}

struct LinkVariables<'a> {
    fiat: &'a str,
    asset: &'a str,
    side: P2pSide,
}

fn render_link(template: &str, item: &Value, variables: &LinkVariables<'_>) -> Result<String> {
    let mut rendered = template
        .replace("{{fiat}}", variables.fiat)
        .replace("{{asset}}", variables.asset)
        .replace("{{fiat_lower}}", &variables.fiat.to_ascii_lowercase())
        .replace("{{asset_lower}}", &variables.asset.to_ascii_lowercase())
        .replace("{{side}}", side_name(variables.side));
    while let Some(start) = rendered.find("{{item:") {
        let after_start = start + "{{item:".len();
        let end = rendered[after_start..]
            .find("}}")
            .map(|end| after_start + end)
            .ok_or_else(|| anyhow!("unclosed item placeholder in URL template"))?;
        let pointer = &rendered[after_start..end];
        let value = item
            .pointer(pointer)
            .and_then(scalar_string)
            .ok_or_else(|| anyhow!("URL template pointer `{pointer}` is missing"))?;
        rendered.replace_range(start..end + 2, &value);
    }
    Ok(rendered)
}

fn side_name(side: P2pSide) -> &'static str {
    match side {
        P2pSide::BuyCrypto => "buy",
        P2pSide::SellCrypto => "sell",
    }
}

fn optional_string(item: &Value, pointer: Option<&str>) -> Option<String> {
    pointer
        .and_then(|pointer| item.pointer(pointer))
        .and_then(scalar_string)
        .filter(|value| !value.is_empty())
}

fn required_string(item: &Value, pointer: &str, field: &str) -> Result<String> {
    item.pointer(pointer)
        .and_then(scalar_string)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| anyhow!("missing or invalid {field} at `{pointer}`"))
}

fn required_number(item: &Value, pointer: &str, field: &str) -> Result<f64> {
    item.pointer(pointer)
        .and_then(value_number)
        .filter(|value| value.is_finite())
        .ok_or_else(|| anyhow!("missing or invalid {field} at `{pointer}`"))
}

fn optional_u64(item: &Value, pointer: Option<&str>) -> Option<u64> {
    let value = pointer.and_then(|pointer| item.pointer(pointer))?;
    value
        .as_u64()
        .or_else(|| value.as_str()?.parse::<u64>().ok())
}

fn optional_rate(item: &Value, pointer: Option<&str>) -> Option<f64> {
    let mut value = pointer
        .and_then(|pointer| item.pointer(pointer))
        .and_then(value_number)?;
    if value > 1.0 {
        value /= 100.0;
    }
    (0.0..=1.0).contains(&value).then_some(value)
}

fn value_number(value: &Value) -> Option<f64> {
    value.as_f64().or_else(|| {
        value
            .as_str()?
            .trim()
            .trim_end_matches('%')
            .parse::<f64>()
            .ok()
    })
}

fn scalar_string(value: &Value) -> Option<String> {
    match value {
        Value::String(value) => Some(value.clone()),
        Value::Number(value) => Some(value.to_string()),
        Value::Bool(value) => Some(value.to_string()),
        _ => None,
    }
}

fn number_to_string(value: f64) -> String {
    value.to_string()
}

fn compact_json(value: &Value) -> String {
    value.to_string().chars().take(500).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::p2p::service::PaymentMethodMatch;
    use crate::provider_adapter::ProviderAdapters;
    use serde_json::json;

    #[test]
    fn render_request_string_matches_sequential_replace() {
        let values = TemplateValues {
            fiat: "RUB",
            asset: "USDT",
            amount: Some(12.5),
            limit: 25,
            page: 3,
        };
        let cases = [
            "{{fiat}}/{{asset}}/{{amount}}/{{amount_number}}/{{limit}}/{{page}}",
            "plain text without placeholders",
            "prefix {{asset}} suffix {{page_number}}",
            "unknown {{missing}} stays literal {{fiat}}",
            "unterminated {{fiat",
            "{{fiat}}{{asset}}{{fiat}}",
        ];
        for case in cases {
            let expected = case
                .replace("{{fiat}}", values.fiat)
                .replace("{{asset}}", values.asset)
                .replace("{{amount_number}}", &number_to_string(12.5))
                .replace("{{amount}}", &number_to_string(12.5))
                .replace("{{limit_number}}", &values.limit.to_string())
                .replace("{{limit}}", &values.limit.to_string())
                .replace("{{page_number}}", &values.page.to_string())
                .replace("{{page}}", &values.page.to_string());
            assert_eq!(render_request_string(case, &values), expected, "{case}");
        }
    }

    /// Builds a P2P-only source with an offer list endpoint at `endpoint`.
    fn probe_p2p_source(endpoint: String, page_size: usize) -> DeclarativeP2pSource {
        use crate::provider_adapter::{OfferMapping, P2pAdapterConfig, P2pOperation};
        let mapping: OfferMapping = serde_json::from_value(json!({
            "ad_id_pointer": "/id",
            "fiat_pointer": "/fiat",
            "asset_pointer": "/asset",
            "price_pointer": "/price",
            "available_asset_pointer": "/available",
            "min_fiat_pointer": "/min",
            "max_fiat_pointer": "/max"
        }))
        .unwrap();
        let operation: P2pOperation = serde_json::from_value(json!({
            "endpoint": endpoint,
            "query": {"page": "{{page}}"},
            "items_pointer": "/data",
        }))
        .unwrap();
        let config = P2pAdapterConfig {
            all: true,
            kind: "probe".into(),
            market: Default::default(),
            endpoint: endpoint.clone(),
            method: "GET".into(),
            headers: BTreeMap::new(),
            asset_codes: BTreeMap::new(),
            supported_assets: vec!["USDT".into()],
            supported_fiats: vec!["USD".into()],
            excluded_fiats: Vec::new(),
            payment_method_aliases: BTreeMap::new(),
            timeout_ms: 5_000,
            max_results: None,
            page_size: Some(page_size),
            fiat_probe_amount: None,
            asset_probe_amount: None,
            default_min_fiat: None,
            default_max_fiat: None,
            default_available_asset: None,
            auth: None,
            buy: Some(operation),
            sell: None,
            offer: Some(mapping),
            rate_table: None,
        };
        DeclarativeP2pSource {
            client: Client::new(),
            slug: "probe".into(),
            source_url: "https://probe.example/".into(),
            display_name: "Probe".into(),
            config,
        }
    }

    #[tokio::test]
    async fn pages_fetch_concurrently_and_keep_order() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        let active = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let state = (active.clone(), peak.clone());
        let app = axum::Router::new().route(
            "/offers",
            axum::routing::get(
                move |axum::extract::Query(query): axum::extract::Query<
                    BTreeMap<String, String>,
                >| {
                    let (active, peak) = state.clone();
                    async move {
                        let now = active.fetch_add(1, Ordering::SeqCst) + 1;
                        peak.fetch_max(now, Ordering::SeqCst);
                        tokio::time::sleep(std::time::Duration::from_millis(40)).await;
                        active.fetch_sub(1, Ordering::SeqCst);
                        let page = query.get("page").cloned().unwrap_or_default();
                        axum::Json(json!({"data": [{
                            "id": format!("ad-{page}"),
                            "fiat": "USD",
                            "asset": "USDT",
                            "price": "1.01",
                            "available": "1000",
                            "min": "10",
                            "max": "1000"
                        }]}))
                    }
                },
            ),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let source = probe_p2p_source(format!("http://{address}/offers"), 1);
        let query = crate::p2p::P2pSearchQuery {
            fiat: "USD".into(),
            asset: "USDT".into(),
            side: crate::p2p::P2pSide::BuyCrypto,
            amount: Some(100.0),
            asset_amount: None,
            network: None,
            payment_method: None,
            merchant_only: None,
            min_orders: None,
            min_completion_rate: None,
            limit: Some(4),
            sources: None,
        };
        let query = query.normalize().unwrap();
        let offers = source.search(&query).await.unwrap();
        let ids = offers
            .iter()
            .map(|offer| offer.ad_id.clone())
            .collect::<Vec<_>>();
        assert_eq!(
            ids,
            (1..=offers.len())
                .map(|page| format!("ad-{page}"))
                .collect::<Vec<_>>(),
            "pages must stay in order without gaps"
        );
        assert!(
            peak.load(Ordering::SeqCst) > 1,
            "pages were fetched serially"
        );
        server.abort();
    }

    fn htx_source() -> DeclarativeP2pSource {
        let document: toml::Value =
            toml::from_str(include_str!("../../providers/htx/Providerfile")).unwrap();
        let record = ProviderAdapterRecord {
            slug: "htx".into(),
            source_url: "https://www.htx.com".into(),
            display_name: "HTX".into(),
            exchange_methods: vec![ProviderExchangeMethod::P2p],
            config: Some(document["adapter"].clone().try_into().unwrap()),
            workflow: None,
        };
        DeclarativeP2pSource::from_record(Client::new(), &record).unwrap()
    }

    #[tokio::test]
    async fn htx_usdt_rub_uses_opposite_ads_and_checks_the_pair_and_limits() {
        use axum::extract::Query;
        let app = axum::Router::new().route(
            "/market",
            axum::routing::get(|Query(q): Query<BTreeMap<String, String>>| async move {
                assert_eq!(q["coinId"], "2");
                assert_eq!(q["currency"], "11");
                assert_eq!(q["currPage"], "1");
                let side = match q["tradeType"].as_str() {
                    "sell" => { assert_eq!(q["amount"], "25000"); 1 }
                    "buy" => { assert_eq!(q["amount"], ""); 0 }
                    _ => panic!("unexpected HTX market"),
                };
                let ad = |id, coin, fiat, trade_type| json!({
                    "id": id, "coinId": coin, "currency": fiat, "tradeType": trade_type,
                    "price": "85.00", "tradeCount": "300.000000",
                    "minTradeLimit": "10000.00", "maxTradeLimit": "25000.00",
                    "tradeMonthTimes": 123, "orderCompleteRate": "97", "payTerm": 15,
                    "payMethods": [{"name": "SBP - Fast Bank Transfer"}, {"name": "Sberbank"}]
                });
                axum::Json(json!({"code": 200, "data": [
                    ad(1, 2, 11, 1 - side), ad(2, 1, 11, side), ad(3, 2, 4, side), ad(4, 2, 11, side)
                ]}))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut source = htx_source();
        source.config.endpoint = format!("http://{}/market", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        for side in ["buy", "sell"] {
            let mut query: P2pSearchQuery = serde_json::from_value(json!({
                "fiat":"RUB", "asset":"USDT", "side":side, "payment_method":"SBP",
                "min_orders":20, "min_completion_rate":0.9
            }))
            .unwrap();
            if side == "buy" {
                query.amount = Some(25000.0);
            } else {
                query.asset_amount = Some(250.0);
            }
            let ads = source.search(&query).await.unwrap();
            assert_eq!(ads.len(), 1);
            let ad = &ads[0];
            assert_eq!(ad.market, P2pOfferMarket::P2p);
            assert_eq!(ad.ad_id, "4");
            assert!(ad.matches(&query));
            assert_eq!(ad.advertiser.completed_orders_30d, Some(123));
            assert_eq!(ad.advertiser.completion_rate_30d, Some(0.97));
            assert!(ad.source_url.ends_with(&format!("/{side}-usdt-rub")));
            assert!(!ad.source_url_is_exact);
            if side == "buy" {
                query.amount = Some(25001.0);
            } else {
                query.asset_amount = Some(295.0);
            }
            assert!(!ad.matches(&query));
            query.fiat = "USD".into();
            assert!(!source.supports_query(&query));
            query.fiat = "RUB".into();
            query.asset = "BTC".into();
            assert!(!source.supports_query(&query));
        }
        server.abort();
    }

    #[tokio::test]
    #[ignore = "calls the live HTX P2P market"]
    async fn live_htx_usdt_rub_returns_ads_in_both_directions() {
        let source = htx_source();
        for side in ["buy", "sell"] {
            let query: P2pSearchQuery = serde_json::from_value(json!({
                "fiat":"RUB", "asset":"USDT", "side":side, "network":"tron",
                "amount":(side == "buy").then_some(25000),
                "asset_amount":(side == "sell").then_some(250),
                "min_orders":20, "min_completion_rate":0.9, "limit":100
            }))
            .unwrap();
            let ads = source.search(&query).await.unwrap();
            assert!(ads.iter().any(|ad| ad.matches(&query)), "{side}");
        }
    }

    #[tokio::test]
    async fn rapira_usdt_to_rub_keeps_valid_ads_when_quantity_is_null() {
        use crate::p2p::P2pSearchService;
        use std::sync::Arc;

        let document: toml::Value =
            toml::from_str(include_str!("../../providers/rapira/Providerfile")).unwrap();
        let adapters: ProviderAdapters = document["adapter"].clone().try_into().unwrap();
        let mut source = DeclarativeP2pSource {
            client: Client::new(),
            slug: "rapira".into(),
            source_url: "https://rapira.net".into(),
            display_name: "Rapira".into(),
            config: adapters.p2p.unwrap(),
        };
        let app = axum::Router::new().route(
            "/offers",
            axum::routing::get(|| async {
                let ad = |id, quantity: Option<u32>| json!({
                    "advertiseId": id, "externalCoinUnit": "RUB", "internalCoinUnit": "USDT",
                    "price": 86, "quantity": quantity, "minLimit": 15000, "maxLimit": 500000,
                    "merchant": {"profileUid": "merchant", "totalTerminatedAfterAcceptCount": 100,
                                 "totalCompletedPercent": 95.6},
                    "paymentTypes": [{"paymentName": "SBP"}]
                });
                axum::Json(json!({"content": [
                    ad(1, None), ad(2, Some(1000)), ad(3, Some(249)), ad(4, None)
                ]}))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        source.config.endpoint = format!("http://{}/offers", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let service =
            P2pSearchService::with_sources(vec![Arc::new(source)], Duration::from_secs(2));
        let query = serde_json::from_value(json!({
            "source_fiat": "USDT", "source_network": "tron", "source_amount": 250,
            "target_fiat": "RUB", "target_payment_method": "SBP", "methods": "p2p",
            "sources": "rapira", "min_orders": 20, "min_completion_rate": 0.9, "limit": 50
        }))
        .unwrap();
        let response = service.search_routes(query).await.unwrap();
        server.abort();
        assert_eq!(response.routes_found, 1, "{:?}", response.asset_statuses);
        let route = &response.routes[0];
        assert_eq!(route.exit_offer.as_ref().unwrap().ad_id, "2");
        assert_eq!(route.target_amount, "21500.00");
        assert!(route.payment_methods_verified);
    }

    #[tokio::test]
    async fn malformed_ads_are_distinct_from_an_empty_market() {
        let app = axum::Router::new()
            .route(
                "/empty",
                axum::routing::get(|| async { axum::Json(json!({"data": []})) }),
            )
            .route(
                "/invalid",
                axum::routing::get(|| async {
                    axum::Json(json!({"data": [{"price": 1, "available": null}, {}]}))
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let query: P2pSearchQuery = serde_json::from_value(json!({
            "fiat": "USD", "asset": "USDT", "side": "buy", "amount": 100
        }))
        .unwrap();
        let empty = probe_p2p_source(format!("http://{address}/empty"), 20);
        assert!(empty.search(&query).await.unwrap().is_empty());
        let invalid = probe_p2p_source(format!("http://{address}/invalid"), 20);
        let error = invalid.search(&query).await.unwrap_err();
        assert_eq!(error.to_string(), "invalid available asset");
        server.abort();
    }

    fn whitebird_market_source() -> DeclarativeMarketSource {
        let document: toml::Value =
            toml::from_str(include_str!("../../providers/whitebird/Providerfile")).unwrap();
        let adapters: ProviderAdapters =
            document.get("adapter").unwrap().clone().try_into().unwrap();
        DeclarativeMarketSource {
            client: Client::new(),
            slug: "whitebird".into(),
            config: adapters.market.unwrap(),
        }
    }

    #[tokio::test]
    async fn whitebird_gram_orderbook_keeps_the_canonical_gram_ticker() {
        let app = axum::Router::new().route("/orderbook", axum::routing::get(
            |axum::extract::Query(query): axum::extract::Query<BTreeMap<String, String>>| async move {
                assert_eq!(query["symbol"], "GRAMUSDT");
                axum::Json(json!({"retCode": 0, "result": {"symbol": "GRAMUSDT", "bids": [["1.45", "100"]], "asks": [["1.46", "100"]]}}))
            },
        ));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let mut source = whitebird_market_source();
        source.config.endpoint = format!("http://{address}/orderbook");
        source.config.symbols = vec!["GRAMUSDT".into()];
        let quotes = source.tickers().await.unwrap();
        assert_eq!(quotes.len(), 1);
        assert_eq!(quotes[0].symbol, "GRAMUSDT");
        assert_eq!((quotes[0].bid, quotes[0].ask), (1.45, 1.46));
        server.abort();
    }

    #[tokio::test]
    async fn market_snapshots_bound_concurrency_and_keep_valid_quotes() {
        use axum::{
            extract::{Query, State},
            routing::get,
            Json, Router,
        };
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };
        use tokio::sync::{Notify, Semaphore};

        #[derive(Clone)]
        struct SnapshotState {
            active: Arc<AtomicUsize>,
            maximum: Arc<AtomicUsize>,
            four_started: Arc<Notify>,
            gate: Arc<Semaphore>,
        }
        async fn snapshot(
            State(state): State<SnapshotState>,
            Query(query): Query<BTreeMap<String, String>>,
        ) -> (axum::http::StatusCode, Json<Value>) {
            let active = state.active.fetch_add(1, Ordering::SeqCst) + 1;
            state.maximum.fetch_max(active, Ordering::SeqCst);
            if active == 4 {
                state.four_started.notify_one();
            }
            let _permit = state.gate.acquire().await.unwrap();
            let symbol = query
                .get("symbol")
                .filter(|symbol| !symbol.is_empty())
                .map_or("BTCUSDT", String::as_str);
            let (status, response) = match symbol {
                "BADUSDT" => (
                    axum::http::StatusCode::SERVICE_UNAVAILABLE,
                    serde_json::json!({}),
                ),
                "EMPTYUSDT" => (
                    axum::http::StatusCode::OK,
                    serde_json::json!({"retCode":0, "result":{"symbol":symbol, "bids":[], "asks":[]}}),
                ),
                _ => (
                    axum::http::StatusCode::OK,
                    serde_json::json!({
                        "retCode":0, "result":{
                            "symbol": if symbol == "OTHERUSDT" { "SOLUSDT" } else { symbol },
                            "bids":[[if symbol == "CROSSUSDT" { "11" } else { "9" },"2"]], "asks":[["10","3"]]
                        }
                    }),
                ),
            };
            state.active.fetch_sub(1, Ordering::SeqCst);
            (status, Json(response))
        }
        let state = SnapshotState {
            active: Arc::new(AtomicUsize::new(0)),
            maximum: Arc::new(AtomicUsize::new(0)),
            four_started: Arc::new(Notify::new()),
            gate: Arc::new(Semaphore::new(0)),
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}/snapshot", listener.local_addr().unwrap());
        let app = Router::new()
            .route("/snapshot", get(snapshot))
            .with_state(state.clone());
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let mut source = whitebird_market_source();
        source.config.endpoint = endpoint;
        source.config.symbols = [
            "BTCUSDT",
            "ETHUSDT",
            "BADUSDT",
            "EMPTYUSDT",
            "CROSSUSDT",
            "OTHERUSDT",
        ]
        .map(String::from)
        .to_vec();
        let quotes = async {
            let (quotes, ()) = tokio::join!(source.tickers(), async {
                state.four_started.notified().await;
                assert_eq!(
                    state.active.load(Ordering::SeqCst),
                    4,
                    "exactly four snapshots may be in flight"
                );
                state.gate.add_permits(4);
            });
            quotes.unwrap()
        };
        let mut quotes = tokio::time::timeout(Duration::from_secs(5), quotes)
            .await
            .expect("bounded requests should finish without detached tasks");
        quotes.sort_by(|a, b| a.symbol.cmp(&b.symbol));
        assert_eq!(state.maximum.load(Ordering::SeqCst), 4);
        assert_eq!(
            quotes.len(),
            2,
            "failed, empty, crossed and mismatched books must be excluded"
        );
        assert_eq!(quotes[0].symbol, "BTCUSDT");
        assert_eq!(quotes[1].symbol, "ETHUSDT");
        assert_eq!((quotes[0].bid, quotes[0].ask), (9.0, 10.0));
        source.config.symbols = vec!["BADUSDT".into()];
        assert!(
            source.tickers().await.is_err(),
            "a total HTTP failure must remain visible"
        );
        source.config.symbols.clear();
        assert_eq!(
            source.tickers().await.unwrap()[0].symbol,
            "BTCUSDT",
            "aggregate ticker adapters must continue to work"
        );
        server.abort();
    }

    #[tokio::test]
    #[ignore = "reads live Whitebird public orderbooks"]
    async fn live_whitebird_spot_returns_valid_bid_ask_snapshots() {
        let source = whitebird_market_source();
        let quotes = source.tickers().await.unwrap();
        assert!(quotes.iter().any(|quote| quote.symbol == "BTCUSDT"));
        assert!(quotes.iter().any(|quote| quote.symbol == "ETHUSDT"));
        assert!(quotes.iter().all(|quote| quote.bid.is_finite()
            && quote.ask.is_finite()
            && quote.bid > 0.0
            && quote.ask >= quote.bid
            && source.config.symbols.contains(&quote.symbol)));
        println!("Whitebird returned {} valid live Spot books", quotes.len());
    }

    fn cifra_source() -> DeclarativeP2pSource {
        let document: toml::Value =
            toml::from_str(include_str!("../../providers/cifra-broker/Providerfile")).unwrap();
        let adapters: ProviderAdapters =
            document.get("adapter").unwrap().clone().try_into().unwrap();
        let record = ProviderAdapterRecord {
            slug: "cifra-broker".into(),
            source_url: "https://cifra.by/".into(),
            display_name: "Cifra Markets".into(),
            exchange_methods: vec![crate::providers::ProviderExchangeMethod::Exchanger],
            config: Some(adapters),
            workflow: None,
        };
        DeclarativeP2pSource::from_record(Client::new(), &record).unwrap()
    }

    fn whitebird_source() -> DeclarativeP2pSource {
        let document: toml::Value =
            toml::from_str(include_str!("../../providers/whitebird/Providerfile")).unwrap();
        let adapters: ProviderAdapters =
            document.get("adapter").unwrap().clone().try_into().unwrap();
        let record = ProviderAdapterRecord {
            slug: "whitebird".into(),
            source_url: "https://whitebird.io/".into(),
            display_name: "Whitebird".into(),
            exchange_methods: vec![crate::providers::ProviderExchangeMethod::Exchanger],
            config: Some(adapters),
            workflow: None,
        };
        DeclarativeP2pSource::from_record(Client::new(), &record).unwrap()
    }

    fn skylabs_source() -> DeclarativeP2pSource {
        let document: toml::Value =
            toml::from_str(include_str!("../../providers/skylabs/Providerfile")).unwrap();
        let adapters: ProviderAdapters =
            document.get("adapter").unwrap().clone().try_into().unwrap();
        let record = ProviderAdapterRecord {
            slug: "skylabs".into(),
            source_url: "https://skylabs.world/".into(),
            display_name: "SkyLabs".into(),
            exchange_methods: vec![crate::providers::ProviderExchangeMethod::Exchanger],
            config: Some(adapters),
            workflow: None,
        };
        DeclarativeP2pSource::from_record(Client::new(), &record).unwrap()
    }

    fn bncex_source() -> DeclarativeP2pSource {
        let document: toml::Value =
            toml::from_str(include_str!("../../providers/bncex/Providerfile")).unwrap();
        let adapters: ProviderAdapters =
            document.get("adapter").unwrap().clone().try_into().unwrap();
        let record = ProviderAdapterRecord {
            slug: "bncex".into(),
            source_url: "https://www.bncex.com/en".into(),
            display_name: "bncex".into(),
            exchange_methods: vec![crate::providers::ProviderExchangeMethod::Exchanger],
            config: Some(adapters),
            workflow: None,
        };
        DeclarativeP2pSource::from_record(Client::new(), &record).unwrap()
    }

    fn bitcoin_center_source() -> DeclarativeP2pSource {
        let document: toml::Value =
            toml::from_str(include_str!("../../providers/bitcoin-center/Providerfile")).unwrap();
        let adapters: ProviderAdapters =
            document.get("adapter").unwrap().clone().try_into().unwrap();
        let record = ProviderAdapterRecord {
            slug: "bitcoin-center".into(),
            source_url: "https://www.bitcoincenter.am/en/".into(),
            display_name: "Bitcoin Center".into(),
            exchange_methods: vec![crate::providers::ProviderExchangeMethod::Exchanger],
            config: Some(adapters),
            workflow: None,
        };
        DeclarativeP2pSource::from_record(Client::new(), &record).unwrap()
    }

    fn mexc_source() -> DeclarativeP2pSource {
        let document: toml::Value =
            toml::from_str(include_str!("../../providers/mexc/Providerfile")).unwrap();
        let adapters: ProviderAdapters =
            document.get("adapter").unwrap().clone().try_into().unwrap();
        let record = ProviderAdapterRecord {
            slug: "mexc".into(),
            source_url: "https://www.mexc.com/buy-crypto/p2p".into(),
            display_name: "MEXC".into(),
            exchange_methods: vec![
                crate::providers::ProviderExchangeMethod::P2p,
                crate::providers::ProviderExchangeMethod::Exchanger,
            ],
            config: Some(adapters),
            workflow: None,
        };
        DeclarativeP2pSource::from_record(Client::new(), &record).unwrap()
    }

    #[test]
    fn renders_typed_and_string_request_placeholders() {
        let mut value: Value = serde_json::from_str(
            r#"{"amount":"{{amount}}","size":"{{limit}}","limit":"{{limit_number}}"}"#,
        )
        .unwrap();
        render_request_json(
            &mut value,
            &TemplateValues {
                fiat: "RUB",
                asset: "USDT_TRC",
                amount: Some(1_000.0),
                limit: 20,
                page: 1,
            },
        )
        .unwrap();
        assert_eq!(value["amount"], "1000");
        assert_eq!(value["size"], "20");
        assert_eq!(value["limit"], 20);
    }

    #[test]
    fn normalizes_percentage_rates() {
        let item: Value = serde_json::from_str(r#"{"rate":"99.5%"}"#).unwrap();
        assert_eq!(optional_rate(&item, Some("/rate")), Some(0.995));
    }

    #[test]
    fn maps_mexc_payment_methods_and_profile_links() {
        let source = mexc_source();
        let mut response: Value = serde_json::from_str(
            r#"{
                "id":"ad-1",
                "price":250000,
                "availableQuantity":1.0,
                "coinName":"ETH",
                "currency":"RUB",
                "payMethod":"1,12,14",
                "expirationTime":15,
                "minTradeLimit":1000,
                "maxTradeLimit":100000,
                "merchant":{"memberId":"merchant-1","nickName":"Trader","merchantType":"merchant"},
                "merchantStatistics":{"doneLastMonthCount":100,"thirtyDayCompletionRate":0.99,"goodRate":"100"}
            }"#,
        )
        .unwrap();
        let query = P2pSearchQuery {
            fiat: "RUB".into(),
            asset: "ETH".into(),
            side: P2pSide::BuyCrypto,
            amount: Some(10_000.0),
            asset_amount: None,
            network: None,
            payment_method: Some("Sberbank".into()),
            merchant_only: None,
            min_orders: None,
            min_completion_rate: None,
            limit: Some(20),
            sources: Some("mexc".into()),
        };

        let offer = source
            .into_offer(&response, &query, source.config.offer.as_ref().unwrap())
            .unwrap();
        assert_eq!(offer.payment_methods, ["1", "12", "14"]);
        assert_eq!(
            offer.advertiser_profile_url.as_deref(),
            Some("https://www.mexc.com/buy-crypto/merchant/merchant-1")
        );
        assert_eq!(
            offer.payment_method_match("Sberbank"),
            PaymentMethodMatch::Unknown
        );

        response["merchant"]["merchantType"] = "normal".into();
        let offer = source
            .into_offer(&response, &query, source.config.offer.as_ref().unwrap())
            .unwrap();
        assert_eq!(
            offer.advertiser_profile_url.as_deref(),
            Some("https://www.mexc.com/buy-crypto/user-info/merchant-1")
        );
    }

    #[test]
    fn maps_mexc_taker_sides_to_maker_advertisements() {
        let source = mexc_source();

        assert_eq!(
            source
                .operation(P2pSide::BuyCrypto)
                .unwrap()
                .query
                .get("tradeType")
                .map(String::as_str),
            Some("SELL")
        );
        assert_eq!(
            source
                .operation(P2pSide::SellCrypto)
                .unwrap()
                .query
                .get("tradeType")
                .map(String::as_str),
            Some("BUY")
        );
    }

    #[test]
    fn mexc_supports_the_reported_fiat_markets() {
        let source = mexc_source();
        for fiat in ["AMD", "BYN", "KZT", "UAH"] {
            let query = P2pSearchQuery {
                fiat: fiat.into(),
                asset: "USDT".into(),
                side: P2pSide::BuyCrypto,
                amount: None,
                asset_amount: None,
                network: None,
                payment_method: None,
                merchant_only: None,
                min_orders: None,
                min_completion_rate: None,
                limit: Some(60),
                sources: Some("mexc".into()),
            };
            assert!(source.supports_query(&query), "{fiat}");
            assert_eq!(
                source
                    .template_values(&query, source.operation(query.side).unwrap())
                    .unwrap()
                    .limit,
                1_000
            );
        }
    }

    #[test]
    fn binance_uses_supported_page_size_and_numeric_page_placeholder() {
        let document: toml::Value =
            toml::from_str(include_str!("../../providers/binance/Providerfile")).unwrap();
        let adapters: ProviderAdapters =
            document.get("adapter").unwrap().clone().try_into().unwrap();
        let record = ProviderAdapterRecord {
            slug: "binance".into(),
            source_url: "https://www.binance.com".into(),
            display_name: "Binance".into(),
            exchange_methods: vec![crate::providers::ProviderExchangeMethod::P2p],
            config: Some(adapters),
            workflow: None,
        };
        let source = DeclarativeP2pSource::from_record(Client::new(), &record).unwrap();
        let query = P2pSearchQuery {
            fiat: "UAH".into(),
            asset: "USDT".into(),
            side: P2pSide::BuyCrypto,
            amount: None,
            asset_amount: None,
            network: None,
            payment_method: None,
            merchant_only: None,
            min_orders: None,
            min_completion_rate: None,
            limit: Some(60),
            sources: Some("binance".into()),
        };
        let operation = source.operation(query.side).unwrap();
        let values = source.template_values(&query, operation).unwrap();
        assert_eq!(values.limit, 20);
        let mut request: Value =
            serde_json::from_str(operation.request_json.as_ref().unwrap()).unwrap();
        render_request_json(&mut request, &TemplateValues { page: 2, ..values }).unwrap();
        assert_eq!(request["page"], 2);
        assert_eq!(request["rows"], 20);
    }

    #[test]
    fn maps_a_binance_offer_using_only_its_providerfile() {
        let document: toml::Value =
            toml::from_str(include_str!("../../providers/binance/Providerfile")).unwrap();
        let adapters: ProviderAdapters =
            document.get("adapter").unwrap().clone().try_into().unwrap();
        let record = ProviderAdapterRecord {
            slug: "binance".into(),
            source_url: "https://www.binance.com".into(),
            display_name: "Binance".into(),
            exchange_methods: vec![
                crate::providers::ProviderExchangeMethod::P2p,
                crate::providers::ProviderExchangeMethod::Exchanger,
            ],
            config: Some(adapters),
            workflow: None,
        };
        let source = DeclarativeP2pSource::from_record(Client::new(), &record).unwrap();
        let response: Value = serde_json::from_str(
            r#"{"adv":{"advNo":"ad-1","price":"361.75","fiatUnit":"AMD","asset":"USDT","tradableQuantity":"423.41","minSingleTransAmount":"19997.54","maxSingleTransAmount":"36175.00","payTimeLimit":15,"tradeMethods":[{"tradeMethodName":"IDBank"}]},"advertiser":{"userNo":"user-1","nickName":"Trader","userType":"merchant","monthOrderCount":1204,"monthFinishRate":0.999,"positiveRate":1.0,"merchantGroupMember":false}}"#,
        )
        .unwrap();
        let query = P2pSearchQuery {
            fiat: "AMD".into(),
            asset: "USDT".into(),
            side: P2pSide::BuyCrypto,
            amount: Some(20_000.0),
            asset_amount: None,
            network: None,
            payment_method: None,
            merchant_only: None,
            min_orders: None,
            min_completion_rate: None,
            limit: Some(20),
            sources: Some("binance".into()),
        };
        let mapping = source.config.offer.as_ref().unwrap();
        let offer = source.into_offer(&response, &query, mapping).unwrap();

        assert_eq!(offer.ad_id, "ad-1");
        assert_eq!(offer.price, "361.75");
        assert_eq!(offer.payment_methods, ["IDBank"]);
        assert!(offer.advertiser.is_merchant);
        assert!(offer.source_url_is_exact);
    }

    #[test]
    fn maps_an_aligned_rate_table_using_only_its_providerfile() {
        let source = cifra_source();
        let response: Value = serde_json::from_str(
            r#"{"data":{"currenciesReal":[{"code":"RUR","rate":{"value":84.5}}],"currenciesNotReal":[{"code":"BTC"},{"code":"USDT"}],"currenciesNotRealRate":[85000,1]}}"#,
        )
        .unwrap();
        let query = P2pSearchQuery {
            fiat: "RUB".into(),
            asset: "BTC".into(),
            side: P2pSide::BuyCrypto,
            amount: Some(100_000.0),
            asset_amount: None,
            network: None,
            payment_method: None,
            merchant_only: None,
            min_orders: None,
            min_completion_rate: None,
            limit: Some(20),
            sources: Some("cifra-broker".into()),
        };

        let offer = source
            .rate_table_offer(
                &response,
                &query,
                source.config.rate_table.as_ref().unwrap(),
            )
            .unwrap()
            .unwrap();

        assert_eq!(offer.market, P2pOfferMarket::DirectExchange);
        assert_eq!(offer.fiat, "RUB");
        assert_eq!(offer.asset, "BTC");
        assert_eq!(offer.price, "7182500");
        assert_eq!(
            offer.source_url,
            "https://tradernet.by/authentication/signup"
        );
        assert!(offer.advertiser.is_verified);
    }

    #[test]
    fn all_currency_lists_allow_unlisted_tokens_but_keep_fiat_exclusions_and_limits() {
        let mut source = whitebird_source();
        source.config.all = false;
        source.config.supported_assets = vec!["all".into()];
        source.config.supported_fiats = vec!["ALL".into()];
        source.config.excluded_fiats = vec!["USD".into()];
        let mut query = P2pSearchQuery {
            fiat: "BYN".into(),
            asset: "NEWCOIN".into(),
            side: P2pSide::BuyCrypto,
            amount: Some(1000.0),
            asset_amount: None,
            network: None,
            payment_method: None,
            merchant_only: None,
            min_orders: None,
            min_completion_rate: None,
            limit: Some(1),
            sources: None,
        };
        assert!(
            source.supports_query(&query),
            "ALL must allow an unlisted token"
        );
        let operation = source.operation(query.side).unwrap();
        assert_eq!(
            source.template_values(&query, operation).unwrap().asset,
            "NEWCOIN"
        );
        query.asset = "GRAM".into();
        assert_eq!(
            source.template_values(&query, operation).unwrap().asset,
            "GRAM"
        );
        query.fiat = "USD".into();
        assert!(
            !source.supports_query(&query),
            "explicit fiat exclusions still apply"
        );
        query.fiat = "BYN".into();
        query.amount = Some(0.5);
        assert!(
            !source.supports_query(&query),
            "minimum amounts still apply"
        );
        query.amount = Some(1000.0);
        source.config.supported_assets = vec!["BTC".into()];
        assert!(
            !source.supports_query(&query),
            "explicit asset lists still restrict queries"
        );
        source.config.all = true;
        assert!(
            source.supports_query(&query),
            "all=true overrides explicit asset lists"
        );
        source.config.supported_fiats = vec!["EUR".into()];
        assert!(
            source.supports_query(&query),
            "all=true overrides explicit fiat lists"
        );
        query.fiat = "USD".into();
        assert!(
            !source.supports_query(&query),
            "all=true preserves explicit exclusions"
        );
    }

    #[test]
    fn whitebird_ton_quotes_use_gram_and_return_canonical_ton() {
        let source = whitebird_source();
        for fiat in ["BYN", "RUB"] {
            for side in [P2pSide::BuyCrypto, P2pSide::SellCrypto] {
                let query = P2pSearchQuery {
                    fiat: fiat.into(),
                    asset: "GRAM".into(),
                    side,
                    amount: Some(1000.0),
                    asset_amount: None,
                    network: None,
                    payment_method: None,
                    merchant_only: None,
                    min_orders: None,
                    min_completion_rate: None,
                    limit: Some(1),
                    sources: Some("whitebird".into()),
                };
                assert!(source.supports_query(&query), "{fiat}, {side:?}");
                let operation = source.operation(side).unwrap();
                let values = source.template_values(&query, operation).unwrap();
                let mut body: Value =
                    serde_json::from_str(operation.request_json.as_ref().unwrap()).unwrap();
                render_request_json(&mut body, &values).unwrap();
                let response = if side == P2pSide::BuyCrypto {
                    assert_eq!(body["output"]["asset"], "GRAM");
                    json!({"input": {"asset": fiat, "amount": "1000"}, "output": {"asset": "GRAM", "amount": "200"}})
                } else {
                    assert_eq!(body["input"]["asset"], "GRAM");
                    json!({"input": {"asset": "GRAM", "amount": "1"}, "output": {"asset": fiat, "amount": "5"}})
                };
                let offer = source
                    .into_offer(&response, &query, operation.offer.as_ref().unwrap())
                    .unwrap();
                assert_eq!(offer.asset, "GRAM");
                assert_eq!(offer.network.as_deref(), Some("ton"));
                assert_eq!(offer.fiat, fiat);
                assert_eq!(offer.price, "5");
            }
        }
    }

    #[test]
    fn maps_a_whitebird_quote_as_a_direct_exchange_offer() {
        let source = whitebird_source();
        let response: Value = serde_json::from_str(
            r#"{"rate":"ETH/RUB","actualRateValue":"235251.2189","input":{"type":"FIAT_PROVIDER","asset":"RUB","amount":"10000","feeAmount":"250","provider":"ALFA"},"output":{"type":"CRYPTO_TRANSFER","asset":"ETH","amount":"0.04250775","feeAmount":"0.00000505"}}"#,
        )
        .unwrap();
        let query = P2pSearchQuery {
            fiat: "RUB".into(),
            asset: "ETH".into(),
            side: P2pSide::BuyCrypto,
            amount: Some(10_000.0),
            asset_amount: None,
            network: None,
            payment_method: None,
            merchant_only: None,
            min_orders: None,
            min_completion_rate: None,
            limit: Some(1),
            sources: Some("whitebird".into()),
        };
        let mapping = source.config.buy.as_ref().unwrap().offer.as_ref().unwrap();

        let offer = source.into_offer(&response, &query, mapping).unwrap();

        assert_eq!(offer.market, P2pOfferMarket::DirectExchange);
        assert_eq!(offer.ad_id, "whitebird-buy-RUB-ETH");
        assert_eq!(offer.fiat, "RUB");
        assert_eq!(offer.asset, "ETH");
        assert!((offer.price.parse::<f64>().unwrap() - 235_251.2189).abs() < 0.01);
        assert!(offer.advertiser.is_merchant);
        assert!(offer.advertiser.is_verified);
        assert_eq!(offer.source_url, "https://whitebird.io/exchanger");
        assert!(!offer.source_url_is_exact);
    }

    #[test]
    fn maps_bncex_buy_and_sell_quotes_as_direct_amd_offers() {
        let source = bncex_source();
        let query = P2pSearchQuery {
            fiat: "AMD".into(),
            asset: "USDT".into(),
            side: P2pSide::BuyCrypto,
            amount: Some(100_000.0),
            asset_amount: None,
            network: None,
            payment_method: None,
            merchant_only: None,
            min_orders: None,
            min_completion_rate: None,
            limit: Some(1),
            sources: Some("bncex".into()),
        };
        let buy: Value = serde_json::from_str(
            r#"{"token":"USDT","type":"BUY_USDT","network":"TRC20","paymentMethod":"NON_CASH","amountAmd":100000,"amountUsdt":267.09143962316284,"rate":365.5,"networkFeeApplied":2.5,"exchangeFeePercentageApplied":1.5}"#,
        )
        .unwrap();
        let buy_offer = source
            .into_offer(
                &buy,
                &query,
                source.config.buy.as_ref().unwrap().offer.as_ref().unwrap(),
            )
            .unwrap();

        assert_eq!(buy_offer.market, P2pOfferMarket::DirectExchange);
        assert_eq!(buy_offer.fiat, "AMD");
        assert_eq!(buy_offer.asset, "USDT");
        assert_eq!(buy_offer.network.as_deref(), Some("tron"));
        assert!((buy_offer.price.parse::<f64>().unwrap() - 374.403613).abs() < 0.000001);

        let sell: Value = serde_json::from_str(
            r#"{"token":"USDT","type":"SELL_USDT","network":"TRC20","paymentMethod":"NON_CASH","amountAmd":35306,"amountUsdt":100,"rate":361,"networkFeeApplied":2.5,"exchangeFeePercentageApplied":2.2}"#,
        )
        .unwrap();
        let mut sell_query = query;
        sell_query.side = P2pSide::SellCrypto;
        let sell_offer = source
            .into_offer(
                &sell,
                &sell_query,
                source.config.sell.as_ref().unwrap().offer.as_ref().unwrap(),
            )
            .unwrap();

        assert_eq!(sell_offer.market, P2pOfferMarket::DirectExchange);
        assert_eq!(sell_offer.network.as_deref(), Some("tron"));
        assert_eq!(sell_offer.price, "353.06");
        assert_eq!(sell_offer.source_url, "https://www.bncex.com/en");
        assert!(sell_offer.advertiser.is_verified);
    }

    #[test]
    fn renders_bncex_quote_request_from_its_providerfile() {
        let source = bncex_source();
        let query = P2pSearchQuery {
            fiat: "AMD".into(),
            asset: "USDC".into(),
            side: P2pSide::BuyCrypto,
            amount: Some(250_000.0),
            asset_amount: None,
            network: None,
            payment_method: None,
            merchant_only: None,
            min_orders: None,
            min_completion_rate: None,
            limit: Some(1),
            sources: Some("bncex".into()),
        };
        let operation = source.operation(query.side).unwrap();
        let values = source.template_values(&query, operation).unwrap();
        let mut body: Value =
            serde_json::from_str(operation.request_json.as_deref().unwrap()).unwrap();

        render_request_json(&mut body, &values).unwrap();

        assert_eq!(body["type"], "BUY_USDC");
        assert_eq!(body["token"], "USDC");
        assert_eq!(body["network"], "TRC20");
        assert_eq!(body["paymentMethod"], "NON_CASH");
        assert_eq!(body["fiatDestination"], "ACCOUNT");
        assert_eq!(body["amountAmd"].as_f64(), Some(250_000.0));

        assert_eq!(operation.request_json_variants.len(), 8);
        let solana_template = operation
            .request_json_variants
            .iter()
            .find(|template| template.contains("SOLANA"))
            .unwrap();
        let mut solana_body: Value = serde_json::from_str(solana_template).unwrap();
        render_request_json(&mut solana_body, &values).unwrap();
        assert_eq!(solana_body["type"], "BUY_USDC");
        assert_eq!(solana_body["network"], "SOLANA");
        assert_eq!(solana_body["fiatDestination"], "ACCOUNT");
        assert_eq!(solana_body["amountAmd"].as_f64(), Some(250_000.0));

        let networks = operation
            .request_json_variants
            .iter()
            .map(|template| {
                let mut body: Value = serde_json::from_str(template).unwrap();
                render_request_json(&mut body, &values).unwrap();
                assert_eq!(body["fiatDestination"], "ACCOUNT");
                body["network"].as_str().unwrap().to_string()
            })
            .collect::<Vec<_>>();
        assert_eq!(
            networks,
            [
                "ETH",
                "BSC",
                "POLYGON",
                "ARBITRUM",
                "OPTIMISM",
                "BASE",
                "AVALANCHE",
                "SOLANA"
            ]
        );
    }

    #[test]
    fn maps_bncex_solana_quote_to_a_solana_offer() {
        let source = bncex_source();
        let response: Value = serde_json::from_str(
            r#"{"token":"USDT","type":"BUY_USDT","network":"SOLANA","paymentMethod":"NON_CASH","amountAmd":100000,"amountUsdt":267.0914396,"rate":365.5,"networkFeeApplied":2.5,"exchangeFeePercentageApplied":1.5}"#,
        )
        .unwrap();
        let query = P2pSearchQuery {
            fiat: "AMD".into(),
            asset: "USDT".into(),
            side: P2pSide::BuyCrypto,
            amount: Some(100_000.0),
            asset_amount: None,
            network: None,
            payment_method: None,
            merchant_only: None,
            min_orders: None,
            min_completion_rate: None,
            limit: Some(1),
            sources: Some("bncex".into()),
        };
        let offer = source
            .into_offer(
                &response,
                &query,
                source.config.buy.as_ref().unwrap().offer.as_ref().unwrap(),
            )
            .unwrap();

        assert_eq!(offer.network.as_deref(), Some("solana"));
        assert_eq!(offer.asset, "USDT");
    }

    #[test]
    fn limits_bncex_quotes_to_amd_legs() {
        let source = bncex_source();

        assert!(source.supports_fiat("AMD"));
        assert!(source.supports_fiat("amd"));
        assert!(!source.supports_fiat("RUB"));
    }

    #[test]
    fn maps_bitcoin_center_sol_usdt_rate_with_output_fee() {
        let source = bitcoin_center_source();
        let response: Value = serde_json::from_str(
            r#"{"success":true,"data":{"route":{"from":{"name":"Bank Transfer","symbol":"AMD","xml":"WIREAMD","min":"50000","max":"10000000"},"to":{"name":"USDT (SOL) Solana","symbol":"USDT","xml":"USDTSOL"},"rate":{"in":365.33760001,"out":1,"amount":"99996854.963213","outFeeAmount":5},"routeId":"6a75d602f50f4685ab92bfd0","orderTTL":30}}}"#,
        )
        .unwrap();
        let query = P2pSearchQuery {
            fiat: "AMD".into(),
            asset: "USDT".into(),
            side: P2pSide::BuyCrypto,
            amount: Some(100_000.0),
            asset_amount: None,
            network: None,
            payment_method: None,
            merchant_only: None,
            min_orders: None,
            min_completion_rate: None,
            limit: Some(1),
            sources: Some("bitcoin-center".into()),
        };
        let mapping = source.config.buy.as_ref().unwrap().offer.as_ref().unwrap();

        let offer = source.into_offer(&response, &query, mapping).unwrap();

        assert_eq!(offer.market, P2pOfferMarket::DirectExchange);
        assert_eq!(offer.fiat, "AMD");
        assert_eq!(offer.asset, "USDT");
        assert_eq!(offer.network.as_deref(), Some("solana"));
        assert_eq!(offer.payment_methods, ["Bank Transfer"]);
        assert_eq!(offer.pay_time_limit_minutes, Some(30));
        assert_eq!(
            offer.source_url,
            "https://www.bitcoincenter.am/en/?from=WIREAMD&to=USDTSOL"
        );
        assert!(offer.source_url_is_exact);
        assert!((offer.price.parse::<f64>().unwrap() - 372.135351825745).abs() < 0.000001);

        let reverse: Value = serde_json::from_str(
            r#"{"success":true,"data":{"route":{"from":{"name":"USDT (SOL) Solana","symbol":"USDT","xml":"USDTSOL","min":"141.670335","max":"28334.069734"},"to":{"name":"Bank Transfer","symbol":"AMD","xml":"WIREAMD"},"rate":{"in":1,"out":352.93203883,"amount":"9984863629","outFeeAmount":0},"routeId":"6a75d54ef50f4685ab92bdd3","orderTTL":30}}}"#,
        )
        .unwrap();
        let mut sell_query = query;
        sell_query.side = P2pSide::SellCrypto;
        sell_query.amount = None;
        let sell_mapping = source.config.sell.as_ref().unwrap().offer.as_ref().unwrap();
        let sell_offer = source
            .into_offer(&reverse, &sell_query, sell_mapping)
            .unwrap();

        assert_eq!(sell_offer.fiat, "AMD");
        assert_eq!(sell_offer.asset, "USDT");
        assert_eq!(sell_offer.network.as_deref(), Some("solana"));
        assert_eq!(sell_offer.price, "352.93203883");
        assert_eq!(sell_offer.payment_methods, ["Bank Transfer"]);
        assert_eq!(
            sell_offer.source_url,
            "https://www.bitcoincenter.am/en/?from=USDTSOL&to=WIREAMD"
        );
    }

    #[tokio::test]
    #[ignore = "calls the live Bitcoin Center route API"]
    async fn live_bitcoin_center_api_returns_sol_usdt_routes() {
        let source = bitcoin_center_source();
        for side in [P2pSide::BuyCrypto, P2pSide::SellCrypto] {
            let offers = source
                .search(&P2pSearchQuery {
                    fiat: "AMD".into(),
                    asset: "USDT".into(),
                    side,
                    amount: (side == P2pSide::BuyCrypto).then_some(100_000.0),
                    asset_amount: None,
                    network: None,
                    payment_method: Some("Bank Transfer".into()),
                    merchant_only: None,
                    min_orders: None,
                    min_completion_rate: None,
                    limit: Some(1),
                    sources: Some("bitcoin-center".into()),
                })
                .await
                .unwrap();

            assert_eq!(offers.len(), 1);
            assert_eq!(offers[0].market, P2pOfferMarket::DirectExchange);
            assert_eq!(offers[0].side, side);
            assert!(offers[0].price.parse::<f64>().unwrap() > 0.0);
            assert!(offers[0].source_url.contains("USDTSOL"));
        }
    }

    #[tokio::test]
    #[ignore = "calls the live bncex quote API"]
    async fn live_bncex_api_returns_buy_and_sell_quotes() {
        let source = bncex_source();
        for side in [P2pSide::BuyCrypto, P2pSide::SellCrypto] {
            let offers = source
                .search(&P2pSearchQuery {
                    fiat: "AMD".into(),
                    asset: "USDT".into(),
                    side,
                    amount: (side == P2pSide::BuyCrypto).then_some(100_000.0),
                    asset_amount: None,
                    network: None,
                    payment_method: None,
                    merchant_only: None,
                    min_orders: None,
                    min_completion_rate: None,
                    limit: Some(1),
                    sources: Some("bncex".into()),
                })
                .await
                .unwrap();

            assert_eq!(offers.len(), 9);
            assert!(offers
                .iter()
                .any(|offer| offer.network.as_deref() == Some("solana")));
            assert!(offers
                .iter()
                .any(|offer| offer.network.as_deref() == Some("ethereum")));
            assert!(offers
                .iter()
                .any(|offer| offer.network.as_deref() == Some("tron")));
            assert_eq!(offers[0].market, P2pOfferMarket::DirectExchange);
            assert_eq!(offers[0].side, side);
            assert!(offers[0].price.parse::<f64>().unwrap() > 0.0);
        }
    }

    #[tokio::test]
    #[ignore = "calls the live Whitebird quote API"]
    async fn live_whitebird_api_returns_buy_and_sell_quotes() {
        let source = whitebird_source();
        for side in [P2pSide::BuyCrypto, P2pSide::SellCrypto] {
            let offers = source
                .search(&P2pSearchQuery {
                    fiat: "RUB".into(),
                    asset: "ETH".into(),
                    side,
                    amount: (side == P2pSide::BuyCrypto).then_some(10_000.0),
                    asset_amount: None,
                    network: None,
                    payment_method: None,
                    merchant_only: None,
                    min_orders: None,
                    min_completion_rate: None,
                    limit: Some(1),
                    sources: Some("whitebird".into()),
                })
                .await
                .unwrap();

            assert_eq!(offers.len(), 1);
            assert_eq!(offers[0].market, P2pOfferMarket::DirectExchange);
            assert_eq!(offers[0].side, side);
            assert!(offers[0].price.parse::<f64>().unwrap() > 0.0);
        }
    }

    #[test]
    fn maps_skylabs_homepage_rate_as_a_direct_exchange() {
        let source = skylabs_source();
        let response: Value = serde_json::from_str(r#"{"status":true,"result":365.5}"#).unwrap();
        let query = P2pSearchQuery {
            fiat: "AMD".into(),
            asset: "USDT".into(),
            side: P2pSide::BuyCrypto,
            amount: Some(100_000.0),
            asset_amount: None,
            network: None,
            payment_method: None,
            merchant_only: None,
            min_orders: None,
            min_completion_rate: None,
            limit: Some(1),
            sources: Some("skylabs".into()),
        };

        let offer = source
            .into_offer(&response, &query, source.config.offer.as_ref().unwrap())
            .unwrap();

        assert_eq!(offer.market, P2pOfferMarket::DirectExchange);
        assert_eq!(offer.price, "365.5");
        assert_eq!(offer.advertiser.user_type.as_deref(), Some("service"));
        assert_eq!(offer.source_url, "https://skylabs.world/#rates");
    }

    #[test]
    fn maps_skylabs_sol_rate_to_a_solana_offer() {
        let source = skylabs_source();
        let response: Value =
            serde_json::from_str(r#"{"status":true,"result":44495.7605}"#).unwrap();
        let query = P2pSearchQuery {
            fiat: "AMD".into(),
            asset: "SOL".into(),
            side: P2pSide::BuyCrypto,
            amount: Some(100_000.0),
            asset_amount: None,
            network: None,
            payment_method: None,
            merchant_only: None,
            min_orders: None,
            min_completion_rate: None,
            limit: Some(1),
            sources: Some("skylabs".into()),
        };
        let offer = source
            .into_offer(&response, &query, source.config.offer.as_ref().unwrap())
            .unwrap();

        assert_eq!(offer.asset, "SOL");
        assert_eq!(offer.network.as_deref(), Some("solana"));
        assert_eq!(offer.price, "44495.7605");

        let usdt_query = P2pSearchQuery {
            asset: "USDT".into(),
            ..query
        };
        let usdt_offer = source
            .into_offer(
                &response,
                &usdt_query,
                source.config.offer.as_ref().unwrap(),
            )
            .unwrap();
        assert_eq!(usdt_offer.network, None);
    }

    #[test]
    fn renders_operation_specific_endpoint_placeholders() {
        let source = skylabs_source();
        let query = P2pSearchQuery {
            fiat: "AMD".into(),
            asset: "USDT".into(),
            side: P2pSide::BuyCrypto,
            amount: Some(100_000.0),
            asset_amount: None,
            network: None,
            payment_method: None,
            merchant_only: None,
            min_orders: None,
            min_completion_rate: None,
            limit: Some(1),
            sources: Some("skylabs".into()),
        };
        let operation = source.operation(query.side).unwrap();
        let values = source.template_values(&query, operation).unwrap();

        assert_eq!(
            render_request_string(operation.endpoint.as_deref().unwrap(), &values),
            "https://api.skylabs.world/api/rate/USDT/AMD/sell"
        );
    }

    #[tokio::test]
    #[ignore = "calls the live Cifra Markets API"]
    async fn live_cifra_rate_table_returns_buy_and_sell_quotes() {
        let source = cifra_source();
        for side in [P2pSide::BuyCrypto, P2pSide::SellCrypto] {
            let offers = source
                .search(&P2pSearchQuery {
                    fiat: "RUB".into(),
                    asset: "USDT".into(),
                    side,
                    amount: Some(1_000.0),
                    asset_amount: None,
                    network: None,
                    payment_method: None,
                    merchant_only: None,
                    min_orders: None,
                    min_completion_rate: None,
                    limit: Some(1),
                    sources: Some("cifra-broker".into()),
                })
                .await
                .unwrap();

            assert_eq!(offers.len(), 1);
            assert_eq!(offers[0].market, P2pOfferMarket::DirectExchange);
            assert!(offers[0].price.parse::<f64>().unwrap() > 0.0);
        }
    }

    #[tokio::test]
    #[ignore = "calls the live Cifra Markets API"]
    async fn live_cifra_market_returns_imex_tickers() {
        let document: toml::Value =
            toml::from_str(include_str!("../../providers/cifra-broker/Providerfile")).unwrap();
        let adapters: ProviderAdapters =
            document.get("adapter").unwrap().clone().try_into().unwrap();
        let record = ProviderAdapterRecord {
            slug: "cifra-broker".into(),
            source_url: "https://cifra.by/".into(),
            display_name: "Cifra Markets".into(),
            exchange_methods: vec![crate::providers::ProviderExchangeMethod::Exchanger],
            config: Some(adapters),
            workflow: None,
        };
        let source = DeclarativeMarketSource::from_record(Client::new(), &record).unwrap();

        let tickers = source.tickers().await.unwrap();

        assert!(tickers
            .iter()
            .any(|ticker| ticker.symbol == "BTCUSDT" && ticker.bid > 0.0));
    }

    #[tokio::test]
    #[ignore = "calls the live SkyLabs homepage API"]
    async fn live_skylabs_returns_distinct_buy_and_sell_quotes() {
        let source = skylabs_source();
        let mut prices = Vec::new();
        for side in [P2pSide::BuyCrypto, P2pSide::SellCrypto] {
            let offers = source
                .search(&P2pSearchQuery {
                    fiat: "AMD".into(),
                    asset: "USDT".into(),
                    side,
                    amount: Some(100_000.0),
                    asset_amount: None,
                    network: None,
                    payment_method: None,
                    merchant_only: None,
                    min_orders: None,
                    min_completion_rate: None,
                    limit: Some(1),
                    sources: Some("skylabs".into()),
                })
                .await
                .unwrap();
            assert_eq!(offers.len(), 1);
            assert_eq!(offers[0].market, P2pOfferMarket::DirectExchange);
            prices.push(offers[0].price.parse::<f64>().unwrap());
        }
        assert!(prices[0] > prices[1]);
    }
}
