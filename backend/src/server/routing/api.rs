use std::time::Duration;

use axum::extract::{DefaultBodyLimit, State};
use axum::http::{header::CONTENT_TYPE, HeaderValue, Request, Response, StatusCode};
use axum::middleware;
use axum::response::IntoResponse;
use axum::routing::{delete, get, post, put};
use axum::Router;
use scalar_api_reference::axum::scalar_response;
use serde_json::json;
use tower_http::classify::ServerErrorsFailureClass;
use tower_http::cors::CorsLayer;
use tower_http::trace::{DefaultMakeSpan, TraceLayer};
use tracing::Level;

use crate::core::state::AppState;
use crate::db::DbPool;
use crate::external_reviews;
use crate::market_prices;
use crate::server::openapi;
use crate::server::routing::{
    activitypub, anonymous, auth, b2b, banks, crypto_tokens, exchange, matcher, networks, oauth,
    p2p, pairs, payments, payments_ws, providers, rates, referrals, route_executions, share_links,
    solver, ws,
};
use crate::services::state::{B2bState, OtcState, UsersState};

pub fn users(state: UsersState) -> Router {
    crate::otc::http::user_routes()
        .route("/api/anonymous/register", post(anonymous::register))
        .route("/api/auth/register", post(auth::register))
        .route("/api/auth/login", post(auth::login))
        .route("/api/auth/me", get(auth::me))
        .route("/api/referrals/me", get(referrals::profile))
        .route("/api/auth/oauth/{provider}", post(oauth::oauth))
        .with_state(state)
}

pub fn otc(state: OtcState) -> Router {
    let test_otc = crate::otc::TestOtc::default();
    Router::new()
        .route(
            "/ws/otc",
            get(move |ws| crate::server::routing::otc::ws(ws, test_otc.clone())),
        )
        .route("/ws/otc/chat", get(crate::otc::chat::ws))
        .merge(crate::otc::http::router())
        .with_state(state)
}

pub fn b2b(state: B2bState) -> Router {
    Router::new()
        .route("/api/v1/quotes", post(b2b::create_quote))
        .route("/api/v1/transfers", post(b2b::create_transfer))
        .route("/api/v1/transfers", get(b2b::list_transfers))
        .route("/api/v1/transfers/:id", get(b2b::get_transfer))
        .route("/api/v1/transfers/:id/cancel", post(b2b::cancel_transfer))
        .route("/api/v1/payments", post(b2b::create_checkout))
        .route("/api/b2b/routes", get(b2b::route_pilot))
        .route("/api/b2b/testnet", get(b2b::testnet_capability))
        .route(
            "/api/b2b/routes/preview",
            post(b2b::preview_routes).layer(DefaultBodyLimit::max(4096)),
        )
        .route(
            "/api/b2b/routes/checkout",
            post(b2b::create_route_checkout).layer(DefaultBodyLimit::max(4096)),
        )
        .route("/api/v1/receiving-assets", get(b2b::receiving_assets))
        .route(
            "/api/v1/receiving-assets/validate",
            post(b2b::validate_receiving_address),
        )
        .route("/pay/:token", get(b2b::checkout_page))
        .route("/pay/:token/status", get(b2b::checkout_status))
        .route("/pay/:token/quote", post(b2b::checkout_requote))
        .route("/api/b2b/webhooks", post(b2b::create_webhook))
        .route("/api/b2b/orders", get(b2b::list_orders))
        .route("/api/b2b/analytics", get(b2b::analytics))
        .route("/api/b2b/activity", get(b2b::activity))
        .route("/api/b2b/session/chains", get(b2b::wallet_chains))
        .route(
            "/api/b2b/session/challenge",
            post(b2b::wallet_challenge).layer(DefaultBodyLimit::max(4096)),
        )
        .route(
            "/api/b2b/session/proof",
            post(b2b::wallet_proof).layer(DefaultBodyLimit::max(4096)),
        )
        .route("/api/b2b/session", delete(b2b::revoke_wallet_session))
        .route(
            "/api/b2b/project-token-environment",
            get(b2b::project_token_environment),
        )
        .route(
            "/api/b2b/projects",
            get(b2b::projects).post(b2b::create_project),
        )
        .route(
            "/api/b2b/projects/:project_id/tokens",
            get(b2b::project_tokens).post(b2b::create_project_token),
        )
        .route(
            "/api/b2b/projects/:project_id/tokens/:token_id",
            axum::routing::delete(b2b::revoke_project_token),
        )
        .route(
            "/api/b2b/projects/:project_id/tokens/:token_id/test-checkout",
            post(b2b::create_testnet_checkout).layer(DefaultBodyLimit::max(4096)),
        )
        .route(
            "/api/b2b/projects/:project_id/activity",
            get(b2b::project_activity),
        )
        .with_state(state)
}

