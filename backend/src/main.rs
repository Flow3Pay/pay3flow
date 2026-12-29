// Cargo builds the swap engine and shared adapters as a reusable library.
// The HTTP entry points and their domain workers link against that library.
use pay3flow_backend::{
    activitypub, banks, config, core, db, exchange, external_reviews, hex, market_prices, networks,
    observability, p2p, pairs, payments, provider_profile, providers, quotes, reference_rates,
    referrals, route_engine, route_execution, routing, service, service_reputation,
};
use pay3flow_otc::{otc, tg};

mod b2b;
mod server;
mod services;

use config::Config;
use services::Service;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let service = Service::parse(std::env::args().nth(1).as_deref())?;
    let cfg = Config::load()?;
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::new(&cfg.log_filter))
        .init();

    // Leave room for a rolling replacement on a shared 100-connection database.
    let pool = match service {
        Service::All => db::build_pool(&cfg.database_url).await?,
        Service::Swap => db::build_pool_with_size(&cfg.database_url, 24).await?,
        Service::Otc => db::build_pool_with_size(&cfg.database_url, 20).await?,
        Service::Users | Service::B2b => db::build_pool_with_size(&cfg.database_url, 12).await?,
    };
    if service.runs(Service::Swap) {
        db::apply_schema(&pool).await?;
    }
    let app = service.router(&cfg, pool).await?;
    let listener = tokio::net::TcpListener::bind(&cfg.http_addr).await?;
    tracing::info!(?service, actor = %cfg.ap_origin, "listening on http://{}", cfg.http_addr);
    axum::serve(listener, app).await?;
    Ok(())
}
