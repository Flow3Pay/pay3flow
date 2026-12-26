use anyhow::{Context, Result};
use std::net::SocketAddr;

#[derive(Clone, Debug)]
pub struct Config {
    pub database_url: String,
    pub bind: SocketAddr,
    pub api_key: Option<String>,
    pub cache_ttl_secs: i64,
}

impl Config {
    pub fn from_env() -> Result<Self> {
        // Without a PostgreSQL URL FlowAML keeps entries and cached checks in
        // process memory, which is enough for a local one-off wallet check.
        let database_url = std::env::var("FLOWAML_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .unwrap_or_else(|_| "memory://".to_string());
        let database_url = database_url.trim().to_string();
        let database_url = if database_url.is_empty() {
            "memory://".to_string()
        } else {
            database_url
        };
        let bind_raw =
            std::env::var("FLOWAML_BIND").unwrap_or_else(|_| "127.0.0.1:8787".to_string());
        let bind: SocketAddr = bind_raw
            .parse()
            .with_context(|| format!("FLOWAML_BIND must be a socket address, got {bind_raw:?}"))?;
        let api_key = std::env::var("FLOWAML_API_KEY")
            .or_else(|_| std::env::var("DATA_SECRET"))
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let cache_ttl_secs = match std::env::var("FLOWAML_CACHE_TTL_SECS") {
            Ok(value) => value
                .parse::<i64>()
                .context("FLOWAML_CACHE_TTL_SECS must be an integer")?,
            Err(_) => 300,
        };
        if cache_ttl_secs <= 0 {
            anyhow::bail!("FLOWAML_CACHE_TTL_SECS must be positive");
        }
        Ok(Self {
            database_url,
            bind,
            api_key,
            cache_ttl_secs,
        })
    }
}