pub fn swap(state: AppState, b2b_enabled: bool) -> Router {
    let scalar_configuration = json!({
        "url": "/openapi.json",
        "pageTitle": "Pay3Flow API Reference",
        "hideClientButton": true,
        "hideModels": false
    });

    // `scalar_api_reference` 0.1.x does not include its `scalar.js` asset in
    // the published crate. Its router therefore serves an HTML page that
    // points at a guaranteed 404 (`/scalar/scalar.js`). Use the crate's CDN
    // fallback instead, which keeps the documentation page functional.
    let scalar_routes = Router::new()
        .route(
            "/scalar",
            get(move || {
                let configuration = scalar_configuration.clone();
                async move { scalar_response(&configuration, None) }
            }),
        )
        .with_state(());

    Router::new()
        .merge(scalar_routes)
        .merge(crate::hex::router())
        .route(
            "/openapi.json",
            get(openapi::document).with_state(b2b_enabled),
        )
        .route("/api/share-links", post(share_links::create))
        .route("/api/share-links/:id", get(share_links::get))
        .route("/ws", get(ws::ws_handler))
        .route("/ws/rates", get(rates::rates_ws))
        .route("/ws/payments", get(payments_ws::payments_ws))
        .route("/ws/p2p/routes", get(p2p::routes_ws))
        .route("/api/payments", post(payments::create))
        .route("/api/payments", get(payments::list))
        .route("/api/payments/:id", get(payments::get))
        .route("/api/exchange/orders", post(exchange::create_order))
        .route("/api/exchange/orders", get(exchange::list_orders))
        .route("/api/exchange/corridors", get(exchange::list_corridors))
        .route("/api/exchange/orders/:id", get(exchange::get_order))
        .route("/api/exchange/orders/:id/quotes", get(exchange::get_quotes))
        .route("/api/exchange/orders/:id/live", get(exchange::live_routes))
        .route(
            "/api/exchange/orders/:id/discover",
            post(exchange::discover_solvers),
        )
        .route(
            "/api/exchange/orders/:id/auction",
            post(exchange::run_auction),
        )
        .route(
            "/api/exchange/orders/:id/confirm",
            post(exchange::confirm_order),
        )
        .route(
            "/api/exchange/orders/:id/funding/confirm",
            post(exchange::confirm_funding),
        )
        .route(
            "/api/exchange/orders/:id/manual-review",
            get(exchange::get_manual_review),
        )
        .route(
            "/api/exchange/orders/:id/settlement",
            get(exchange::get_settlement),
        )
        .route(
            "/api/exchange/orders/:id/ledger",
            get(exchange::get_ledger_operations),
        )
        .route("/api/exchange/orders/:id/proofs", get(exchange::get_proofs))
        .route(
            "/api/exchange/orders/:id/proof",
            post(exchange::submit_proof),
        )
        .route(
            "/api/debug/exchange/orders/:id/audit",
            get(exchange::get_audit_events),
        )
        .route(
            "/api/exchange/orders/:id/cancel",
            post(exchange::cancel_order),
        )
        .route("/api/solver/orders/open", get(solver::open_orders))
        .route("/api/solver/orders/:id/quotes", post(solver::submit_quote))
        .route("/api/exchange-pairs", get(pairs::list))
        .route("/api/admin/exchange-pairs", post(pairs::admin_create))
        .route("/api/admin/exchange-pairs/:id", post(pairs::admin_update))
        .route(
            "/api/admin/exchange/controls",
            get(exchange::admin_get_controls).post(exchange::admin_update_controls),
        )
        .route(
            "/api/admin/exchange/corridors/:id",
            post(exchange::admin_set_corridor_enabled),
        )
        .route(
            "/api/admin/exchange/solvers/:id",
            post(exchange::admin_set_solver_status),
        )
        .route(
            "/api/admin/exchange/orders/:id/manual-review",
            post(exchange::admin_resolve_manual_review),
        )
        .route(
            "/api/admin/exchange/orders/:id/dispute",
            post(exchange::admin_resolve_dispute),
        )
        .route("/api/banks", get(banks::list))
        .route("/api/networks", get(networks::list))
        .route("/api/crypto-tokens", get(crypto_tokens::list))
        .route("/api/market-prices", get(market_prices::market_prices))
        .route(
            "/api/reference-rates",
            get(crate::reference_rates::reference_rates),
        )
        .route(
            "/api/reviews/providers/:slug",
            get(external_reviews::provider_reviews),
        )
        .route(
            "/api/reviews/profile",
            get(external_reviews::profile_reviews),
        )
        .route("/api/market-values", post(market_prices::market_values))
        .route("/api/p2p/search", get(p2p::search))
        .route("/api/p2p/futures", get(p2p::futures))
        .route("/api/p2p/routes", get(p2p::routes))
        .route("/api/p2p/discovery", get(super::discovery::search))
        .route("/ws/p2p/discovery", get(super::discovery::socket))
        .route("/api/p2p/route-activity", get(p2p::route_activity))
        .route("/api/p2p/route-executions", post(route_executions::create))
        .route(
            "/api/p2p/route-executions/prepare",
            post(route_executions::prepare),
        )
        .route("/api/p2p/route-executions/:id", get(route_executions::get))
        .route(
            "/api/p2p/route-executions/:id/submissions",
            post(route_executions::submit),
        )
        .route("/api/service-executions/open", post(p2p::open_execution))
        .route("/api/route-instructions/open", post(p2p::open_instruction))
        .route("/api/services/:id/vote", put(p2p::set_vote))
        .route("/api/routes/:route_id/vote", put(p2p::set_route_vote))
        .route("/api/admin/banks", post(banks::admin_create))
        .route(
            "/api/admin/banks/:name/status",
            post(banks::admin_set_status),
        )
        .route("/api/providers", get(providers::list))
        .route(
            "/api/providers/:slug/statistics",
            get(crate::provider_profile::statistics),
        )
        .route("/api/providers/:provider/webhooks", post(payments::webhook))
        .route("/api/debug/quote", post(rates::debug_quote))
        .route("/routing/fallback", post(matcher::fallback))
        .route("/.well-known/webfinger", get(activitypub::webfinger))
        .route("/actor", get(activitypub::actor_collection))
        .route("/actor/:handle", get(activitypub::actor_document_by_handle))
        .route(
            "/marketplace/resources/exchange",
            get(activitypub::exchange_resource),
        )
        .route(
            "/marketplace/proposals/exchange",
            get(activitypub::exchange_proposal),
        )
        .route(
            "/marketplace/interfaces/exchange",
            get(activitypub::exchange_interface),
        )
        .route(
            "/marketplace/shapes/exchange-input",
            get(activitypub::exchange_input_shape),
        )
        .route(
            "/marketplace/shapes/exchange-output",
            get(activitypub::exchange_output_shape),
        )
        .route("/marketplace/preview", post(activitypub::exchange_preview))
        .route("/candidates", get(activitypub::candidates))
        .route("/api/debug/task", post(activitypub::debug_task))
        .route("/inbox", post(activitypub::inbox_shared))
        .route("/inbox/:handle", post(activitypub::inbox_named))
        .with_state(state)
}

