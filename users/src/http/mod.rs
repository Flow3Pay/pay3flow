mod anonymous;
mod auth;
mod oauth;
mod qr;
mod referrals;
mod wallet;
use crate::UsersState;
use axum::{
    routing::{get, post},
    Router,
};
pub fn users(state: UsersState) -> Router {
    wallet::router()
        .route("/api/anonymous/register", post(anonymous::register))
        .route("/api/auth/register", post(auth::register))
        .route("/api/auth/login", post(auth::login))
        .route("/api/auth/me", get(auth::me))
        .route("/api/referrals/me", get(referrals::profile))
        .route("/api/auth/oauth/{provider}", post(oauth::oauth))
        .with_state(state)
}
