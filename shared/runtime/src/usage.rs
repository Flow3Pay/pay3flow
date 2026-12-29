//! Request accounting runs on every public route, including non-B2B endpoints.
use crate::db::DbPool;
use axum::{
    extract::{Request, State},
    http::{header, StatusCode},
    middleware::Next,
    response::Response,
};
use chrono::{DateTime, Timelike, Utc};
use std::time::Instant;
use uuid::Uuid;
/// Count every request a project key authenticated, into the hourly buckets the
/// portal's Activity page reads (§5.2, §5.3.2). The prefix is attributed only
/// when the handler did not answer `401`, so an unverified secret can never
/// inflate another key's counters, and the write happens off the response path.
pub async fn record_key_usage(
    State(pool): State<crate::db::DbPool>,
    request: Request,
    next: Next,
) -> Response {
    let prefix = secret_prefix(
        request
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok()),
    );
    let started = Instant::now();
    let response = next.run(request).await;
    let status = response.status();
    let Some(prefix) = prefix.filter(|_| status != StatusCode::UNAUTHORIZED) else {
        return response;
    };
    let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    tokio::spawn(async move {
        let recorded = match id_by_prefix(&pool, &prefix).await {
            Ok(Some(key_id)) => {
                record_usage(&pool, key_id, status.as_u16(), latency_ms, Utc::now()).await
            }
            Ok(None) => return,
            Err(error) => Err(error),
        };
        if let Err(error) = recorded {
            tracing::warn!(error = %error, "api key usage accounting failed");
        }
    });
    response
}

fn hour_bucket(now: DateTime<Utc>) -> DateTime<Utc> {
    now.date_naive()
        .and_hms_opt(now.hour(), 0, 0)
        .expect("hour truncation is valid")
        .and_utc()
}

/// Atomically upsert one hourly usage row. Latency percentiles are left null
/// until the rollup job fills them; the sum is enough for the live limit meter.
pub async fn record_usage(
    pool: &DbPool,
    key_id: Uuid,
    status: u16,
    latency_ms: u64,
    now: DateTime<Utc>,
) -> Result<(), anyhow::Error> {
    let bucket = hour_bucket(now);
    let is_4xx = i64::from((400..500).contains(&status));
    let is_5xx = i64::from((500..600).contains(&status));
    let latency = i64::try_from(latency_ms).unwrap_or(i64::MAX);
    let client = pool.get().await?;
    client
        .execute(
            "INSERT INTO b2b_api_key_usage \
                (key_id, bucket_start, requests, errors_4xx, errors_5xx, latency_sum_ms) \
             VALUES ($1, $2, 1, $3, $4, $5) \
             ON CONFLICT (key_id, bucket_start) DO UPDATE SET \
                requests = b2b_api_key_usage.requests + 1, \
                errors_4xx = b2b_api_key_usage.errors_4xx + EXCLUDED.errors_4xx, \
                errors_5xx = b2b_api_key_usage.errors_5xx + EXCLUDED.errors_5xx, \
                latency_sum_ms = b2b_api_key_usage.latency_sum_ms + EXCLUDED.latency_sum_ms",
            &[&key_id, &bucket, &is_4xx, &is_5xx, &latency],
        )
        .await?;
    client
        .execute(
            "UPDATE b2b_api_keys SET last_used_at = $2 WHERE id = $1",
            &[&key_id, &now],
        )
        .await?;
    Ok(())
}

/// Resolve a key id from its public prefix. The usage middleware calls this
/// only after a handler has already proven the secret, so the prefix alone is
/// enough to attribute the request.
pub async fn id_by_prefix(pool: &DbPool, prefix: &str) -> Result<Option<Uuid>, anyhow::Error> {
    let client = pool.get().await?;
    Ok(client
        .query_opt("SELECT id FROM b2b_api_keys WHERE prefix = $1", &[&prefix])
        .await?
        .map(|row| row.get("id")))
}

/// The lookup prefix of an `sk_` bearer, or `None` for any other credential.
pub fn secret_prefix(authorization: Option<&str>) -> Option<String> {
    let token = bearer_token(authorization)?;
    token
        .starts_with("sk_")
        .then(|| token.chars().take(16).collect())
}

/// Strip `Bearer ` and return the raw token, if present.
pub fn bearer_token<'a>(authorization: Option<&'a str>) -> Option<&'a str> {
    authorization
        .map(str::trim)
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|value| !value.is_empty())
}
