use super::*;

#[test]
fn source_names_accept_providerfile_slug_characters() {
    assert_eq!(
        normalize_sources(Some("Cifra-Broker,foo_bar".into()))
            .expect("Providerfile slugs should be valid source names")
            .as_deref(),
        Some("cifra-broker,foo_bar")
    );
}

struct StubSource {
    name: &'static str,
    offers: Vec<P2pOffer>,
    delay: Duration,
}

struct DirectStubSource(StubSource);

struct FailingDirectStubSource;

struct FlakyStubSource {
    attempts: Arc<std::sync::atomic::AtomicUsize>,
}

struct ConcurrentStubSource {
    active: Arc<std::sync::atomic::AtomicUsize>,
    peak: Arc<std::sync::atomic::AtomicUsize>,
}

struct FailsAfterFirstStubSource {
    attempts: Arc<std::sync::atomic::AtomicUsize>,
}

struct StubRouteProvider;

#[async_trait]
impl PublicRouteProvider for StubRouteProvider {
    fn name(&self) -> &str {
        "test-intents"
    }

    async fn quote(
        &self,
        _from: crate::route_engine::Asset,
        _to: crate::route_engine::Asset,
        _amount: crate::route_engine::Amount,
    ) -> Result<crate::route_engine::PublicRouteQuote> {
        bail!("route quoting is not used by this test")
    }
}

#[async_trait]
impl P2pSource for StubSource {
    fn name(&self) -> &str {
        self.name
    }

    async fn search(&self, _query: &P2pSearchQuery) -> Result<Vec<P2pOffer>> {
        tokio::time::sleep(self.delay).await;
        Ok(self.offers.clone())
    }
}

#[async_trait]
impl P2pSource for DirectStubSource {
    fn name(&self) -> &str {
        self.0.name
    }

    fn market(&self) -> P2pOfferMarket {
        P2pOfferMarket::DirectExchange
    }

    async fn search(&self, _query: &P2pSearchQuery) -> Result<Vec<P2pOffer>> {
        Ok(self.0.offers.clone())
    }
}

#[async_trait]
impl P2pSource for FailingDirectStubSource {
    fn name(&self) -> &str {
        "failing-direct"
    }

    fn market(&self) -> P2pOfferMarket {
        P2pOfferMarket::DirectExchange
    }

    async fn search(&self, _query: &P2pSearchQuery) -> Result<Vec<P2pOffer>> {
        bail!("direct provider unavailable")
    }
}

#[async_trait]
impl P2pSource for FlakyStubSource {
    fn name(&self) -> &str {
        "binance"
    }

    async fn search(&self, _query: &P2pSearchQuery) -> Result<Vec<P2pOffer>> {
        if self
            .attempts
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            == 0
        {
            bail!("temporary provider failure");
        }
        Ok(vec![offer("binance", "400", "1", "100000", 20)])
    }
}

#[async_trait]
impl P2pSource for ConcurrentStubSource {
    fn name(&self) -> &str {
        "binance"
    }

    async fn search(&self, _query: &P2pSearchQuery) -> Result<Vec<P2pOffer>> {
        use std::sync::atomic::Ordering::SeqCst;
        let active = self.active.fetch_add(1, SeqCst) + 1;
        self.peak.fetch_max(active, SeqCst);
        tokio::time::sleep(Duration::from_millis(30)).await;
        self.active.fetch_sub(1, SeqCst);
        Ok(vec![offer("binance", "400", "1", "100000", 20)])
    }
}

#[async_trait]
impl P2pSource for FailsAfterFirstStubSource {
    fn name(&self) -> &str {
        "binance"
    }

    async fn search(&self, _query: &P2pSearchQuery) -> Result<Vec<P2pOffer>> {
        if self
            .attempts
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            > 0
        {
            bail!("provider temporarily unavailable");
        }
        Ok(vec![offer("binance", "400", "1", "100000", 20)])
    }
}

fn offer(source: &str, price: &str, min: &str, max: &str, orders: u64) -> P2pOffer {
    P2pOffer {
        market: P2pOfferMarket::P2p,
        source: source.into(),
        ad_id: format!("{source}-{price}"),
        side: P2pSide::BuyCrypto,
        fiat: "AMD".into(),
        asset: "USDT".into(),
        network: None,
        price: price.into(),
        available_asset: "1000".into(),
        min_fiat: min.into(),
        max_fiat: max.into(),
        payment_methods: vec!["IDBank".into()],
        pay_time_limit_minutes: Some(15),
        advertiser: Advertiser {
            id: None,
            nickname: source.into(),
            user_type: Some("merchant".into()),
            is_merchant: true,
            is_verified: true,
            completed_orders_30d: Some(orders),
            completion_rate_30d: Some(0.99),
            positive_rate: Some(1.0),
        },
        advertiser_profile_url: None,
        source_url: "https://example.test".into(),
        source_url_is_exact: false,
    }
}

#[test]
fn crypto_amount_filters_unusable_ads_before_global_offer_limit() {
    let query = P2pSearchQuery {
        fiat: "KZT".into(),
        asset: "USDT".into(),
        side: P2pSide::SellCrypto,
        amount: None,
        asset_amount: Some(100.0),
        network: None,
        payment_method: None,
        merchant_only: None,
        min_orders: None,
        min_completion_rate: None,
        limit: Some(60),
        sources: None,
    };
    let mut offers = (0..100)
        .map(|index| {
            let mut offer = offer("bybit", "490", "1000000", "2000000", 100);
            offer.ad_id = format!("bybit-{index}");
            offer.fiat = "KZT".into();
            offer.side = P2pSide::SellCrypto;
            offer
        })
        .collect::<Vec<_>>();
    let mut binance = offer("binance", "450", "20000", "100000", 100);
    binance.fiat = "KZT".into();
    binance.side = P2pSide::SellCrypto;
    offers.push(binance);

    let response =
        build_search_response(query, &offers, Vec::new(), false, "provider", false, None);
    assert_eq!(response.offers.len(), 1);
    assert_eq!(response.offers[0].source, "binance");
}

