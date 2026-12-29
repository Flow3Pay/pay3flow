use crate::db::{repo, DbPool};
use axum::{
    extract::{Request, State},
    middleware::Next,
    response::Response,
};
use uuid::Uuid;
const ANONYMOUS_USER_HEADER: &str = "x-anonymous-user-id";
/// Count one API request for a pseudonymous browser. Unknown IDs are accepted
/// so a lost registration request cannot make the application request fail.
pub async fn record_request(pool: &DbPool, anonymous_id: Uuid) -> anyhow::Result<bool> {
    let mut client = pool.get().await?;
    let transaction = client.transaction().await?;
    let is_new = repo::anonymous::insert_user(&transaction, &anonymous_id).await?;
    let starts_session = repo::anonymous::lock_user(&transaction, &anonymous_id).await?;
    repo::anonymous::bump_request(&transaction, &anonymous_id, starts_session).await?;
    if starts_session {
        repo::anonymous::insert_session(&transaction, &anonymous_id).await?;
    }
    transaction.commit().await?;
    Ok(is_new)
}

pub async fn count_users(pool: &DbPool) -> anyhow::Result<(i64, i64)> {
    let client = pool.get().await?;
    repo::anonymous::count_users(&client).await
}

pub async fn activity_counts(pool: &DbPool) -> anyhow::Result<(i64, i64, i64, i64)> {
    let client = pool.get().await?;
    repo::anonymous::activity_counts(&client).await
}

/// Attach usage accounting to every request carrying the anonymous ID. The
/// ID is deliberately read only from a client-provided pseudonymous header;
/// no identifying request metadata is stored.
pub async fn track_request(State(pool): State<DbPool>, request: Request, next: Next) -> Response {
    if request.uri().path() != "/api/anonymous/register" {
        if let Some(anonymous_id) = request_anonymous_id(&request) {
            match record_request(&pool, anonymous_id).await {
                Ok(_) => {}
                Err(error) => tracing::warn!(error = %error, "anonymous request accounting failed"),
            }
        }
    }

    next.run(request).await
}

fn request_anonymous_id(request: &Request) -> Option<Uuid> {
    request
        .headers()
        .get(ANONYMOUS_USER_HEADER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<Uuid>().ok())
        .or_else(|| {
            request
                .uri()
                .query()?
                .split('&')
                .find_map(|part| part.strip_prefix("anonymous_id=")?.parse().ok())
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    #[test]
    fn request_id_prefers_header_and_supports_websocket_query() {
        let request = Request::builder()
            .uri("/ws/p2p/routes?anonymous_id=aa1f91d5-410f-404d-85a5-de7438a29eb9")
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            request_anonymous_id(&request).unwrap().to_string(),
            "aa1f91d5-410f-404d-85a5-de7438a29eb9"
        );

        let request = Request::builder()
            .uri("/api/providers?anonymous_id=00000000-0000-0000-0000-000000000000")
            .header(
                "x-anonymous-user-id",
                "aa1f91d5-410f-404d-85a5-de7438a29eb9",
            )
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            request_anonymous_id(&request).unwrap().to_string(),
            "aa1f91d5-410f-404d-85a5-de7438a29eb9"
        );
    }
}
