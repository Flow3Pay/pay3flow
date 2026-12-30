use std::net::IpAddr;

use axum::extract::State;
use axum::http::HeaderMap;
use axum::Json;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::core::error::AppError;
use crate::db::{repo, DbPool};
use crate::UsersState;

use pay3flow_runtime::anonymous::record_request;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegisterRequest {
    pub anonymous_id: Uuid,
    /// Coarse region string resolved by the browser (e.g. "Berlin, Germany").
    /// The server never performs its own IP geo lookup.
    pub region: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct RegisterResponse {
    pub anonymous_id: Uuid,
}

/// Register the browser-generated pseudonymous identifier without collecting
/// an account, contact details, or device fingerprint. The coarse region comes
/// from the browser; the request IP is relayed to the operator notification and
/// never stored.
pub async fn register(
    State(state): State<UsersState>,
    headers: HeaderMap,
    Json(request): Json<RegisterRequest>,
) -> Result<Json<RegisterResponse>, AppError> {
    record_request(&state.pool, request.anonymous_id)
        .await
        .map_err(AppError::from)?;
    let claimed = claim_notification(&state.pool, request.anonymous_id)
        .await
        .map_err(AppError::from)?;
    if claimed {
        let ua = user_agent(&headers);
        notify_new_user(
            &state,
            request.anonymous_id,
            client_ip(&headers),
            request.region,
            ua,
        );
    }
    Ok(Json(RegisterResponse {
        anonymous_id: request.anonymous_id,
    }))
}

/// Claim the single new-user notification for this browser ID. The first API
/// request usually creates the row from the tracking middleware before the
/// explicit registration arrives with the client-resolved region, so "new user"
/// is tracked separately from row creation. The atomic update makes concurrent
/// registrations (multiple tabs) send at most one notification.
async fn claim_notification(pool: &DbPool, anonymous_id: Uuid) -> anyhow::Result<bool> {
    let client = pool.get().await?;
    repo::anonymous::claim_notification(&client, &anonymous_id).await
}

fn notify_new_user(
    state: &UsersState,
    anonymous_id: Uuid,
    ip: Option<IpAddr>,
    region: Option<String>,
    user_agent: Option<String>,
) {
    let Some(bot) = state.telegram.clone() else {
        return;
    };

    tokio::spawn(async move {
        // The region is resolved by the browser (it calls ipwho.is with its own
        // IP) and passed in by /api/anonymous/register. A server-side lookup is
        // deliberately not attempted here: it would describe the server, not the
        // visitor. The tracking middleware never notifies; see claim_notification.
        let region = match region {
            Some(r) if !r.trim().is_empty() => r,
            _ => "неизвестен".to_string(),
        };
        let ip_str = ip.map(|a| a.to_string());
        if let Err(error) = bot
            .notify_new_user(
                anonymous_id,
                &region,
                ip_str.as_deref(),
                user_agent.as_deref(),
            )
            .await
        {
            tracing::warn!(%error, "Telegram new-user notification failed");
        }
    });
}

fn user_agent(headers: &HeaderMap) -> Option<String> {
    headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string())
}

/// Prefer headers commonly set to the original client address by a trusted
/// edge proxy; use the first forwarded hop only as a fallback.
fn client_ip(headers: &HeaderMap) -> Option<IpAddr> {
    for name in [
        "cf-connecting-ip",
        "true-client-ip",
        "x-real-ip",
        "x-forwarded-for",
    ] {
        let Some(value) = headers.get(name).and_then(|value| value.to_str().ok()) else {
            continue;
        };
        let Some(ip) = value
            .split(',')
            .next()
            .and_then(|value| value.trim().parse::<IpAddr>().ok())
        else {
            continue;
        };
        return Some(ip);
    }
    None
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderMap;

    use super::{client_ip, RegisterRequest};

    #[test]
    fn register_request_rejects_extra_data() {
        let payload = serde_json::json!({
            "anonymous_id": "aa1f91d5-410f-404d-85a5-de7438a29eb9",
            "email": "not-collected@example.com"
        });

        assert!(serde_json::from_value::<RegisterRequest>(payload).is_err());
    }

    #[test]
    fn client_ip_prefers_origin_headers_over_forwarded_proxy_hops() {
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", "203.0.113.7, 10.0.0.1".parse().unwrap());
        headers.insert("x-real-ip", "198.51.100.9".parse().unwrap());
        assert_eq!(client_ip(&headers).unwrap().to_string(), "198.51.100.9");

        headers.insert("true-client-ip", "192.0.2.10".parse().unwrap());
        headers.insert("cf-connecting-ip", "192.0.2.20".parse().unwrap());
        assert_eq!(client_ip(&headers).unwrap().to_string(), "192.0.2.20");

        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", "203.0.113.7, 10.0.0.1".parse().unwrap());
        assert_eq!(client_ip(&headers).unwrap().to_string(), "203.0.113.7");

        let mut headers = HeaderMap::new();
        headers.insert("x-real-ip", "198.51.100.9".parse().unwrap());
        assert_eq!(client_ip(&headers).unwrap().to_string(), "198.51.100.9");

        assert!(client_ip(&HeaderMap::new()).is_none());
    }
}