#[test]
fn global_offer_limit_keeps_several_ads_per_source() {
    let query = P2pSearchQuery {
        fiat: "KZT".into(),
        asset: "USDT".into(),
        side: P2pSide::SellCrypto,
        amount: None,
        asset_amount: None,
        network: None,
        payment_method: None,
        merchant_only: None,
        min_orders: None,
        min_completion_rate: None,
        limit: Some(20),
        sources: None,
    };
    let offers = (0..50)
        .map(|index| {
            let mut offer = offer("bybit", "490", "1", "100000", 100);
            offer.ad_id = format!("bybit-{index}");
            offer.fiat = "KZT".into();
            offer.side = P2pSide::SellCrypto;
            offer
        })
        .chain((0..10).map(|index| {
            let mut offer = offer("binance", "450", "1", "100000", 100);
            offer.ad_id = format!("binance-{index}");
            offer.fiat = "KZT".into();
            offer.side = P2pSide::SellCrypto;
            offer
        }))
        .collect::<Vec<_>>();

    let response =
        build_search_response(query, &offers, Vec::new(), false, "provider", false, None);
    assert_eq!(response.offers.len(), 20);
    assert_eq!(
        response
            .offers
            .iter()
            .filter(|offer| offer.source == "binance")
            .count(),
        8
    );
}

#[test]
fn parses_p2p_offer_candidates_from_fmatch() {
    let expected = offer("binance", "390.5", "100", "100000", 42);
    let reply = serde_json::json!({
        "candidates": [{
            "name": "binance-ad",
            "p2pOffer": serde_json::to_value(&expected).unwrap()
        }]
    });

    let parsed = P2pOffer::from_fmatch_reply(&reply, Some(P2pOfferMarket::P2p));

    assert_eq!(parsed, vec![expected]);
}

#[test]
fn all_market_fmatch_reply_preserves_each_offer_market() {
    let expected =
        offer("whitebird", "91.5", "10", "10000", 7).with_market(P2pOfferMarket::DirectExchange);
    let reply = serde_json::json!({
        "candidates": [{
            "name": "whitebird-offer",
            "attachment": [{
                "type": "PropertyValue",
                "name": "example:offer",
                "value": serde_json::to_value(&expected).unwrap()
            }]
        }]
    });

    let parsed = P2pOffer::from_fmatch_reply(&reply, None);

    assert_eq!(parsed, vec![expected]);
}

#[test]
fn all_market_query_uses_a_generic_wildcard_fact() {
    let query = P2pSearchQuery {
        fiat: "RUB".into(),
        asset: "USDT".into(),
        side: P2pSide::SellCrypto,
        amount: Some(100.0),
        asset_amount: None,
        network: None,
        payment_method: None,
        merchant_only: None,
        min_orders: None,
        min_completion_rate: None,
        limit: Some(20),
        sources: None,
    };

    assert!(fmatch_p2p_content(&query, None).contains("market=all"));
}

#[test]
fn cached_p2p_answer_round_trips_with_market_restored_by_query() {
    let response = P2pSearchResponse {
        query: P2pSearchQuery {
            fiat: "AMD".into(),
            asset: "USDT".into(),
            side: P2pSide::BuyCrypto,
            amount: Some(1000.0),
            asset_amount: None,
            network: None,
            payment_method: None,
            merchant_only: None,
            min_orders: None,
            min_completion_rate: None,
            limit: Some(20),
            sources: None,
        },
        searched_at: Utc::now(),
        cached: false,
        offers: vec![offer("binance", "390.5", "100", "100000", 42)],
        sources: Vec::new(),
        source: "fmatch".into(),
        stale: false,
        observed_at: Some(Utc::now()),
    };
    let value = serde_json::to_value(&response).unwrap();
    let decoded: P2pSearchResponse = serde_json::from_value(value).unwrap();

    assert_eq!(decoded.offers.len(), 1);
    assert_eq!(decoded.offers[0].source, "binance");
    assert_eq!(decoded.source, "fmatch");
}

#[test]
fn provider_fallback_does_not_expose_fmatch_as_a_venue() {
    let response = build_search_response(
        P2pSearchQuery {
            fiat: "AMD".into(),
            asset: "USDT".into(),
            side: P2pSide::BuyCrypto,
            amount: Some(1000.0),
            asset_amount: None,
            network: None,
            payment_method: None,
            merchant_only: None,
            min_orders: None,
            min_completion_rate: None,
            limit: Some(20),
            sources: None,
        },
        &[offer("binance", "390.5", "100", "100000", 42)],
        vec![SourceStatus {
            source: "binance".into(),
            ok: true,
            cached: false,
            latency_ms: 10,
            offers_found: 1,
            error: None,
        }],
        false,
        "provider",
        false,
        Some(Utc::now()),
    );

    let fallback = mark_provider_fallback(response, "no active P2P offers");

    assert_eq!(fallback.source, "provider_fallback");
    assert_eq!(fallback.sources.len(), 1);
    assert_eq!(fallback.sources[0].source, "binance");
    assert!(fallback.sources[0].ok);
}

