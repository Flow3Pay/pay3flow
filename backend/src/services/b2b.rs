use pay3flow_backend::config::Config;
use pay3flow_backend::core::{jwt::Jwt, state::B2bState};
use pay3flow_backend::db::DbPool;
use pay3flow_backend::otc;
use pay3flow_backend::route_engine::NearIntentsProvider;
use pay3flow_backend::server::routing::api;

pub(super) fn router(
    cfg: &Config,
    pool: DbPool,
    otc: otc::Service,
    near_intents: NearIntentsProvider,
) -> anyhow::Result<axum::Router> {
    let b2b = pay3flow_backend::b2b::Service::new(
        pool.clone(),
        near_intents,
        &cfg.secrets_key,
        cfg.b2b_fee_recipient.clone(),
        cfg.b2b_margin_bps,
        cfg.b2b_margin_cap_bps,
        std::time::Duration::from_secs(cfg.b2b_quote_ttl_secs),
        cfg.ap_origin.clone(),
    )
    .with_enabled(cfg.b2b_enabled)
    .with_wallet_origin(cfg.b2b_wallet_origin.clone())?
    .with_route_pilot(cfg)?;
    if b2b.is_enabled() && b2b.fee_recipient().is_none() {
        tracing::warn!(
            "B2B_FEE_RECIPIENT is not configured; the B2B API will quote without margin"
        );
    }
    b2b.clone().start();

    Ok(api::b2b(B2bState {
        pool,
        jwt: Jwt::new(&cfg.jwt_secret),
        otc,
        b2b,
    }))
}
