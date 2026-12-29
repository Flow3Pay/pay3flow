use crate::{anonymous, db::DbPool};
use axum::{
    extract::State,
    http::{header::CONTENT_TYPE, HeaderValue, Request, Response, StatusCode},
    middleware,
    response::IntoResponse,
    routing::get,
    Router,
};
use std::time::Duration;
use tower_http::classify::ServerErrorsFailureClass;
use tower_http::cors::CorsLayer;
use tower_http::trace::{DefaultMakeSpan, TraceLayer};
use tracing::Level;

async fn count(pool: &DbPool, sql: &str) -> i64 {
    let Ok(client) = pool.get().await else {
        return 0;
    };
    client
        .query_one(sql, &[])
        .await
        .map(|row| row.get(0))
        .unwrap_or_default()
}

pub const SEARCHES_LAST_HOUR: &str = "SELECT COUNT(*)::BIGINT FROM route_searches \
                 WHERE created_at >= now() - INTERVAL '1 hour'";
pub const COUNT_COMPLETED_LAST_HOUR: &str = "SELECT COUNT(*)::BIGINT FROM route_executions \
             WHERE status = 'completed' AND updated_at >= now() - INTERVAL '1 hour'";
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
        .layer(middleware::from_fn_with_state(
            pool,
            crate::usage::record_key_usage,
        ))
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
    let completed_swaps_last_hour = count(&pool, COUNT_COMPLETED_LAST_HOUR).await;
    let swap_searches_last_hour = count(&pool, SEARCHES_LAST_HOUR).await;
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

pub fn is_b2b_path(path: &str) -> bool {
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
    use axum::routing::post;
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

use crate::core::error::AppError;
use axum::http::{header::AUTHORIZATION, HeaderMap};
use uuid::Uuid;
pub fn authenticated_subject(
    jwt: &crate::core::jwt::Jwt,
    headers: &HeaderMap,
) -> Result<Uuid, AppError> {
    let token = bearer_token(headers)?;
    let sub = jwt
        .verify(token)
        .map_err(|_| AppError::Unauthorized("invalid or expired token".into()))?;
    Uuid::parse_str(&sub).map_err(|_| AppError::Unauthorized("malformed token subject".into()))
}

fn bearer_token(headers: &HeaderMap) -> Result<&str, AppError> {
    let Some(raw) = headers.get(AUTHORIZATION) else {
        return Err(AppError::Unauthorized(
            "missing authorization header".into(),
        ));
    };
    let raw = raw.to_str().unwrap_or_default();
    raw.strip_prefix("Bearer ")
        .filter(|token| !token.is_empty())
        .ok_or_else(|| AppError::Unauthorized("invalid authorization header".into()))
}

/// Exercise both sides of the users/OTC boundary without linking either
/// application to the other. The wallet URL prefix is kept for existing clients.
#[cfg(feature = "test-support")]
pub async fn assert_wallet_routes(router: Router, is_users: bool) {
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    for path in [
        "/api/otc/session",
        "/api/otc/wallet/challenge",
        "/api/otc/avatar",
        "/api/otc/config",
        "/ws/otc/chat",
    ] {
        let response = client
            .get(format!("http://{address}{path}"))
            .send()
            .await
            .unwrap();
        let wallet = !matches!(path, "/api/otc/config" | "/ws/otc/chat");
        assert_eq!(
            response.status() != StatusCode::NOT_FOUND,
            wallet == is_users,
            "{path}"
        );
        if is_users && path == "/api/otc/session" {
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
            assert!(response.headers()["cache-control"]
                .to_str()
                .unwrap()
                .contains("no-store"));
        }
    }
    server.abort();
}