#[test]
fn fmatch_offer_statuses_name_the_actual_venues() {
    let offers = vec![
        offer("bybit", "390.5", "100", "100000", 42),
        offer("bybit", "391.0", "100", "100000", 43),
        offer("whitebird", "392.0", "100", "100000", 44),
    ];

    let statuses = source_statuses_from_offers(&offers);

    assert_eq!(statuses.len(), 2);
    assert_eq!(statuses[0].source, "bybit");
    assert_eq!(statuses[0].offers_found, 2);
    assert_eq!(statuses[1].source, "whitebird");
    assert_eq!(statuses[1].offers_found, 1);
    assert!(statuses.iter().all(|status| status.source != "fmatch"));
}

#[test]
fn empty_fmatch_response_is_not_usable() {
    let response = build_search_response(
        P2pSearchQuery {
            fiat: "RUB".into(),
            asset: "USDT".into(),
            side: P2pSide::BuyCrypto,
            amount: Some(10_000.0),
            asset_amount: None,
            network: None,
            payment_method: None,
            merchant_only: None,
            min_orders: None,
            min_completion_rate: None,
            limit: Some(20),
            sources: None,
        },
        &[],
        Vec::new(),
        false,
        "fmatch",
        false,
        Some(Utc::now()),
    );

    assert!(!usable_fmatch_response(&response));
}

#[test]
fn reputation_filters_keep_offers_when_metrics_are_not_published() {
    let query = P2pSearchQuery {
        fiat: "RUB".into(),
        asset: "USDC".into(),
        side: P2pSide::SellCrypto,
        amount: Some(100.0),
        asset_amount: None,
        network: None,
        payment_method: Some("Sberbank".into()),
        merchant_only: None,
        min_orders: Some(20),
        min_completion_rate: Some(0.9),
        limit: Some(10),
        sources: Some("whitebird".into()),
    };
    let mut direct_exchange = offer("whitebird", "84.7", "1", "100000", 100);
    direct_exchange.side = P2pSide::SellCrypto;
    direct_exchange.fiat = "RUB".into();
    direct_exchange.asset = "USDC".into();
    direct_exchange.payment_methods.clear();
    direct_exchange.advertiser.completed_orders_30d = None;
    direct_exchange.advertiser.completion_rate_30d = None;

    assert!(direct_exchange.matches(&query));

    direct_exchange.advertiser.completed_orders_30d = Some(19);
    assert!(!direct_exchange.matches(&query));

    direct_exchange.advertiser.completed_orders_30d = None;
    direct_exchange.advertiser.completion_rate_30d = Some(0.89);
    assert!(!direct_exchange.matches(&query));
}

#[test]
fn fmatch_boundary_rejects_wrong_pair_side_and_unrequested_source() {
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
        limit: Some(20),
        sources: Some("binance".into()),
    };
    let valid = offer("binance", "360", "1000", "200000", 10);
    let mut wrong_fiat = valid.clone();
    wrong_fiat.fiat = "RUB".into();
    let mut wrong_asset = valid.clone();
    wrong_asset.asset = "USDC".into();
    let mut wrong_side = valid.clone();
    wrong_side.side = P2pSide::SellCrypto;
    let mut wrong_source = valid.clone();
    wrong_source.source = "mexc".into();

    let response = build_search_response(
        query,
        &[
            valid.clone(),
            wrong_fiat,
            wrong_asset,
            wrong_side,
            wrong_source,
        ],
        Vec::new(),
        false,
        "fmatch",
        false,
        Some(Utc::now()),
    );

    assert_eq!(response.offers, vec![valid]);
}

#[test]
fn global_limit_keeps_the_best_offer_from_each_source() {
    let query = P2pSearchQuery {
        fiat: "RUB".into(),
        asset: "USDC".into(),
        side: P2pSide::SellCrypto,
        amount: None,
        asset_amount: None,
        network: None,
        payment_method: None,
        merchant_only: None,
        min_orders: None,
        min_completion_rate: None,
        limit: Some(60),
        sources: Some("bybit,whitebird".into()),
    };
    let mut offers = (0..60)
        .map(|index| {
            let mut offer = offer(
                "bybit",
                &format!("{}", 90.0 - f64::from(index) / 100.0),
                "1",
                "100000",
                100,
            );
            offer.side = P2pSide::SellCrypto;
            offer.fiat = "RUB".into();
            offer.asset = "USDC".into();
            offer
        })
        .collect::<Vec<_>>();
    let mut whitebird = offer("whitebird", "84.7", "1", "100000", 0);
    whitebird.side = P2pSide::SellCrypto;
    whitebird.fiat = "RUB".into();
    whitebird.asset = "USDC".into();
    whitebird.payment_methods.clear();
    whitebird.advertiser.completed_orders_30d = None;
    whitebird.advertiser.completion_rate_30d = None;
    offers.push(whitebird);

    let response = build_search_response(
        query,
        &offers,
        Vec::new(),
        false,
        "provider",
        false,
        Some(Utc::now()),
    );

    assert_eq!(response.offers.len(), 60);
    assert!(response
        .offers
        .iter()
        .any(|offer| offer.source == "whitebird"));
}

