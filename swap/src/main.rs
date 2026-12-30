use pay3flow_runtime as runtime;
use pay3flow_swap::{
    activitypub, banks, core, db, exchange, external_reviews, hex, market_prices, networks, p2p,
    pairs, payments, provider_profile, providers, quotes, reference_rates, route_engine,
    route_execution, routing, service_reputation,
};
mod server;
mod startup;
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let (cfg, pool) = runtime::connect(24).await?;
    db::apply_schema(&pool).await?;
    let wallets = pay3flow_wallets::Service::build(
        pool.clone(),
        &cfg.ap_origin,
        &cfg.secrets_key,
        &cfg.jwt_secret,
    )?;
    let routes = startup::router(
        &cfg,
        pool.clone(),
        runtime::near_intents(&cfg)?,
        wallets.public_offers_available(),
        market_prices::MarketPriceService::new()?,
    )
    .await?;
    runtime::serve(cfg, pool, routes).await
}