/// Install the same outer layers once, including in the combined local server.
pub fn serve(routes: Router, pool: DbPool, b2b_enabled: bool) -> Router {
    routes
        .route("/health", get(health).post(health))
        .route("/health/ready", get(ready).with_state(pool.clone()))
        .route("/metrics", get(metrics).with_state(pool.clone()))
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(DefaultMakeSpan::new().level(Level::INFO))
                .on_request(observe_request)
                .on_response(
                    |response: &Response<_>, latency: Duration, _span: &tracing::Span| {
                        let status = response.status();
                        crate::observability::request_finished(status.as_u16(), latency);
                        if status.is_client_error() || status.is_server_error() {
                            tracing::error!(%status, ?latency, "request failed");
                        } else {
                            tracing::info!(%status, ?latency, "request ok");
                        }
                    },
                )
                .on_failure(
                    |class: ServerErrorsFailureClass, latency: Duration, _span: &tracing::Span| {
                        tracing::error!(class = ?class, ?latency, "request error");
                    },
                ),
        )
        .layer(CorsLayer::permissive())
        .layer(middleware::from_fn_with_state(
            pool.clone(),
            anonymous::track_request,
        ))
        .layer(middleware::from_fn_with_state(pool, b2b::record_key_usage))
        .layer(middleware::from_fn_with_state(b2b_enabled, b2b_launch_gate))
}