#[test]
fn merging_market_partitions_keeps_a_lower_ranked_direct_source() {
    let query = P2pSearchQuery {
        fiat: "AMD".into(),
        asset: "USDT".into(),
        side: P2pSide::BuyCrypto,
        amount: Some(10_000.0),
        asset_amount: None,
        network: None,
        payment_method: None,
        merchant_only: None,
        min_orders: None,
        min_completion_rate: None,
        limit: Some(5),
        sources: None,
    };
    let p2p_offers = (0..5)
        .map(|index| offer("binance", &format!("{}", 390 + index), "100", "100000", 42))
        .collect::<Vec<_>>();
    let direct_offers =
        vec![offer("whitebird", "500", "100", "100000", 0)
            .with_market(P2pOfferMarket::DirectExchange)];
    let p2p = build_search_response(
        query.clone(),
        &p2p_offers,
        source_statuses_from_offers(&p2p_offers),
        false,
        "fmatch",
        false,
        Some(Utc::now()),
    );
    let mut direct = build_search_response(
        query.clone(),
        &direct_offers,
        source_statuses_from_offers(&direct_offers),
        false,
        "fmatch",
        false,
        Some(Utc::now()),
    );
    direct.sources.push(SourceStatus {
        source: "failed-direct".into(),
        ok: false,
        cached: false,
        latency_ms: 100,
        offers_found: 0,
        error: Some("unavailable".into()),
    });

    let response = merge_market_responses(query, p2p, direct);

    assert_eq!(response.offers.len(), 5);
    assert_eq!(response.sources.len(), 3);
    assert!(response
        .sources
        .iter()
        .any(|source| source.source == "failed-direct" && !source.ok));
    assert!(
        response
            .offers
            .iter()
            .any(|offer| offer.source == "whitebird"
                && offer.market == P2pOfferMarket::DirectExchange)
    );
}

