use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;

#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Conflict(String),
    #[error("OTC route is paused or not configured")]
    Disabled,
    #[error("OTC payment route is temporarily unavailable")]
    RouteUnavailable,
    #[error("NEAR Intents cannot currently quote this payment pair")]
    IntentsPairUnavailable,
    #[error("NEAR Intents is temporarily unable to return a quote")]
    IntentsQuoteUnavailable,
    #[error("NEAR Intents requires more than the available deposit and fee reserve")]
    IntentsQuoteOverBudget,
    #[error("chain reader is not configured")]
    Unavailable,
    #[error("OTC authentication required")]
    Unauthorized,
    #[error("No wallet on {0} has been verified within the allowed period. Reconnect that wallet and sign the verification again.")]
    VerificationRequired(&'static str),
    #[error("OTC record not found")]
    NotFound,
    #[error(transparent)]
    Database(#[from] tokio_postgres::Error),
    #[error(transparent)]
    Pool(#[from] deadpool_postgres::PoolError),
    #[error(transparent)]
    Http(reqwest::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}
pub(crate) type Result<T> = std::result::Result<T, Error>;
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            Self::Invalid(message) => (StatusCode::BAD_REQUEST, message),
            Self::Conflict(message) => (StatusCode::CONFLICT, message),
            Self::Disabled => (StatusCode::SERVICE_UNAVAILABLE, self.to_string()),
            Self::RouteUnavailable
            | Self::IntentsPairUnavailable
            | Self::IntentsQuoteUnavailable
            | Self::IntentsQuoteOverBudget
            | Self::Unavailable => (StatusCode::SERVICE_UNAVAILABLE, self.to_string()),
            Self::Unauthorized => (StatusCode::UNAUTHORIZED, self.to_string()),
            Self::VerificationRequired(_) => (StatusCode::FORBIDDEN, self.to_string()),
            Self::NotFound => (StatusCode::NOT_FOUND, self.to_string()),
            // An unreachable chain reader says nothing about the trade: say so and let the
            // caller retry instead of reporting an opaque server failure.
            Self::Http(error) => {
                tracing::warn!(error = %error, "otc.reader.unavailable");
                (
                    StatusCode::SERVICE_UNAVAILABLE,
                    "A chain or relay endpoint is unavailable right now. Try again in a moment."
                        .into(),
                )
            }
            other => {
                if let Self::Database(error) = &other {
                    if let Some(db) = error.as_db_error() {
                        tracing::debug!(
                            sqlstate = db.code().code(),
                            table = db.table(),
                            constraint = db.constraint(),
                            "otc.database.failed"
                        );
                    }
                }
                tracing::error!(error = %other, "otc.operation.failed");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "OTC operation failed".into(),
                )
            }
        };
        (status, Json(json!({"error": message}))).into_response()
    }
}
pub(crate) fn invalid(message: &str) -> Error {
    Error::Invalid(message.into())
}

impl From<reqwest::Error> for Error {
    fn from(error: reqwest::Error) -> Self {
        Self::Http(error.without_url())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_unavailability_is_reported_without_provider_details() {
        let response = Error::RouteUnavailable.into_response();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }
}
