use crate::{
    config::Config,
    db::DbPool,
    networks::{
        canonical_address, canonical_network, canonicalize_any, is_supported_network, NETWORKS,
    },
    scoring::{entry_weight, evaluate, level_for_risk, Breakdown, Entry, Finding, SCORE_VERSION},
};
use axum::{
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::{delete, get},
    Json, Router,
};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;
use tokio_postgres::Row;
use uuid::Uuid;

#[derive(Clone)]
pub struct AppState {
    pub pool: DbPool,
    pub cfg: Arc<Config>,
}

#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    fn bad(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message: message.into(),
        }
    }
    fn unauthorized() -> Self {
        Self {
            status: StatusCode::UNAUTHORIZED,
            message: "invalid or missing FlowAML API key".into(),
        }
    }
    fn not_found() -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            message: "entry not found".into(),
        }
    }
}

impl From<deadpool_postgres::PoolError> for ApiError {
    fn from(error: deadpool_postgres::PoolError) -> Self {
        tracing::error!(error = %error, "flowaml.database.pool_failed");
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: "database unavailable".into(),
        }
    }
}

impl From<tokio_postgres::Error> for ApiError {
    fn from(error: tokio_postgres::Error) -> Self {
        tracing::error!(error = %error, "flowaml.database.query_failed");
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: "database operation failed".into(),
        }
    }
}

impl From<serde_json::Error> for ApiError {
    fn from(error: serde_json::Error) -> Self {
        tracing::error!(error = %error, "flowaml.json.failed");
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: "serialization failed".into(),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({ "error": self.message }))).into_response()
    }
}

pub fn router(state: AppState) -> Router {
    let protected = Router::new()
        .route("/v1/check", get(check))
        .route("/v1/entries", get(list_entries).post(create_entry))
        .route("/v1/entries/:id", delete(delete_entry))
        .route("/v1/sanctions", get(list_sanctions).post(create_sanction))
        .route("/v1/frozen", get(list_frozen).post(create_frozen))
        .route("/v1/labels", get(list_labels).post(create_label))
        .route("/v1/meta", get(meta))
        .route("/v1/requests", get(list_requests))
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            require_auth,
        ));
    Router::new()
        .route("/health", get(health))
        .merge(protected)
        .with_state(state)
}

async fn require_auth(State(state): State<AppState>, request: Request, next: Next) -> Response {
    if state.cfg.api_key.is_none() || authorized(&state.cfg, request.headers()) {
        return next.run(request).await;
    }
    ApiError::unauthorized().into_response()
}

fn authorized(cfg: &Config, headers: &HeaderMap) -> bool {
    let Some(expected) = cfg.api_key.as_deref() else {
        return true;
    };
    let bearer = headers
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| {
            value
                .strip_prefix("Bearer ")
                .or_else(|| value.strip_prefix("bearer "))
        })
        .map(str::trim);
    let spider = headers
        .get("x-spider-key")
        .and_then(|value| value.to_str().ok())
        .map(str::trim);
    let api = headers
        .get("x-api-key")
        .and_then(|value| value.to_str().ok())
        .map(str::trim);
    [bearer, spider, api]
        .into_iter()
        .flatten()
        .any(|candidate| constant_time_eq(candidate, expected))
}

fn constant_time_eq(left: &str, right: &str) -> bool {
    let left = left.as_bytes();
    let right = right.as_bytes();
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        == 0
}

async fn health(State(state): State<AppState>) -> Response {
    match crate::db::ping(&state.pool).await {
        Ok(()) => Json(json!({
            "status": "ok",
            "service": "flowaml",
            "version": SCORE_VERSION,
        }))
        .into_response(),
        Err(error) => {
            tracing::warn!(error = %error, "flowaml.health.failed");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "status": "unavailable", "service": "flowaml" })),
            )
                .into_response()
        }
    }
}

