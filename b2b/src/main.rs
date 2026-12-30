mod b2b;
mod http;
use axum::{
    extract::DefaultBodyLimit,
    routing::{delete, get, post},
    Router,
};
use pay3flow_runtime::{
    self as runtime, config, core, core::jwt::Jwt, db, route_engine, route_execution,
};
#[derive(Clone)]
pub struct B2bState {
    pub pool: db::DbPool,
    pub jwt: Jwt,
    pub wallets: pay3flow_wallets::Service,
    pub b2b: b2b::Service,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let (cfg, pool) = runtime::connect(12).await?;
    let wallets = pay3flow_wallets::Service::build(
        pool.clone(),
        &cfg.ap_origin,
        &cfg.secrets_key,
        &cfg.jwt_secret,
    )?;
    let near_intents = runtime::refreshing_catalog(&cfg)?;
    let b2b = crate::b2b::Service::new(
        pool.clone(),
        near_intents,
        &cfg.secrets_key,
        cfg.b2b_fee_recipient.clone(),
        cfg.b2b_margin_bps,
        cfg.b2b_margin_cap_bps,
        std::time::Duration::from_secs(cfg.b2b_quote_ttl_secs),
        cfg.ap_origin.clone(),
    )
    .with_enabled(cfg.b2b_enabled)
    .with_wallet_origin(cfg.b2b_wallet_origin.clone())?
    .with_route_pilot(&cfg)?;
    if b2b.is_enabled() && b2b.fee_recipient().is_none() {
        tracing::warn!(
            "B2B_FEE_RECIPIENT is not configured; the B2B API will quote without margin"
        );
    }
    b2b.clone().start();

    let routes = router(B2bState {
        pool: pool.clone(),
        jwt: Jwt::new(&cfg.jwt_secret),
        wallets,
        b2b,
    });
    runtime::serve(cfg, pool, routes).await
}
pub fn router(state: B2bState) -> Router {
    Router::new()
        .route("/api/v1/quotes", post(http::create_quote))
        .route("/api/v1/transfers", post(http::create_transfer))
        .route("/api/v1/transfers", get(http::list_transfers))
        .route("/api/v1/transfers/:id", get(http::get_transfer))
        .route("/api/v1/transfers/:id/cancel", post(http::cancel_transfer))
        .route("/api/v1/payments", post(http::create_checkout))
        .route("/api/b2b/routes", get(http::route_pilot))
        .route("/api/b2b/testnet", get(http::testnet_capability))
        .route(
            "/api/b2b/routes/preview",
            post(http::preview_routes).layer(DefaultBodyLimit::max(4096)),
        )
        .route(
            "/api/b2b/routes/checkout",
            post(http::create_route_checkout).layer(DefaultBodyLimit::max(4096)),
        )
        .route("/api/v1/receiving-assets", get(http::receiving_assets))
        .route(
            "/api/v1/receiving-assets/validate",
            post(http::validate_receiving_address),
        )
        .route("/pay/:token", get(http::checkout_page))
        .route("/pay/:token/status", get(http::checkout_status))
        .route("/pay/:token/quote", post(http::checkout_requote))
        .route("/api/b2b/webhooks", post(http::create_webhook))
        .route("/api/b2b/orders", get(http::list_orders))
        .route("/api/b2b/analytics", get(http::analytics))
        .route("/api/b2b/activity", get(http::activity))
        .route("/api/b2b/session/chains", get(http::wallet_chains))
        .route(
            "/api/b2b/session/challenge",
            post(http::wallet_challenge).layer(DefaultBodyLimit::max(4096)),
        )
        .route(
            "/api/b2b/session/proof",
            post(http::wallet_proof).layer(DefaultBodyLimit::max(4096)),
        )
        .route("/api/b2b/session", delete(http::revoke_wallet_session))
        .route(
            "/api/b2b/project-token-environment",
            get(http::project_token_environment),
        )
        .route(
            "/api/b2b/projects",
            get(http::projects).post(http::create_project),
        )
        .route(
            "/api/b2b/projects/:project_id/tokens",
            get(http::project_tokens).post(http::create_project_token),
        )
        .route(
            "/api/b2b/projects/:project_id/tokens/:token_id",
            axum::routing::delete(http::revoke_project_token),
        )
        .route(
            "/api/b2b/projects/:project_id/tokens/:token_id/test-checkout",
            post(http::create_testnet_checkout).layer(DefaultBodyLimit::max(4096)),
        )
        .route(
            "/api/b2b/projects/:project_id/activity",
            get(http::project_activity),
        )
        .with_state(state)
}
