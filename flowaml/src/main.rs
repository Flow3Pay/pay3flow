use anyhow::{Context, Result};
use flowaml::{config::Config, db, router, AppState};
use std::sync::Arc;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("flowaml=info")),
        )
        .init();

    let cfg = Config::from_env()?;
    let pool = db::build_pool(&cfg.database_url)?;
    db::ping(&pool).await?;
    db::apply_schema(&pool).await?;
    let bind = cfg.bind;
    let state = AppState {
        pool,
        cfg: Arc::new(cfg),
    };
    let app = router(state);
    let listener = tokio::net::TcpListener::bind(bind)
        .await
        .with_context(|| format!("bind FlowAML on {bind}"))?;
    tracing::info!(%bind, "flowaml.listening");
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("serve FlowAML")?;
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut signal) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            signal.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}