#[derive(Debug, Deserialize)]
struct CheckQuery {
    address: String,
    network: String,
    #[serde(default)]
    refresh: Option<String>,
}

#[derive(Debug, Serialize)]
struct CheckResponse {
    network: String,
    address: String,
    score: i64,
    rating: String,
    risk_score: i64,
    risk: i64,
    level: String,
    status: String,
    findings: Vec<Finding>,
    breakdown: Breakdown,
    checked_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
    cached: bool,
    version: String,
}

async fn check(
    State(state): State<AppState>,
    Query(query): Query<CheckQuery>,
) -> Result<Json<CheckResponse>, ApiError> {
    let network =
        canonical_network(&query.network).ok_or_else(|| ApiError::bad("unsupported network"))?;
    if !is_supported_network(&network) {
        return Err(ApiError::bad("unsupported network"));
    }
    let address = canonical_address(&network, &query.address).map_err(ApiError::bad)?;
    let refresh = matches!(
        query.refresh.as_deref().map(str::trim),
        Some("1" | "true" | "yes")
    );
    let client = state.pool.get().await?;

    if !refresh {
        if let Some(row) = client
            .query_opt(
                "SELECT score, rating, risk_score, findings, breakdown, checked_at, expires_at \
                 FROM aml_checks WHERE network=$1 AND address=$2 AND expires_at>now()",
                &[&network, &address],
            )
            .await?
        {
            let response = cached_response(&network, &address, &row)?;
            record_request(&client, &response).await?;
            return Ok(Json(response));
        }
    }

    let entries: Vec<Entry> = client
        .query(
            "SELECT kind, category, label, source, reference, risk_weight \
             FROM aml_entries WHERE active=TRUE AND address=$1 \
             AND (network=$2 OR network='any') ORDER BY risk_weight DESC, id ASC",
            &[&address, &network],
        )
        .await?
        .iter()
        .map(entry_from_row)
        .collect();
    let (risk_score, score, rating, findings, breakdown) = evaluate(&network, &address, &entries);
    let now = Utc::now();
    let expires_at = now + Duration::seconds(state.cfg.cache_ttl_secs);
    let findings_json = serde_json::to_value(&findings)?;
    let breakdown_json = serde_json::to_value(&breakdown)?;
    client
        .execute(
            "INSERT INTO aml_checks(network,address,score,rating,risk_score,findings,breakdown,checked_at,expires_at) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) \
             ON CONFLICT(network,address) DO UPDATE SET score=EXCLUDED.score, rating=EXCLUDED.rating, \
             risk_score=EXCLUDED.risk_score, findings=EXCLUDED.findings, breakdown=EXCLUDED.breakdown, \
             checked_at=EXCLUDED.checked_at, expires_at=EXCLUDED.expires_at",
            &[
                &network,
                &address,
                &(score as i16),
                &rating,
                &(risk_score as i16),
                &findings_json,
                &breakdown_json,
                &now,
                &expires_at,
            ],
        )
        .await?;
    let response = CheckResponse {
        network,
        address,
        score,
        rating: rating.to_string(),
        risk_score,
        risk: risk_score,
        level: level_for_risk(risk_score).to_string(),
        status: "completed".into(),
        findings,
        breakdown,
        checked_at: now,
        expires_at,
        cached: false,
        version: SCORE_VERSION.into(),
    };
    record_request(&client, &response).await?;
    Ok(Json(response))
}

fn cached_response(network: &str, address: &str, row: &Row) -> Result<CheckResponse, ApiError> {
    let score: i16 = row.get(0);
    let rating: String = row.get(1);
    let risk_score: i16 = row.get(2);
    let findings: Vec<Finding> = serde_json::from_value(row.get(3))?;
    let breakdown: Breakdown = serde_json::from_value(row.get(4))?;
    Ok(CheckResponse {
        network: network.to_string(),
        address: address.to_string(),
        score: i64::from(score),
        rating,
        risk_score: i64::from(risk_score),
        risk: i64::from(risk_score),
        level: level_for_risk(i64::from(risk_score)).to_string(),
        status: "completed".into(),
        findings,
        breakdown,
        checked_at: row.get(5),
        expires_at: row.get(6),
        cached: true,
        version: SCORE_VERSION.into(),
    })
}

