//! HTTP surface for the B2B crypto routing API and the hosted payment page.

use std::time::Instant;

use axum::extract::{Path, Query, Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware::Next;
use axum::response::{Html, IntoResponse, Response};
use axum::Json;
use chrono::Utc;
use serde::Deserialize;
use uuid::Uuid;

use crate::b2b::activity::ActivityQuery;
use crate::b2b::model::{
    CreateCheckoutRequest, CreateTransferRequest, CreateWebhookRequest, QuoteRequest,
};
use crate::b2b::{keys, portal, wallet_login, Error};
use crate::core::error::AppError;
use crate::core::state::AppState;

use super::payments::auth_user_id;

const IDEMPOTENCY_HEADER: &str = "Idempotency-Key";

impl From<Error> for AppError {
    fn from(error: Error) -> Self {
        match error {
            Error::Invalid(message) => AppError::BadRequest(message),
            Error::Unauthorized(message) => AppError::Unauthorized(message),
            Error::NotFound => AppError::NotFound("transfer not found".into()),
            Error::Conflict(message) => AppError::Conflict(message),
            Error::Unavailable(message) => AppError::Unavailable(message),
            Error::Internal(error) => AppError::Internal(error),
        }
    }
}

fn idempotency_key(headers: &HeaderMap) -> Option<String> {
    headers
        .get(IDEMPOTENCY_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

/// `POST /api/v1/quotes`
pub async fn create_quote(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<QuoteRequest>,
) -> Result<Json<crate::b2b::model::QuoteView>, AppError> {
    let user_id = auth_user_id(&state, &headers)?;
    let quote = state
        .b2b
        .create_quote(user_id, &body, idempotency_key(&headers).as_deref())
        .await?;
    Ok(Json(quote))
}

/// `POST /api/v1/transfers`
pub async fn create_transfer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateTransferRequest>,
) -> Result<Json<crate::b2b::model::TransferView>, AppError> {
    let user_id = auth_user_id(&state, &headers)?;
    let key = idempotency_key(&headers)
        .ok_or_else(|| AppError::BadRequest("Idempotency-Key header is required".into()))?;
    let transfer = state.b2b.create_transfer(user_id, &body, &key).await?;
    Ok(Json(transfer))
}

/// `GET /api/v1/transfers/:id`
pub async fn get_transfer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<crate::b2b::model::TransferView>, AppError> {
    let transfer = match project_key(&state, &headers, keys::Scope::OrdersRead).await? {
        Some(key) => state.b2b.key_transfer(&key, id).await?,
        None => {
            state
                .b2b
                .transfer(auth_user_id(&state, &headers)?, id)
                .await?
        }
    };
    Ok(Json(transfer))
}

#[derive(Debug, Deserialize)]
pub struct ListQuery {
    #[serde(default)]
    pub limit: Option<i64>,
}

/// `GET /api/v1/transfers`
pub async fn list_transfers(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ListQuery>,
) -> Result<Json<Vec<crate::b2b::model::TransferView>>, AppError> {
    let limit = query.limit.unwrap_or(20);
    let transfers = match project_key(&state, &headers, keys::Scope::OrdersRead).await? {
        Some(key) => state.b2b.key_transfers(&key, limit).await?,
        None => {
            state
                .b2b
                .transfers(auth_user_id(&state, &headers)?, limit)
                .await?
        }
    };
    Ok(Json(transfers))
}

/// `POST /api/v1/transfers/:id/cancel`
pub async fn cancel_transfer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<crate::b2b::model::TransferView>, AppError> {
    let user_id = auth_user_id(&state, &headers)?;
    let transfer = state.b2b.cancel_transfer(user_id, id).await?;
    Ok(Json(transfer))
}

/// `POST /api/v1/payments` — quote plus a hosted checkout page.
pub async fn create_checkout(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateCheckoutRequest>,
) -> Result<Json<crate::b2b::model::CheckoutView>, AppError> {
    let idempotency = idempotency_key(&headers);
    let checkout = match project_key(&state, &headers, keys::Scope::OrdersWrite).await? {
        Some(key) => {
            state
                .b2b
                .create_key_checkout(&key, &body, idempotency.as_deref())
                .await?
        }
        None => {
            state
                .b2b
                .create_checkout(
                    auth_user_id(&state, &headers)?,
                    &body,
                    idempotency.as_deref(),
                )
                .await?
        }
    };
    Ok(Json(checkout))
}

async fn project_key(
    state: &AppState,
    headers: &HeaderMap,
    scope: keys::Scope,
) -> Result<Option<keys::AuthenticatedKey>, AppError> {
    let Some(secret) = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .filter(|value| value.starts_with("sk_"))
    else {
        return Ok(None);
    };
    let key = keys::authenticate(&state.pool, secret).await?;
    if key.env != keys::KeyEnv::Test || !key.allows(scope) {
        return Err(AppError::Forbidden(format!(
            "This operation requires a test token with {}",
            scope.as_str()
        )));
    }
    let now = Utc::now();
    if keys::over_daily_limit(&state.pool, &key, now).await? {
        return Err(AppError::RateLimited {
            message: format!(
                "This token reached its daily limit of {} requests",
                key.daily_request_limit
            ),
            limit: key.daily_request_limit,
            reset: keys::utc_day_bounds(now).1,
        });
    }
    Ok(Some(key))
}

/// Count every request a project key authenticated, into the hourly buckets the
/// portal's Activity page reads (§5.2, §5.3.2). The prefix is attributed only
/// when the handler did not answer `401`, so an unverified secret can never
/// inflate another key's counters, and the write happens off the response path.
pub async fn record_key_usage(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let prefix = keys::secret_prefix(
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
    let pool = state.pool.clone();
    tokio::spawn(async move {
        let recorded = match keys::id_by_prefix(&pool, &prefix).await {
            Ok(Some(key_id)) => {
                keys::record_usage(&pool, key_id, status.as_u16(), latency_ms, Utc::now()).await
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

fn portal_error(error: Error) -> AppError {
    match error {
        Error::NotFound => AppError::NotFound("Project or token not found".into()),
        other => other.into(),
    }
}

fn private_json(status: StatusCode, value: impl serde::Serialize) -> Response {
    (
        status,
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(value),
    )
        .into_response()
}

fn wallet_bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .filter(|value| wallet_login::is_wallet_session(value))
}

async fn portal_owner(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<portal::MerchantOwner, AppError> {
    if let Some(token) = wallet_bearer(headers) {
        return Ok(portal::MerchantOwner {
            id: state.b2b.wallet_merchant(token).await?,
            user_id: None,
        });
    }
    let user_id = auth_user_id(state, headers)?;
    Ok(portal::MerchantOwner {
        id: state.b2b.merchant(user_id).await?,
        user_id: Some(user_id),
    })
}

pub async fn wallet_challenge(
    State(state): State<AppState>,
    Json(body): Json<wallet_login::WalletChallengeRequest>,
) -> Result<Response, AppError> {
    Ok(private_json(
        StatusCode::OK,
        state.b2b.wallet_challenge(body).await?,
    ))
}

pub async fn wallet_proof(
    State(state): State<AppState>,
    Json(body): Json<wallet_login::WalletProof>,
) -> Result<Response, AppError> {
    Ok(private_json(
        StatusCode::OK,
        state.b2b.wallet_proof(body).await?,
    ))
}

pub async fn revoke_wallet_session(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<StatusCode, AppError> {
    let token = wallet_bearer(&headers)
        .ok_or_else(|| AppError::Unauthorized("A B2B wallet session is required".into()))?;
    state.b2b.revoke_wallet_session(token).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn projects(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    let owner = portal_owner(&state, &headers).await?;
    Ok(private_json(
        StatusCode::OK,
        state.b2b.projects(owner).await.map_err(portal_error)?,
    ))
}

pub async fn create_project(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<portal::CreateProject>,
) -> Result<Response, AppError> {
    let owner = portal_owner(&state, &headers).await?;
    Ok(private_json(
        StatusCode::CREATED,
        state
            .b2b
            .create_project(owner, body)
            .await
            .map_err(portal_error)?,
    ))
}

pub async fn project_tokens(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(project_id): Path<Uuid>,
) -> Result<Response, AppError> {
    let owner = portal_owner(&state, &headers).await?;
    Ok(private_json(
        StatusCode::OK,
        state
            .b2b
            .project_tokens(owner, project_id)
            .await
            .map_err(portal_error)?,
    ))
}

pub async fn create_project_token(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(project_id): Path<Uuid>,
    Json(body): Json<portal::CreateToken>,
) -> Result<Response, AppError> {
    let owner = portal_owner(&state, &headers).await?;
    Ok(private_json(
        StatusCode::CREATED,
        state
            .b2b
            .create_token(owner, project_id, body)
            .await
            .map_err(portal_error)?,
    ))
}

/// `GET /api/b2b/activity` — usage series and limit meters across the
/// merchant's projects (§5.2).
pub async fn activity(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ActivityQuery>,
) -> Result<Response, AppError> {
    let owner = portal_owner(&state, &headers).await?;
    Ok(private_json(
        StatusCode::OK,
        state
            .b2b
            .activity(owner, None, &query)
            .await
            .map_err(portal_error)?,
    ))
}

/// `GET /api/b2b/projects/:project_id/activity` — the same series scoped to
/// one project.
pub async fn project_activity(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(project_id): Path<Uuid>,
    Query(query): Query<ActivityQuery>,
) -> Result<Response, AppError> {
    let owner = portal_owner(&state, &headers).await?;
    Ok(private_json(
        StatusCode::OK,
        state
            .b2b
            .activity(owner, Some(project_id), &query)
            .await
            .map_err(portal_error)?,
    ))
}

pub async fn revoke_project_token(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((project_id, token_id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, AppError> {
    let owner = portal_owner(&state, &headers).await?;
    state
        .b2b
        .revoke_token(owner, project_id, token_id)
        .await
        .map_err(portal_error)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /pay/:token` — the public hosted payment page.
pub async fn checkout_page(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Result<Response, AppError> {
    let view = state.b2b.checkout(&token).await?;
    let qr = crate::b2b::qr::svg(&view.quote.deposit_address).unwrap_or_default();
    let html = crate::b2b::page::render(&token, &view, &qr);
    let mut response = Html(html).into_response();
    response.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    response.headers_mut().insert(
        "referrer-policy",
        axum::http::HeaderValue::from_static("no-referrer"),
    );
    Ok(response)
}

/// `GET /pay/:token/status` — polling endpoint used by the page.
pub async fn checkout_status(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Result<Json<crate::b2b::model::CheckoutStatusView>, AppError> {
    Ok(Json(state.b2b.checkout(&token).await?))
}

/// `POST /pay/:token/quote` — re-quote an expired page with a new deposit
/// address.
pub async fn checkout_requote(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Result<Json<crate::b2b::model::CheckoutStatusView>, AppError> {
    Ok(Json(state.b2b.requote_checkout(&token).await?))
}

/// `POST /api/b2b/webhooks`
pub async fn create_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateWebhookRequest>,
) -> Result<Json<crate::b2b::model::WebhookEndpointView>, AppError> {
    let user_id = auth_user_id(&state, &headers)?;
    let endpoint = state.b2b.create_webhook(user_id, &body).await?;
    Ok(Json(endpoint))
}

/// `GET /api/b2b/orders` — dashboard view of the merchant's orders.
pub async fn list_orders(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ListQuery>,
) -> Result<Json<Vec<crate::b2b::model::TransferView>>, AppError> {
    let user_id = auth_user_id(&state, &headers)?;
    let orders = state
        .b2b
        .transfers(user_id, query.limit.unwrap_or(50))
        .await?;
    Ok(Json(orders))
}

/// `GET /api/b2b/analytics`
pub async fn analytics(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<crate::b2b::model::AnalyticsView>, AppError> {
    let user_id = auth_user_id(&state, &headers)?;
    Ok(Json(state.b2b.analytics(user_id).await?))
}