pub async fn health() -> &'static str {
    "ok"
}

/// `GET /health/ready` — liveness plus a database round-trip. Readiness has to
/// touch the pool: a process whose pool can no longer hand out a connection
/// still answers /health, and without this the Ingress keeps sending it API
/// traffic it can only hang on.
pub async fn ready(State(pool): State<DbPool>) -> impl IntoResponse {
    match crate::db::ping(&pool).await {
        Ok(()) => (StatusCode::OK, "ok"),
        Err(error) => {
            tracing::error!(error = %error, "readiness probe could not reach the database");
            (StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
        }
    }
}

fn observe_request<B>(_: &Request<B>, _: &tracing::Span) {
    crate::observability::request_started();
}

pub async fn metrics(
    State(pool): State<DbPool>,
) -> Result<impl IntoResponse, crate::core::error::AppError> {
    let (anonymous_users, registered_users) =
        anonymous::count_users(&pool).await.unwrap_or_default();
    let (
        active_anonymous_users_last_7_days,
        active_anonymous_users_previous_7_days,
        sessions_last_7_days,
        sessions_previous_7_days,
    ) = anonymous::activity_counts(&pool).await?;
    let completed_swaps_last_hour = route_executions::count_completed_last_hour(&pool)
        .await
        .unwrap_or_default();
    let swap_searches_last_hour =
        crate::service_reputation::ServiceReputation::count_searches_last_hour(&pool)
            .await
            .unwrap_or_default();
    Ok((
        [(
            CONTENT_TYPE,
            HeaderValue::from_static("text/plain; version=0.0.4; charset=utf-8"),
        )],
        crate::observability::render(
            anonymous_users,
            registered_users,
            completed_swaps_last_hour,
            swap_searches_last_hour,
            active_anonymous_users_last_7_days,
            active_anonymous_users_previous_7_days,
            sessions_last_7_days,
            sessions_previous_7_days,
        ),
    ))
}

pub(crate) fn is_b2b_path(path: &str) -> bool {
    ["/api/v1", "/api/b2b", "/pay"].iter().any(|prefix| {
        path == *prefix
            || path
                .strip_prefix(prefix)
                .is_some_and(|suffix| suffix.starts_with('/'))
    })
}

async fn b2b_launch_gate(
    State(enabled): State<bool>,
    request: Request<axum::body::Body>,
    next: middleware::Next,
) -> axum::response::Response {
    if !enabled && is_b2b_path(request.uri().path()) {
        return StatusCode::NOT_FOUND.into_response();
    }
    next.run(request).await
}

#[cfg(test)]
mod launch_gate_tests {
    use super::*;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    #[tokio::test]
    async fn release_gate_blocks_registered_b2b_handlers_before_side_effects() {
        for enabled in [false, true] {
            let calls = Arc::new(AtomicUsize::new(0));
            let writes = calls.clone();
            let app = Router::new()
                .route(
                    "/api/v1/quotes",
                    post(move || {
                        let writes = writes.clone();
                        async move {
                            writes.fetch_add(1, Ordering::SeqCst);
                            StatusCode::OK
                        }
                    }),
                )
                .route("/api/b2b/webhooks", post(|| async { StatusCode::OK }))
                .route("/pay/token", get(|| async { StatusCode::OK }))
                .route("/api/p2p/routes", get(|| async { StatusCode::OK }))
                .layer(middleware::from_fn_with_state(enabled, b2b_launch_gate));
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let server = tokio::spawn(async move {
                axum::serve(listener, app).await.unwrap();
            });
            let client = reqwest::Client::builder().no_proxy().build().unwrap();
            for (method, path) in [
                ("POST", "/api/v1/quotes"),
                ("POST", "/api/b2b/webhooks"),
                ("GET", "/pay/token"),
            ] {
                let response = client
                    .request(method.parse().unwrap(), format!("http://{address}{path}"))
                    .send()
                    .await
                    .unwrap();
                assert_eq!(
                    response.status(),
                    if enabled {
                        StatusCode::OK
                    } else {
                        StatusCode::NOT_FOUND
                    }
                );
            }
            assert_eq!(calls.load(Ordering::SeqCst), usize::from(enabled));
            let response = client
                .get(format!("http://{address}/api/p2p/routes"))
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            server.abort();
        }
    }
}