async fn record_request(
    client: &deadpool_postgres::Client,
    response: &CheckResponse,
) -> Result<(), ApiError> {
    client
        .execute(
            "INSERT INTO aml_requests(id,network,address,score,risk_score,rating,cached,findings_count) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
            &[
                &Uuid::new_v4(),
                &response.network,
                &response.address,
                &(response.score as i16),
                &(response.risk_score as i16),
                &response.rating,
                &response.cached,
                &(response.findings.len() as i32),
            ],
        )
        .await?;
    Ok(())
}

fn entry_from_row(row: &Row) -> Entry {
    Entry {
        kind: row.get(0),
        category: row.get(1),
        label: row.get(2),
        source: row.get(3),
        reference: row.get(4),
        risk_weight: i64::from(row.get::<_, i32>(5)),
        metadata: Value::Null,
    }
}

#[derive(Debug, Serialize)]
struct EntryResponse {
    id: i64,
    network: String,
    address: String,
    kind: String,
    category: String,
    label: String,
    source: String,
    reference: Option<String>,
    risk_weight: i64,
    active: bool,
    metadata: Value,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl EntryResponse {
    fn from_row(row: &Row) -> Self {
        Self {
            id: row.get("id"),
            network: row.get("network"),
            address: row.get("address"),
            kind: row.get("kind"),
            category: row.get("category"),
            label: row.get("label"),
            source: row.get("source"),
            reference: row.get("reference"),
            risk_weight: i64::from(row.get::<_, i32>("risk_weight")),
            active: row.get("active"),
            metadata: row.get("metadata"),
            created_at: row.get("created_at"),
            updated_at: row.get("updated_at"),
        }
    }
}

#[derive(Debug, Deserialize, Default)]
struct ListParams {
    #[serde(default)]
    network: Option<String>,
    #[serde(default)]
    address: Option<String>,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    active: Option<bool>,
    #[serde(default)]
    limit: Option<i64>,
}

async fn list_entries(
    State(state): State<AppState>,
    Query(params): Query<ListParams>,
) -> Result<Json<Vec<EntryResponse>>, ApiError> {
    list_entries_inner(&state, params).await
}

async fn list_entries_inner(
    state: &AppState,
    params: ListParams,
) -> Result<Json<Vec<EntryResponse>>, ApiError> {
    let kind = match params
        .kind
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
    {
        None => None,
        Some(kind @ ("sanction" | "freeze" | "label")) => Some(kind.to_string()),
        Some(_) => return Err(ApiError::bad("kind must be sanction, freeze or label")),
    };
    let network = match params
        .network
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
    {
        None => None,
        Some(value) if value.eq_ignore_ascii_case("any") => Some("any".to_string()),
        Some(value) => {
            let canonical =
                canonical_network(value).ok_or_else(|| ApiError::bad("unsupported network"))?;
            if !is_supported_network(&canonical) {
                return Err(ApiError::bad("unsupported network"));
            }
            Some(canonical)
        }
    };
    let address = match params
        .address
        .as_deref()
        .map(str::trim)
        .filter(|a| !a.is_empty())
    {
        None => None,
        Some(value) => {
            let Some(network) = network.as_deref() else {
                return Err(ApiError::bad("network is required with an address filter"));
            };
            let canonical = if network == "any" {
                canonicalize_any(value).map_err(ApiError::bad)?
            } else {
                canonical_address(network, value).map_err(ApiError::bad)?
            };
            Some(canonical)
        }
    };
    let limit = params.limit.unwrap_or(100).clamp(1, 500);
    let client = state.pool.get().await?;
    let rows = client
        .query(
            "SELECT * FROM aml_entries \
             WHERE ($1::text IS NULL OR kind=$1) \
             AND ($2::text IS NULL OR network=$2) \
             AND ($3::text IS NULL OR address=$3) \
             AND ($4::bool IS NULL OR active=$4) \
             ORDER BY created_at DESC, id DESC LIMIT $5",
            &[&kind, &network, &address, &params.active, &limit],
        )
        .await?;
    Ok(Json(rows.iter().map(EntryResponse::from_row).collect()))
}

async fn list_sanctions(
    State(state): State<AppState>,
    Query(mut params): Query<ListParams>,
) -> Result<Json<Vec<EntryResponse>>, ApiError> {
    params.kind = Some("sanction".into());
    list_entries_inner(&state, params).await
}

async fn list_frozen(
    State(state): State<AppState>,
    Query(mut params): Query<ListParams>,
) -> Result<Json<Vec<EntryResponse>>, ApiError> {
    params.kind = Some("freeze".into());
    list_entries_inner(&state, params).await
}

async fn list_labels(
    State(state): State<AppState>,
    Query(mut params): Query<ListParams>,
) -> Result<Json<Vec<EntryResponse>>, ApiError> {
    params.kind = Some("label".into());
    list_entries_inner(&state, params).await
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct EntryInput {
    #[serde(default)]
    kind: Option<String>,
    address: String,
    #[serde(default)]
    network: Option<String>,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    reference: Option<String>,
    #[serde(default)]
    risk_weight: Option<i64>,
    #[serde(default)]
    metadata: Option<Value>,
}

async fn create_entry(
    State(state): State<AppState>,
    Json(input): Json<EntryInput>,
) -> Result<Json<EntryResponse>, ApiError> {
    if input.kind.is_none() {
        return Err(ApiError::bad("kind is required"));
    }
    insert_entry(&state, input).await
}

async fn create_with_kind(
    state: &AppState,
    mut body: Value,
    kind: &str,
) -> Result<Json<EntryResponse>, ApiError> {
    let Some(object) = body.as_object_mut() else {
        return Err(ApiError::bad("request body must be a JSON object"));
    };
    if object.contains_key("kind") {
        return Err(ApiError::bad("kind is fixed on this endpoint"));
    }
    object.insert("kind".into(), json!(kind));
    let input: EntryInput =
        serde_json::from_value(body).map_err(|_| ApiError::bad("invalid entry payload"))?;
    insert_entry(state, input).await
}

async fn create_sanction(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Result<Json<EntryResponse>, ApiError> {
    create_with_kind(&state, body, "sanction").await
}

async fn create_frozen(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Result<Json<EntryResponse>, ApiError> {
    create_with_kind(&state, body, "freeze").await
}

async fn create_label(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Result<Json<EntryResponse>, ApiError> {
    create_with_kind(&state, body, "label").await
}

async fn insert_entry(
    state: &AppState,
    input: EntryInput,
) -> Result<Json<EntryResponse>, ApiError> {
    let kind = input
        .kind
        .as_deref()
        .map(str::trim)
        .filter(|kind| matches!(*kind, "sanction" | "freeze" | "label"))
        .ok_or_else(|| ApiError::bad("kind must be sanction, freeze or label"))?
        .to_string();
    let network = match input
        .network
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
    {
        None => "any".to_string(),
        Some(value) if value.eq_ignore_ascii_case("any") => "any".to_string(),
        Some(value) => {
            let canonical =
                canonical_network(value).ok_or_else(|| ApiError::bad("unsupported network"))?;
            if !is_supported_network(&canonical) {
                return Err(ApiError::bad("unsupported network"));
            }
            canonical
        }
    };
    let address = if network == "any" {
        canonicalize_any(&input.address).map_err(ApiError::bad)?
    } else {
        canonical_address(&network, &input.address).map_err(ApiError::bad)?
    };
    let category = normalize_category(input.category.as_deref().unwrap_or(match kind.as_str() {
        "sanction" => "sanctioned",
        "freeze" => "frozen",
        _ => "high_risk",
    }))?;
    let label = normalize_text(
        input.label.as_deref().unwrap_or(match kind.as_str() {
            "sanction" => "Sanctioned address",
            "freeze" => "Frozen address",
            _ => "Risk label",
        }),
        "label",
        256,
    )?;
    let source = normalize_text(input.source.as_deref().unwrap_or("manual"), "source", 128)?;
    let reference = match input
        .reference
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty())
    {
        None => None,
        Some(value) if value.chars().count() <= 512 => Some(value.to_string()),
        Some(_) => return Err(ApiError::bad("reference is too long")),
    };
    if let Some(weight) = input.risk_weight {
        if !(0..=100).contains(&weight) {
            return Err(ApiError::bad("risk_weight must be between 0 and 100"));
        }
    }
    let risk_weight = entry_weight(&kind, &category, input.risk_weight);
    let metadata = input.metadata.unwrap_or_else(|| json!({}));
    if !metadata.is_object() {
        return Err(ApiError::bad("metadata must be a JSON object"));
    }
    let client = state.pool.get().await?;
    let row = client
        .query_one(
            "INSERT INTO aml_entries(network,address,kind,category,label,source,reference,risk_weight,metadata) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) \
             ON CONFLICT(network,address,kind,category,label) DO UPDATE SET \
             source=EXCLUDED.source, reference=EXCLUDED.reference, risk_weight=EXCLUDED.risk_weight, \
             metadata=EXCLUDED.metadata, active=TRUE, updated_at=now() RETURNING *",
            &[
                &network,
                &address,
                &kind,
                &category,
                &label,
                &source,
                &reference,
                &(risk_weight as i32),
                &metadata,
            ],
        )
        .await?;
    Ok(Json(EntryResponse::from_row(&row)))
}

fn normalize_category(raw: &str) -> Result<String, ApiError> {
    let value = raw.trim().to_ascii_lowercase().replace([' ', '-'], "_");
    if value.is_empty()
        || value.len() > 32
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
    {
        return Err(ApiError::bad(
            "category must use lowercase letters, digits and underscores",
        ));
    }
    Ok(value)
}

fn normalize_text(raw: &str, field: &str, max_chars: usize) -> Result<String, ApiError> {
    let value = raw.trim();
    if value.is_empty() {
        return Err(ApiError::bad(format!("{field} must not be empty")));
    }
    if value.chars().count() > max_chars {
        return Err(ApiError::bad(format!("{field} is too long")));
    }
    if value.chars().any(char::is_control) {
        return Err(ApiError::bad(format!(
            "{field} contains control characters"
        )));
    }
    Ok(value.to_string())
}

async fn delete_entry(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let client = state.pool.get().await?;
    let deleted = client
        .execute("DELETE FROM aml_entries WHERE id=$1", &[&id])
        .await?;
    if deleted == 0 {
        return Err(ApiError::not_found());
    }
    Ok(Json(json!({ "deleted": true, "id": id })))
}

async fn meta(State(state): State<AppState>) -> Json<Value> {
    Json(json!({
        "service": "flowaml",
        "version": SCORE_VERSION,
        "networks": NETWORKS,
        "scoring": {
            "scale": [1, 10],
            "bands": [
                { "min": 1, "max": 3, "rating": "danger" },
                { "min": 4, "max": 7, "rating": "mistrust" },
                { "min": 8, "max": 10, "rating": "safe" }
            ],
            "note": "Higher score means a safer wallet. Scores are informational and never block wallet use."
        },
        "cache_ttl_secs": state.cfg.cache_ttl_secs,
        "auth_required": state.cfg.api_key.is_some()
    }))
}

#[derive(Debug, Deserialize, Default)]
struct RequestParams {
    #[serde(default)]
    network: Option<String>,
    #[serde(default)]
    address: Option<String>,
    #[serde(default)]
    limit: Option<i64>,
}

#[derive(Debug, Serialize)]
struct RequestResponse {
    id: Uuid,
    network: String,
    address: String,
    score: Option<i64>,
    risk_score: Option<i64>,
    rating: Option<String>,
    cached: bool,
    findings_count: i64,
    requested_at: DateTime<Utc>,
}

async fn list_requests(
    State(state): State<AppState>,
    Query(params): Query<RequestParams>,
) -> Result<Json<Vec<RequestResponse>>, ApiError> {
    let network = match params
        .network
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
    {
        None => None,
        Some(value) => {
            let canonical =
                canonical_network(value).ok_or_else(|| ApiError::bad("unsupported network"))?;
            if !is_supported_network(&canonical) {
                return Err(ApiError::bad("unsupported network"));
            }
            Some(canonical)
        }
    };
    let address = match params
        .address
        .as_deref()
        .map(str::trim)
        .filter(|a| !a.is_empty())
    {
        None => None,
        Some(value) => {
            let Some(network) = network.as_deref() else {
                return Err(ApiError::bad("network is required with an address filter"));
            };
            Some(canonical_address(network, value).map_err(ApiError::bad)?)
        }
    };
    let limit = params.limit.unwrap_or(100).clamp(1, 500);
    let client = state.pool.get().await?;
    let rows = client
        .query(
            "SELECT id,network,address,score,risk_score,rating,cached,findings_count,requested_at \
             FROM aml_requests \
             WHERE ($1::text IS NULL OR network=$1) AND ($2::text IS NULL OR address=$2) \
             ORDER BY requested_at DESC LIMIT $3",
            &[&network, &address, &limit],
        )
        .await?;
    Ok(Json(
        rows.iter()
            .map(|row| {
                let score: Option<i16> = row.get(3);
                let risk_score: Option<i16> = row.get(4);
                RequestResponse {
                    id: row.get(0),
                    network: row.get(1),
                    address: row.get(2),
                    score: score.map(i64::from),
                    risk_score: risk_score.map(i64::from),
                    rating: row.get(5),
                    cached: row.get(6),
                    findings_count: i64::from(row.get::<_, i32>(7)),
                    requested_at: row.get(8),
                }
            })
            .collect(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_key_accepts_all_supported_headers() {
        let cfg = Config {
            database_url: "postgres://unused".into(),
            bind: "127.0.0.1:8787".parse().unwrap(),
            api_key: Some("secret-key".into()),
            cache_ttl_secs: 60,
        };
        let mut headers = HeaderMap::new();
        assert!(!authorized(&cfg, &headers));
        headers.insert("x-spider-key", "wrong".parse().unwrap());
        assert!(!authorized(&cfg, &headers));
        headers.insert("x-spider-key", "secret-key".parse().unwrap());
        assert!(authorized(&cfg, &headers));
        headers.remove("x-spider-key");
        headers.insert("authorization", "Bearer secret-key".parse().unwrap());
        assert!(authorized(&cfg, &headers));
        headers.insert("authorization", "Bearer other".parse().unwrap());
        assert!(!authorized(&cfg, &headers));
    }

    #[test]
    fn open_mode_allows_requests_without_a_key() {
        let cfg = Config {
            database_url: "postgres://unused".into(),
            bind: "127.0.0.1:8787".parse().unwrap(),
            api_key: None,
            cache_ttl_secs: 60,
        };
        assert!(authorized(&cfg, &HeaderMap::new()));
    }

    #[test]
    fn categories_are_normalized_and_validated() {
        assert_eq!(normalize_category(" High Risk ").unwrap(), "high_risk");
        assert!(normalize_category("").is_err());
        assert!(normalize_category("bad/value").is_err());
    }
}
