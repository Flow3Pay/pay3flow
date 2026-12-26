use crate::memory::MemoryDb;
use anyhow::{Context, Result};
use deadpool_postgres::{
    Config as PoolCfg, ManagerConfig, Pool, PoolConfig, RecyclingMethod, Runtime, Timeouts,
};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio_postgres::NoTls;

pub type DbPool = Pool;

#[derive(Clone)]
pub enum Storage {
    Postgres(DbPool),
    Memory(Arc<Mutex<MemoryDb>>),
}

impl Storage {
    pub fn is_memory_url(url: &str) -> bool {
        let url = url.trim();
        url.is_empty() || url.starts_with("memory://") || url.starts_with("sqlite:")
    }
}

const POOL_MAX_SIZE: usize = 16;
const POOL_TIMEOUTS: Timeouts = Timeouts {
    wait: Some(Duration::from_secs(5)),
    create: Some(Duration::from_secs(5)),
    recycle: Some(Duration::from_secs(5)),
};

pub fn build_pool(url: &str) -> Result<DbPool> {
    let mut cfg = PoolCfg::new();
    cfg.url = Some(url.to_string());
    cfg.connect_timeout = Some(Duration::from_secs(5));
    cfg.keepalives = Some(true);
    cfg.keepalives_idle = Some(Duration::from_secs(30));
    cfg.manager = Some(ManagerConfig {
        recycling_method: RecyclingMethod::Fast,
    });
    cfg.pool = Some(PoolConfig {
        max_size: POOL_MAX_SIZE,
        timeouts: POOL_TIMEOUTS,
        ..PoolConfig::default()
    });
    let pool = cfg
        .create_pool(Some(Runtime::Tokio1), NoTls)
        .context("create PostgreSQL pool")?;
    Ok(pool)
}

pub async fn ping(pool: &DbPool) -> Result<()> {
    let client = pool.get().await.context("cannot reach database")?;
    client
        .simple_query("SELECT 1")
        .await
        .context("database ping failed")?;
    Ok(())
}

pub async fn apply_schema(pool: &DbPool) -> Result<()> {
    let client = pool.get().await?;
    client
        .batch_execute(include_str!("../migrations/001_schema.sql"))
        .await
        .context("apply FlowAML schema")?;
    Ok(())
}
