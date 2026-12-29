pub mod config;
pub mod core;
pub mod db;
pub mod market_prices;
pub mod near_intents;
pub mod observability;
pub mod route_engine;
pub mod route_execution;
pub const COMMISSION_BPS: i32 = 1_000;

pub mod anonymous;
pub mod http;
pub mod offers;
pub mod usage;
use config::Config;
use route_engine::NearIntentsProvider;
use tracing_subscriber::EnvFilter;

pub async fn connect(max_size: usize) -> anyhow::Result<(Config, db::DbPool)> {
    let cfg = Config::load()?;
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::new(&cfg.log_filter))
        .init();
    let pool = db::build_pool_with_size(&cfg.database_url, max_size).await?;
    Ok((cfg, pool))
}

pub async fn serve(cfg: Config, pool: db::DbPool, routes: axum::Router) -> anyhow::Result<()> {
    let app = http::serve(routes, pool, cfg.b2b_enabled);
    let listener = tokio::net::TcpListener::bind(&cfg.http_addr).await?;
    tracing::info!(actor = %cfg.ap_origin, "listening on http://{}", cfg.http_addr);
    axum::serve(listener, app).await?;
    Ok(())
}

pub fn near_intents(cfg: &Config) -> anyhow::Result<NearIntentsProvider> {
    let provider =
        NearIntentsProvider::new(cfg.near_intents_url.clone(), cfg.near_intents_jwt.clone())?;
    let provider = match (
        cfg.near_intents_quote_recipient.clone(),
        cfg.near_intents_quote_refund_to.clone(),
    ) {
        (Some(recipient), Some(refund_to)) => {
            provider.with_quote_addresses(recipient, refund_to)?
        }
        _ => provider,
    };
    provider.with_quote_network_addresses(
        &cfg.near_intents_quote_recipients,
        &cfg.near_intents_quote_refunds,
    )
}

/// OTC and B2B maintain a local token catalog without SWAP's discovery workers.
pub fn refreshing_catalog(cfg: &Config) -> anyhow::Result<NearIntentsProvider> {
    let near = near_intents(cfg)?;
    let catalog = near.clone();
    let interval = std::time::Duration::from_secs(cfg.near_intents_refresh_secs.max(30));
    tokio::spawn(async move {
        loop {
            if let Err(error) = catalog.load_supported_tokens().await {
                tracing::warn!(%error, "NEAR Intents token refresh failed");
            }
            tokio::time::sleep(interval).await;
        }
    });
    Ok(near)
}