#[tokio::test]
async fn market_filter_only_queries_matching_sources() {
    let mut direct_offer = offer("direct", "361", "1", "100000", 0);
    direct_offer.market = P2pOfferMarket::DirectExchange;
    let service = P2pSearchService::with_sources(
        vec![
            Arc::new(StubSource {
                name: "p2p",
                offers: vec![offer("p2p", "360", "1", "100000", 0)],
                delay: Duration::ZERO,
            }),
            Arc::new(DirectStubSource(StubSource {
                name: "direct",
                offers: vec![direct_offer],
                delay: Duration::ZERO,
            })),
        ],
        Duration::from_secs(1),
    );
    let query = P2pSearchQuery {
        fiat: "AMD".into(),
        asset: "USDT".into(),
        side: P2pSide::BuyCrypto,
        amount: None,
        asset_amount: None,
        network: None,
        payment_method: None,
        merchant_only: None,
        min_orders: None,
        min_completion_rate: None,
        limit: Some(10),
        sources: None,
    };

    let p2p = service
        .search_market(query.clone(), Some(P2pOfferMarket::P2p))
        .await
        .unwrap();
    let direct = service
        .search_market(query, Some(P2pOfferMarket::DirectExchange))
        .await
        .unwrap();

    assert_eq!(p2p.sources.len(), 1);
    assert_eq!(p2p.sources[0].source, "p2p");
    assert_eq!(direct.sources.len(), 1);
    assert_eq!(direct.sources[0].source, "direct");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn fans_out_filters_and_sorts() {
    let service = P2pSearchService::with_sources(
        vec![
            Arc::new(StubSource {
                name: "one",
                offers: vec![offer("one", "362", "10000", "200000", 100)],
                delay: Duration::from_millis(30),
            }),
            Arc::new(StubSource {
                name: "two",
                offers: vec![
                    offer("two", "360", "10000", "200000", 200),
                    offer("too-small", "350", "100", "1000", 200),
                ],
                delay: Duration::from_millis(30),
            }),
        ],
        Duration::from_secs(1),
    );
    let started = Instant::now();
    let response = service
        .search(P2pSearchQuery {
            fiat: "amd".into(),
            asset: "usdt".into(),
            side: P2pSide::BuyCrypto,
            amount: Some(50_000.0),
            asset_amount: None,
            network: None,
            payment_method: None,
            merchant_only: Some(true),
            min_orders: Some(50),
            min_completion_rate: Some(0.95),
            limit: Some(10),
            sources: None,
        })
        .await
        .unwrap();

    assert!(started.elapsed() < Duration::from_millis(55));
    assert_eq!(response.offers.len(), 2);
    assert_eq!(response.offers[0].source, "two");
    assert!(response.sources.iter().all(|source| source.ok));
}

#[tokio::test]
async fn times_out_one_source_without_losing_other_results() {
    let service = P2pSearchService::with_sources(
        vec![
            Arc::new(StubSource {
                name: "fast",
                offers: vec![offer("fast", "360", "1", "100000", 20)],
                delay: Duration::ZERO,
            }),
            Arc::new(StubSource {
                name: "slow",
                offers: Vec::new(),
                delay: Duration::from_millis(100),
            }),
        ],
        Duration::from_millis(10),
    );
    let response = service
        .search(P2pSearchQuery {
            fiat: "AMD".into(),
            asset: "USDT".into(),
            side: P2pSide::BuyCrypto,
            amount: None,
            asset_amount: None,
            network: None,
            payment_method: None,
            merchant_only: None,
            min_orders: None,
            min_completion_rate: None,
            limit: None,
            sources: None,
        })
        .await
        .unwrap();

    assert_eq!(response.offers.len(), 1);
    assert_eq!(
        response.sources.iter().filter(|source| source.ok).count(),
        1
    );
}

#[tokio::test]
async fn queries_only_requested_sources() {
    let service = P2pSearchService::with_sources(
        vec![
            Arc::new(StubSource {
                name: "one",
                offers: vec![offer("one", "362", "1", "100000", 20)],
                delay: Duration::ZERO,
            }),
            Arc::new(StubSource {
                name: "two",
                offers: vec![offer("two", "360", "1", "100000", 20)],
                delay: Duration::ZERO,
            }),
        ],
        Duration::from_secs(1),
    );

    let response = service
        .search(P2pSearchQuery {
            fiat: "AMD".into(),
            asset: "USDT".into(),
            side: P2pSide::BuyCrypto,
            amount: None,
            asset_amount: None,
            network: None,
            payment_method: None,
            merchant_only: None,
            min_orders: None,
            min_completion_rate: None,
            limit: None,
            sources: Some("TWO".into()),
        })
        .await
        .unwrap();

    assert_eq!(response.sources.len(), 1);
    assert_eq!(response.sources[0].source, "two");
    assert_eq!(response.offers.len(), 1);
    assert_eq!(response.offers[0].source, "two");
}

#[tokio::test]
async fn unavailable_requested_source_returns_an_empty_result() {
    let service = P2pSearchService::with_sources(
        vec![Arc::new(StubSource {
            name: "one",
            offers: vec![offer("one", "362", "1", "100000", 20)],
            delay: Duration::ZERO,
        })],
        Duration::from_secs(1),
    );

    let response = service
        .search(P2pSearchQuery {
            fiat: "AMD".into(),
            asset: "USDT".into(),
            side: P2pSide::BuyCrypto,
            amount: None,
            asset_amount: None,
            network: None,
            payment_method: None,
            merchant_only: None,
            min_orders: None,
            min_completion_rate: None,
            limit: None,
            sources: Some("whitebird".into()),
        })
        .await
        .expect("an unavailable catalog source must not fail the whole route search");

    assert!(response.offers.is_empty());
    assert!(response.sources.is_empty());
}

#[test]
fn reports_only_configured_search_sources() {
    let service = P2pSearchService::with_sources(
        vec![
            Arc::new(StubSource {
                name: "one",
                offers: Vec::new(),
                delay: Duration::ZERO,
            }),
            Arc::new(StubSource {
                name: "two",
                offers: Vec::new(),
                delay: Duration::ZERO,
            }),
        ],
        Duration::from_secs(1),
    );

    assert_eq!(
        service.searchable_sources(),
        HashSet::from(["one".to_string(), "two".to_string()])
    );
    assert!(!service.searchable_sources().contains("whitebird"));
}

#[test]
fn reports_route_provider_names_separately() {
    let service = P2pSearchService::with_sources(
        vec![Arc::new(StubSource {
            name: "one",
            offers: Vec::new(),
            delay: Duration::ZERO,
        })],
        Duration::from_secs(1),
    )
    .with_route_providers(vec![Arc::new(StubRouteProvider)]);

    assert_eq!(
        service.route_provider_names(),
        HashSet::from(["test-intents".to_string()])
    );
    assert!(!service.searchable_sources().contains("test-intents"));
}

#[tokio::test]
async fn p2p_search_refreshes_on_every_request() {
    let service = P2pSearchService::with_sources(
        vec![Arc::new(StubSource {
            name: "cached",
            offers: vec![offer("cached", "360", "1", "100000", 20)],
            delay: Duration::ZERO,
        })],
        Duration::from_secs(1),
    )
    .with_cache_ttl(Duration::from_secs(1));
    let query = P2pSearchQuery {
        fiat: "AMD".into(),
        asset: "USDT".into(),
        side: P2pSide::BuyCrypto,
        amount: None,
        asset_amount: None,
        network: None,
        payment_method: None,
        merchant_only: None,
        min_orders: None,
        min_completion_rate: None,
        limit: None,
        sources: None,
    };

    let first = service.search(query.clone()).await.unwrap();
    let second = service.search(query).await.unwrap();
    assert!(!first.cached);
    assert!(!second.cached);
    assert!(second.sources.iter().all(|source| !source.cached));
    assert_eq!(first.offers, second.offers);
}

#[tokio::test]
async fn direct_exchanger_search_keeps_its_cache() {
    let mut direct_offer = offer("direct", "360", "1", "100000", 20);
    direct_offer.market = P2pOfferMarket::DirectExchange;
    let service = P2pSearchService::with_sources(
        vec![Arc::new(DirectStubSource(StubSource {
            name: "direct",
            offers: vec![direct_offer],
            delay: Duration::ZERO,
        }))],
        Duration::from_secs(1),
    )
    .with_cache_ttl(Duration::from_secs(1));
    let query = P2pSearchQuery {
        fiat: "AMD".into(),
        asset: "USDT".into(),
        side: P2pSide::BuyCrypto,
        amount: Some(10_000.0),
        asset_amount: None,
        network: None,
        payment_method: None,
        merchant_only: None,
        min_orders: None,
        min_completion_rate: None,
        limit: Some(20),
        sources: None,
    };

    let first = service
        .search_market(query.clone(), Some(P2pOfferMarket::DirectExchange))
        .await
        .unwrap();
    let second = service
        .search_market(query, Some(P2pOfferMarket::DirectExchange))
        .await
        .unwrap();
    assert!(!first.cached);
    assert!(second.cached);
    assert_eq!(first.offers, second.offers);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn provider_snapshot_keeps_bank_offers_beyond_display_limit() {
    let mut offers = (0..75)
        .map(|index| offer("binance", &format!("{}", index + 300), "1", "100000", 20))
        .collect::<Vec<_>>();
    let mut bank_offer = offer("binance", "400", "1", "100000", 20);
    bank_offer.payment_methods = vec!["Kaspi Bank".into()];
    offers.push(bank_offer);
    let service = P2pSearchService::with_sources(
        vec![Arc::new(StubSource {
            name: "binance",
            offers,
            delay: Duration::ZERO,
        })],
        Duration::from_secs(1),
    );
    let query = P2pSearchQuery {
        fiat: "AMD".into(),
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
        sources: None,
    };
    assert_eq!(
        service.search(query.clone()).await.unwrap().offers.len(),
        60
    );
    let response = service
        .search(P2pSearchQuery {
            payment_method: Some("Kaspi Bank".into()),
            ..query
        })
        .await
        .unwrap();
    assert_eq!(response.offers.len(), 1);
    assert_eq!(response.offers[0].payment_methods, ["Kaspi Bank"]);
}

#[tokio::test]
async fn source_specific_search_does_not_replace_the_full_provider_snapshot() {
    let service = P2pSearchService::with_sources(
        vec![
            Arc::new(StubSource {
                name: "binance",
                offers: vec![offer("binance", "400", "1", "100000", 20)],
                delay: Duration::ZERO,
            }),
            Arc::new(StubSource {
                name: "bitget",
                offers: vec![offer("bitget", "410", "1", "100000", 20)],
                delay: Duration::ZERO,
            }),
        ],
        Duration::from_secs(1),
    );
    let query = P2pSearchQuery {
        fiat: "AMD".into(),
        asset: "USDT".into(),
        side: P2pSide::BuyCrypto,
        amount: None,
        asset_amount: None,
        network: None,
        payment_method: None,
        merchant_only: None,
        min_orders: None,
        min_completion_rate: None,
        limit: Some(20),
        sources: None,
    };
    let only_bitget = service
        .search(P2pSearchQuery {
            sources: Some("bitget".into()),
            ..query.clone()
        })
        .await
        .unwrap();
    assert_eq!(only_bitget.offers.len(), 1);

    let full = service.search(query.clone()).await.unwrap();
    assert_eq!(full.offers.len(), 2);
    assert!(full.offers.iter().any(|offer| offer.source == "binance"));
    assert!(full.offers.iter().any(|offer| offer.source == "bitget"));

    service.cache_provider_snapshot(&query, None, only_bitget);
    let cached = service.provider_snapshot(&query, None).unwrap();
    assert_eq!(cached.offers.len(), 2);

    let selected = service
        .provider_snapshot(
            &P2pSearchQuery {
                sources: Some("binance".into()),
                min_orders: Some(10),
                ..query
            },
            None,
        )
        .unwrap();
    assert_eq!(selected.source, "provider_snapshot");
    assert_eq!(selected.offers.len(), 1);
    assert_eq!(selected.offers[0].source, "binance");
    assert_eq!(selected.sources.len(), 1);
    assert_eq!(selected.sources[0].source, "binance");
}

#[tokio::test]
async fn p2p_snapshot_survives_a_failed_direct_provider() {
    let service = P2pSearchService::with_sources(
        vec![
            Arc::new(StubSource {
                name: "binance",
                offers: vec![offer("binance", "400", "1", "100000", 20)],
                delay: Duration::ZERO,
            }),
            Arc::new(FailingDirectStubSource),
        ],
        Duration::from_secs(1),
    );
    let query = P2pSearchQuery {
        fiat: "AMD".into(),
        asset: "USDT".into(),
        side: P2pSide::BuyCrypto,
        amount: None,
        asset_amount: None,
        network: None,
        payment_method: None,
        merchant_only: None,
        min_orders: None,
        min_completion_rate: None,
        limit: Some(40),
        sources: None,
    };
    let first = service.search(query.clone()).await.unwrap();
    let second = service.search(query.clone()).await.unwrap();
    assert!(!first.cached);
    assert!(!second.cached);
    assert!(service.provider_snapshot(&query, None).is_none());
    let p2p = service
        .provider_snapshot(
            &P2pSearchQuery {
                sources: Some("binance".into()),
                ..query
            },
            Some(P2pOfferMarket::P2p),
        )
        .unwrap();
    assert_eq!(p2p.offers.len(), 1);
    assert_eq!(p2p.offers[0].source, "binance");
}

#[tokio::test]
async fn transient_provider_failure_is_retried_before_finishing_search() {
    let attempts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let service = P2pSearchService::with_sources(
        vec![Arc::new(FlakyStubSource {
            attempts: attempts.clone(),
        })],
        Duration::from_secs(1),
    );
    let response = service
        .search(P2pSearchQuery {
            fiat: "AMD".into(),
            asset: "USDT".into(),
            side: P2pSide::BuyCrypto,
            amount: Some(10_000.0),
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
        .unwrap();
    assert_eq!(attempts.load(std::sync::atomic::Ordering::SeqCst), 2);
    assert_eq!(response.offers.len(), 1);
    assert!(response.sources[0].ok);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn concurrent_searches_do_not_query_the_same_provider_at_once() {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    let active = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let service = P2pSearchService::with_sources(
        vec![Arc::new(ConcurrentStubSource {
            active,
            peak: peak.clone(),
        })],
        Duration::from_secs(1),
    );
    let query = P2pSearchQuery {
        fiat: "AMD".into(),
        asset: "USDT".into(),
        side: P2pSide::BuyCrypto,
        amount: Some(10_000.0),
        asset_amount: None,
        network: None,
        payment_method: None,
        merchant_only: None,
        min_orders: None,
        min_completion_rate: None,
        limit: Some(20),
        sources: None,
    };
    let (first, second) = tokio::join!(
        service.search(query.clone()),
        service.search(P2pSearchQuery {
            amount: Some(20_000.0),
            ..query
        })
    );
    assert_eq!(first.unwrap().offers.len(), 1);
    assert_eq!(second.unwrap().offers.len(), 1);
    assert_eq!(peak.load(SeqCst), 1);
}

#[tokio::test]
async fn a_failed_venue_is_not_hidden_by_its_previous_offers() {
    let attempts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let service = P2pSearchService::with_sources(
        vec![
            Arc::new(FailsAfterFirstStubSource {
                attempts: attempts.clone(),
            }),
            Arc::new(FailingDirectStubSource),
        ],
        Duration::from_secs(1),
    );
    let query = P2pSearchQuery {
        fiat: "AMD".into(),
        asset: "USDT".into(),
        side: P2pSide::BuyCrypto,
        amount: Some(10_000.0),
        asset_amount: None,
        network: None,
        payment_method: None,
        merchant_only: None,
        min_orders: None,
        min_completion_rate: None,
        limit: Some(20),
        sources: None,
    };
    let first = service.search(query.clone()).await.unwrap();
    let second = service.search(query).await.unwrap();
    assert_eq!(first.offers.len(), 1);
    assert!(second.offers.is_empty());
    assert_eq!(attempts.load(std::sync::atomic::Ordering::SeqCst), 3);
    assert!(second
        .sources
        .iter()
        .any(|source| source.source == "binance" && !source.ok && !source.cached));
}

#[test]
fn payment_filter_keeps_opaque_ids_but_rejects_known_mismatch() {
    let mut numeric = offer("bybit", "360", "1", "100000", 20);
    numeric.payment_methods = vec!["18".into(), "40".into()];
    assert_eq!(
        numeric.payment_method_match("Sberbank"),
        PaymentMethodMatch::Unknown
    );

    let known = offer("bitget", "360", "1", "100000", 20);
    assert_eq!(
        known.payment_method_match("Ameriabank"),
        PaymentMethodMatch::No
    );
    assert_eq!(
        known.payment_method_match("ID Bank"),
        PaymentMethodMatch::Exact
    );

    let mut cash = offer("skylabs", "360", "1", "100000", 20);
    cash.payment_methods = vec!["SkyLabs ATM".into()];
    assert_eq!(cash.payment_method_match("Cash"), PaymentMethodMatch::No);
    canonicalize_offer_payment_methods(
        &mut cash,
        &BTreeMap::from([("Cash".into(), vec!["SkyLabs ATM".into()])]),
    );
    assert_eq!(cash.payment_method_match("Cash"), PaymentMethodMatch::Exact);

    let mut generic = offer("okx", "360", "1", "100000", 20);
    generic.payment_methods = vec!["bank".into()];
    assert_eq!(
        generic.payment_method_match("Kaspi Bank"),
        PaymentMethodMatch::Unknown
    );
    generic.payment_methods = vec!["Bank Transfer".into(), "Monobank (Card)".into()];
    assert_eq!(
        generic.payment_method_match("Kaspi Bank"),
        PaymentMethodMatch::No
    );
    assert_eq!(
        generic.payment_method_match("Monobank"),
        PaymentMethodMatch::Exact
    );
}

#[test]
fn georgian_banks_do_not_match_other_countries_by_substring() {
    let mut listing = offer("binance", "2.6", "1", "100000", 20);
    for (georgian, foreign) in [
        ("Halyk Bank Georgia", "Halyk Bank"),
        ("VTB Bank Georgia", "VTB Bank"),
        ("TBC Bank Georgia", "TBC Bank Uzbekistan"),
        ("PASHA Bank Georgia", "PASHA Bank Azerbaijan"),
    ] {
        listing.payment_methods = vec![foreign.into()];
        assert_eq!(
            listing.payment_method_match(georgian),
            PaymentMethodMatch::No
        );
        listing.payment_methods = vec![georgian.into()];
        assert_eq!(
            listing.payment_method_match(georgian),
            PaymentMethodMatch::Exact
        );
    }
    listing.payment_methods = vec!["TBCbank".into()];
    canonicalize_offer_payment_methods(
        &mut listing,
        &BTreeMap::from([(
            "TBC Bank Georgia".into(),
            vec!["TBC Bank".into(), "TBCbank".into()],
        )]),
    );
    assert_eq!(
        listing.payment_method_match("TBC Bank Georgia"),
        PaymentMethodMatch::Exact
    );
    listing.payment_methods = vec!["18".into()];
    assert_eq!(
        listing.payment_method_match("TBC Bank Georgia"),
        PaymentMethodMatch::Unknown
    );
}

#[tokio::test]
async fn market_stream_does_not_wait_for_either_partition_and_replaces_its_quotes() {
    let query = P2pSearchQuery {
        fiat: "AMD".into(),
        asset: "USDT".into(),
        side: P2pSide::BuyCrypto,
        amount: Some(10000.0),
        asset_amount: None,
        network: None,
        payment_method: None,
        merchant_only: None,
        min_orders: None,
        min_completion_rate: None,
        limit: Some(5),
        sources: None,
    };
    for direct_first in [true, false] {
        let (ads, ads_rx) = mpsc::channel(1);
        let (direct, direct_rx) = mpsc::channel(1);
        let (tx, mut rx) = mpsc::channel::<P2pSearchResponse>(1);
        let snapshot = |exchange, price: &str| {
            let ad = if exchange {
                offer("whitebird", price, "1", "100000", 0)
                    .with_market(P2pOfferMarket::DirectExchange)
            } else {
                offer("bybit", price, "1", "100000", 0)
            };
            build_search_response(query.clone(), &[ad], vec![], false, "provider", false, None)
        };
        let drive = async {
            let (first, second) = if direct_first {
                (&direct, &ads)
            } else {
                (&ads, &direct)
            };
            first.send(snapshot(direct_first, "400")).await.unwrap();
            assert_eq!(rx.recv().await.unwrap().offers.len(), 1);
            second.send(snapshot(!direct_first, "410")).await.unwrap();
            assert_eq!(rx.recv().await.unwrap().offers.len(), 2);
            first.send(snapshot(direct_first, "390")).await.unwrap();
            let latest = rx.recv().await.unwrap();
            assert_eq!(latest.offers.len(), 2);
            assert_eq!(latest.offers[0].price, "390");
            drop((ads, direct));
        };
        tokio::time::timeout(Duration::from_secs(1), async {
            tokio::join!(
                publish_market_partitions(&query, ads_rx, direct_rx, &tx),
                drive
            );
        })
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn usdt_rub_keeps_matching_exchange_and_p2p_offers_before_the_leg_limit() {
    for side in [P2pSide::BuyCrypto, P2pSide::SellCrypto] {
        let buy = side == P2pSide::BuyCrypto;
        let mut exchange = offer("bestchange", "90", "0", "100000", 100);
        exchange.market = P2pOfferMarket::DirectExchange;
        exchange.fiat = "RUB".into();
        exchange.side = side;
        exchange.network = Some("tron".into());
        exchange.payment_methods = vec!["SBP".into()];
        let mut ads = (0..124)
            .map(|id| {
                let mut other = exchange.clone();
                other.ad_id = id.to_string();
                other.price = if buy { "85" } else { "95" }.into();
                if id % 2 == 0 {
                    other.network = Some("ethereum".into());
                } else {
                    other.available_asset = "1".into();
                }
                other
            })
            .collect::<Vec<_>>();
        ads.push(exchange.clone());
        let mut p2p = exchange;
        p2p.market = P2pOfferMarket::P2p;
        p2p.source = "rapira".into();
        p2p.network = None;
        let service = P2pSearchService::with_sources(
            vec![
                Arc::new(DirectStubSource(StubSource {
                    name: "bestchange",
                    offers: ads,
                    delay: Duration::ZERO,
                })),
                Arc::new(StubSource {
                    name: "rapira",
                    offers: vec![p2p],
                    delay: Duration::ZERO,
                }),
            ],
            Duration::from_secs(1),
        );
        let query = if buy {
            json!({"source_fiat":"RUB", "source_amount":22500, "source_payment_method":"SBP",
                   "target_fiat":"USDT", "target_network":"trc20", "methods":"p2p,exchanger"})
        } else {
            json!({"source_fiat":"USDT", "source_amount":250, "source_network":"trc20",
                   "target_fiat":"RUB", "target_payment_method":"SBP", "methods":"p2p,exchanger"})
        };
        let response = service
            .search_routes(serde_json::from_value(query).unwrap())
            .await
            .unwrap();
        let mut sources = response
            .routes
            .iter()
            .map(|route| {
                assert!(route.payment_methods_verified);
                let offer = route
                    .entry_offer
                    .as_ref()
                    .or(route.exit_offer.as_ref())
                    .unwrap();
                assert_eq!(offer.price, "90");
                offer.source.as_str()
            })
            .collect::<Vec<_>>();
        sources.sort();
        assert_eq!(sources, ["bestchange", "rapira"], "{side:?}");
    }
}

#[tokio::test]
async fn partial_snapshot_keeps_matching_venues_and_fetches_missing_networks() {
    let market = Some(P2pOfferMarket::DirectExchange);
    let mut cached = offer("whitebird", "92", "0", "100000", 100);
    cached.market = P2pOfferMarket::DirectExchange;
    cached.fiat = "RUB".into();
    cached.network = Some("tron".into());
    cached.payment_methods = vec!["SBP".into()];
    let mut matching = cached.clone();
    matching.source = "bestchange".into();
    matching.ad_id = "live".into();
    let mut other_network = matching.clone();
    other_network.network = Some("ethereum".into());
    other_network.ad_id = "cached".into();

    let direct = |name, offers| {
        Arc::new(DirectStubSource(StubSource {
            name,
            offers,
            delay: Duration::ZERO,
        })) as Arc<dyn P2pSource>
    };
    let service = P2pSearchService::with_sources(
        vec![
            direct("whitebird", vec![]),
            direct("bestchange", vec![matching]),
            Arc::new(FailingDirectStubSource),
        ],
        Duration::from_secs(1),
    );
    let broad: P2pSearchQuery = serde_json::from_value(json!({
        "fiat":"RUB", "asset":"USDT", "side":"buy", "limit":100,
        "sources":"bestchange,whitebird"
    }))
    .unwrap();
    let offers = [cached, other_network];
    service.cache_provider_snapshot(
        &broad,
        market,
        build_search_response(
            broad.clone(),
            &offers,
            source_statuses_from_offers(&offers),
            false,
            "provider",
            false,
            Some(Utc::now()),
        ),
    );
    let query = P2pSearchQuery {
        network: Some("tron".into()),
        amount: Some(25_000.0),
        payment_method: Some("SBP".into()),
        ..broad
    };
    let (tx, mut rx) = mpsc::channel(8);
    let response = service
        .stream_search_market(query, tx, market)
        .await
        .unwrap();
    assert_eq!(response.offers.len(), 2);
    assert!(response.offers.iter().any(|offer| offer.ad_id == "live"));
    assert_eq!(response.sources.len(), 2);
    assert!(response
        .sources
        .iter()
        .any(|s| s.source == "whitebird" && s.cached));
    assert!(response
        .sources
        .iter()
        .any(|s| s.source == "bestchange" && !s.cached));
    assert_eq!(rx.recv().await.unwrap().offers.len(), 1);
    assert_eq!(rx.recv().await.unwrap().offers, response.offers);
}
