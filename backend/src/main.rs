mod services;

use pay3flow_backend::{config::Config, db};
use services::Service;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let service = Service::parse(std::env::args().nth(1).as_deref())?;
    let cfg = Config::load()?;
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::new(&cfg.log_filter))
        .init();

    let pool = db::build_pool(&cfg.database_url).await?;
    if service.runs(Service::Swap) {
        db::apply_schema(&pool).await?;
    }
    let app = service.router(&cfg, pool).await?;
    let listener = tokio::net::TcpListener::bind(&cfg.http_addr).await?;
    tracing::info!(?service, actor = %cfg.ap_origin, "listening on http://{}", cfg.http_addr);
    axum::serve(listener, app).await?;
    Ok(())
}
