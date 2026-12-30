//! Session, profile and wallet endpoints served by users on their existing URLs.
use crate::UsersState;
use axum::{
    extract::{Query, State},
    http::HeaderMap,
    routing::{get, post},
    Json, Router,
};
use pay3flow_wallets::{
    custody::{SetWalletCustodyRequest, WalletCustodyKey},
    error::{invalid, Error, Result},
    http::{bearer, no_store},
    repo,
    wallet::{ChallengeRequest, LinkRequest, ProofRequest},
};
use serde::Deserialize;
use serde_json::{json, Value};

pub fn router() -> Router<UsersState> {
    Router::new()
        .route("/api/otc/session", get(session_info).post(link))
        .route("/api/otc/avatar", post(set_avatar))
        .route("/api/otc/session/guest", post(guest_session))
        .route("/api/otc/session/challenge", post(login_challenge))
        .route("/api/otc/session/proof", post(login_prove))
        .route("/api/otc/session/revoke", post(revoke))
        .route("/api/otc/wallet/challenge", post(challenge))
        .route("/api/otc/wallet/proof", post(prove))
        .route("/api/otc/wallet/qr", post(wallet_qr))
        .route("/api/otc/wallet/aml", post(wallet_aml))
        .route(
            "/api/otc/wallet/custody",
            get(wallet_custody).put(set_wallet_custody),
        )
        .layer(axum::middleware::from_fn(no_store))
}

async fn link(
    State(state): State<UsersState>,
    Json(request): Json<LinkRequest>,
) -> Result<Json<Value>> {
    Ok(Json(state.wallets.link(request).await?))
}
async fn guest_session(State(state): State<UsersState>) -> Result<Json<Value>> {
    Ok(Json(state.wallets.guest_session().await?))
}
async fn session_info(State(state): State<UsersState>, headers: HeaderMap) -> Result<Json<Value>> {
    Ok(Json(state.wallets.session_info(bearer(&headers)?).await?))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AvatarRequest {
    avatar: String,
}
async fn set_avatar(
    State(state): State<UsersState>,
    headers: HeaderMap,
    Json(request): Json<AvatarRequest>,
) -> Result<Json<Value>> {
    let (_, actor) = state.wallets.session(bearer(&headers)?).await?;
    Ok(Json(
        state.wallets.set_avatar(&actor, &request.avatar).await?,
    ))
}
async fn login_challenge(
    State(state): State<UsersState>,
    Json(request): Json<ChallengeRequest>,
) -> Result<Json<Value>> {
    Ok(Json(state.wallets.login_challenge(request).await?))
}
async fn login_prove(
    State(state): State<UsersState>,
    Json(request): Json<ProofRequest>,
) -> Result<Json<Value>> {
    Ok(Json(state.wallets.login_prove(request).await?))
}
async fn revoke(State(state): State<UsersState>, headers: HeaderMap) -> Result<Json<Value>> {
    let (session, _) = state.wallets.order_session(bearer(&headers)?).await?;
    let client = state.pool.get().await?;
    repo::login::revoke_session(&client, &session).await?;
    tracing::debug!("otc.session.revoked");
    Ok(Json(json!({"revoked":true})))
}
async fn challenge(
    State(state): State<UsersState>,
    headers: HeaderMap,
    Json(request): Json<ChallengeRequest>,
) -> Result<Json<Value>> {
    let (id, actor) = state.wallets.session(bearer(&headers)?).await?;
    Ok(Json(state.wallets.challenge(id, &actor, request).await?))
}
async fn prove(
    State(state): State<UsersState>,
    headers: HeaderMap,
    Json(request): Json<ProofRequest>,
) -> Result<Json<Value>> {
    let (id, actor) = state.wallets.session(bearer(&headers)?).await?;
    Ok(Json(state.wallets.prove(id, &actor, request).await?))
}

async fn wallet_qr(
    State(state): State<UsersState>,
    Json(input): Json<super::qr::Request>,
) -> Result<Json<Value>> {
    let cfg = &state.wallets.cfg;
    if !cfg.temp_wallets || !state.wallets.p2p_available() {
        return Err(Error::Disabled);
    }
    if let super::qr::Request::Start { network } = &input {
        if network != "everscale" && !cfg.temp_wallet_networks().contains(network) {
            return Err(invalid("unsupported payout network"));
        }
    }
    let db = state.wallets.pool.get().await?;
    Ok(Json(super::qr::exchange(&db, input).await?))
}

// A connection can precede OTC login. This lookup confers no wallet authority.
async fn wallet_aml(
    State(state): State<UsersState>,
    Json(key): Json<WalletCustodyKey>,
) -> Result<Json<Value>> {
    let wallet = pay3flow_wallets::aml::key(&key.network, &key.address)?;
    let client = state.wallets.pool.get().await?;
    let scores = repo::aml::scores(&client, [wallet.clone()], true).await?;
    let score = scores.get(&wallet).copied().unwrap_or_default();
    Ok(Json(
        json!({"network":wallet.0,"address":wallet.1,"aml_score":score}),
    ))
}

async fn wallet_custody(
    State(state): State<UsersState>,
    headers: HeaderMap,
    Query(key): Query<WalletCustodyKey>,
) -> Result<Json<Value>> {
    let (_, actor) = state.wallets.session(bearer(&headers)?).await?;
    Ok(Json(state.wallets.wallet_custody(&actor, key).await?))
}
async fn set_wallet_custody(
    State(state): State<UsersState>,
    headers: HeaderMap,
    Json(request): Json<SetWalletCustodyRequest>,
) -> Result<Json<Value>> {
    let (_, actor) = state.wallets.session(bearer(&headers)?).await?;
    Ok(Json(
        state.wallets.set_wallet_custody(&actor, request).await?,
    ))
}
