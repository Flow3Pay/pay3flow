mod ws;
use axum::{routing::get, Router};
use pay3flow_otc::{otc, OtcState};
use pay3flow_runtime as runtime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    if std::env::args().nth(1).as_deref() == Some("--intents-sponsor") {
        return otc::run_intents_sponsor().await;
    }
    let (cfg, pool) = runtime::connect(20).await?;
    let otc = otc::Service::build(
        pool.clone(),
        &cfg.ap_origin,
        &cfg.secrets_key,
        &cfg.jwt_secret,
    )?
    .with_near_intents(runtime::refreshing_catalog(&cfg)?)
    .with_telegram(Some(runtime::offers::OfferNotifier(pool.clone())));
    otc.start();
    let routes = router(OtcState {
        otc,
        market_prices: runtime::market_prices::MarketPriceService::new()?,
    });
    runtime::serve(cfg, pool, routes).await
}
pub fn router(state: OtcState) -> Router {
    let test_otc = crate::otc::TestOtc::default();
    Router::new()
        .route("/ws/otc", get(move |ws| ws::ws(ws, test_otc.clone())))
        .route("/ws/otc/chat", get(crate::otc::chat::ws))
        .merge(crate::otc::http::router())
        .with_state(state)
}

#[tokio::test]
async fn otc_serves_trading_and_leaves_wallet_routes_to_users() {
    let pool = runtime::db::build_pool_for_tests();
    let secret = "test-secret-with-at-least-thirty-two-bytes";
    let otc = otc::Service::build(pool, "https://example.org", secret, secret).unwrap();
    let routes = router(OtcState {
        otc,
        market_prices: runtime::market_prices::MarketPriceService::new().unwrap(),
    });
    runtime::http::assert_wallet_routes(routes, false).await;
}
