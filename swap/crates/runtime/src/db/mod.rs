pub mod repo;

use anyhow::{Context, Result};
use deadpool_postgres::{
    Config as PoolCfg, ManagerConfig, Pool, PoolConfig, RecyclingMethod, Runtime, Timeouts,
};
use std::time::Duration;
use tokio_postgres::NoTls;

pub type DbPool = Pool;
pub type DbPoolObject = deadpool_postgres::Client;

/// Connection budget for one backend replica. Deadpool's own default is four
/// per *physical* core, which on this host is sixteen — small enough that a
/// handful of connections it never gets back exhausts the pool outright.
const POOL_MAX_SIZE: usize = 32;

/// Deadpool waits forever by default. Without these bounds a pool that cannot
/// hand out a connection turns every request that needs one into a hang that
/// no error and no probe reports, so the process keeps accepting requests it
/// never answers.
const POOL_TIMEOUTS: Timeouts = Timeouts {
    wait: Some(Duration::from_secs(5)),
    create: Some(Duration::from_secs(5)),
    recycle: Some(Duration::from_secs(5)),
};

/// Detect a database that stopped answering instead of blocking on a socket
/// that a vanished service never closes.
const KEEPALIVE_IDLE: Duration = Duration::from_secs(30);

pub async fn build_pool(url: &str) -> Result<DbPool> {
    build_pool_with_size(url, POOL_MAX_SIZE).await
}

pub async fn build_pool_with_size(url: &str, max_size: usize) -> Result<DbPool> {
    let mut cfg = PoolCfg::new();
    cfg.url = Some(url.to_string());
    cfg.connect_timeout = Some(Duration::from_secs(5));
    cfg.keepalives = Some(true);
    cfg.keepalives_idle = Some(KEEPALIVE_IDLE);
    cfg.manager = Some(manager());
    cfg.pool = Some(PoolConfig {
        max_size,
        timeouts: POOL_TIMEOUTS,
        ..PoolConfig::default()
    });
    let pool = cfg.create_pool(Some(Runtime::Tokio1), NoTls)?;
    ping(&pool).await?;
    Ok(pool)
}

// Only SWAP and the OTC database tests need the SQL files at compile time.
#[cfg(feature = "migrations")]
pub async fn apply_schema(pool: &DbPool) -> Result<()> {
    let client = pool.get().await?;
    client
        .batch_execute(include_str!("../../../../migrations/schema.sql"))
        .await?;
    client
        .batch_execute(include_str!("../../../../migrations/otc.sql"))
        .await?;
    client
        .batch_execute(include_str!(
            "../../../../migrations/otc_wallet_custody.sql"
        ))
        .await
        .context("apply OTC wallet custody migration")?;
    client
        .batch_execute(include_str!("../../../../migrations/otc_wallet_aml.sql"))
        .await
        .context("apply OTC wallet AML migration")?;
    client
        .batch_execute(include_str!("../../../../migrations/otc_wallet_qr.sql"))
        .await
        .context("apply OTC wallet QR migration")?;
    client
        .batch_execute(include_str!("../../../../migrations/otc_escrow.sql"))
        .await?;
    client
        .batch_execute(include_str!("../../../../migrations/otc_public_offers.sql"))
        .await?;
    client
        .batch_execute(include_str!("../../../../migrations/otc_p2p.sql"))
        .await?;
    client
        .batch_execute(include_str!("../../../../migrations/otc_p2p_fees.sql"))
        .await?;
    client
        .batch_execute(include_str!("../../../../migrations/otc_p2p_fee_basis.sql"))
        .await?;
    client
        .batch_execute(include_str!("../../../../migrations/otc_p2p_fee_payer.sql"))
        .await?;
    client
        .batch_execute(include_str!(
            "../../../../migrations/otc_p2p_fee_collection.sql"
        ))
        .await?;
    client
        .batch_execute(include_str!(
            "../../../../migrations/otc_p2p_evm_networks.sql"
        ))
        .await?;
    client
        .batch_execute(include_str!("../../../../migrations/otc_p2p_ui.sql"))
        .await
        .context("apply OTC P2P UI migration")?;
    client
        .batch_execute(include_str!(
            "../../../../migrations/otc_wallet_chain_checks.sql"
        ))
        .await
        .context("align OTC wallet chain constraints")?;
    client
        .batch_execute(include_str!("../../../../migrations/otc_p2p_chat.sql"))
        .await
        .context("apply OTC P2P chat migration")?;
    client
        .batch_execute(include_str!("../../../../migrations/otc_p2p_deposit.sql"))
        .await
        .context("apply OTC P2P deposit migration")?;
    client
        .batch_execute(include_str!("../../../../migrations/otc_temp_wallets.sql"))
        .await
        .context("apply OTC temporary wallet migration")?;
    client
        .batch_execute(include_str!("../../../../migrations/otc_temp_treasury.sql"))
        .await
        .context("apply OTC temporary treasury migration")?;
    client
        .batch_execute(include_str!(
            "../../../../migrations/otc_temp_settlements.sql"
        ))
        .await
        .context("apply OTC temporary settlement migration")?;
    client
        .batch_execute(include_str!("../../../../migrations/otc_temp_ever.sql"))
        .await
        .context("apply OTC temporary EVER settlement migration")?;
    client
        .batch_execute(include_str!(
            "../../../../migrations/otc_temp_gas_topup.sql"
        ))
        .await
        .context("apply OTC treasury gas top-up migration")?;
    client
        .batch_execute(include_str!("../../../../migrations/otc_offer_funding.sql"))
        .await
        .context("apply OTC offer funding migration")?;
    client
        .batch_execute(include_str!(
            "../../../../migrations/otc_p2p_unique_evidence.sql"
        ))
        .await
        .context("protect OTC evidence against duplicate settlement")?;
    client
        .batch_execute(include_str!("../../../../migrations/otc_history.sql"))
        .await?;
    client
        .batch_execute(include_str!("../../../../migrations/otc_ever_multisig.sql"))
        .await?;
    client
        .batch_execute(include_str!("../../../../migrations/catalogs.sql"))
        .await?;
    client
        .batch_execute(include_str!("../../../../migrations/providers.sql"))
        .await?;
    client
        .batch_execute(include_str!("../../../../migrations/b2b.sql"))
        .await
        .context("apply B2B migration")?;
    client
        .batch_execute(include_str!("../../../../migrations/b2b_api_keys.sql"))
        .await
        .context("apply B2B API keys migration")?;
    client
        .batch_execute(include_str!("../../../../migrations/b2b_wallet_login.sql"))
        .await
        .context("apply B2B wallet login migration")?;
    Ok(())
}

fn manager() -> ManagerConfig {
    ManagerConfig {
        recycling_method: RecyclingMethod::Fast,
    }
}

/// Lazy pool for unit tests that never touch the database. Building a pool does
/// not open a connection, so tests that only exercise validation or formatting
/// do not need a running PostgreSQL.
#[doc(hidden)]
#[cfg(any(test, feature = "test-support"))]
pub fn build_pool_for_tests() -> DbPool {
    let mut cfg = PoolCfg::new();
    cfg.url = Some("postgres://pay3flow:pay3flow@127.0.0.1:1/pay3flow".into());
    cfg.manager = Some(manager());
    cfg.create_pool(Some(Runtime::Tokio1), NoTls)
        .expect("test pool configuration must be valid")
}

/// Round-trip the database so readiness can report a pool that cannot serve.
pub async fn ping(pool: &DbPool) -> Result<()> {
    let client = pool.get().await.context("cannot reach database")?;
    client.simple_query("SELECT 1").await?;
    Ok(())
}
