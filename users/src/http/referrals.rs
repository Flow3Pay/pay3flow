use axum::extract::State;
use axum::http::HeaderMap;
use axum::Json;

use crate::core::error::AppError;
use crate::referrals::ReferralProfile;
use crate::UsersState;
use pay3flow_runtime::http::authenticated_subject as auth_user_id;

pub async fn profile(
    State(state): State<UsersState>,
    headers: HeaderMap,
) -> Result<Json<ReferralProfile>, AppError> {
    let user_id = auth_user_id(&state.jwt, &headers)?;
    let profile = crate::referrals::profile(&state.pool, &user_id)
        .await
        .map_err(AppError::from)?;
    Ok(Json(profile))
}
