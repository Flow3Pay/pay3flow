//! Durable work for keys that don't have a trade yet or have finished one.
//! The caller holds the same advisory lock as the settlement/gas worker.
use crate::otc::error::{invalid, Result};
use deadpool_postgres::GenericClient;
use uuid::Uuid;

pub(crate) struct Job {
    pub id: Uuid,
    pub chain: String,
    pub address: String,
    pub index: i32,
    pub salt: Vec<u8>,
    pub ciphertext: Vec<u8>,
    pub state: String,
    pub treasury: Option<String>,
    pub reference: Option<String>,
    pub signed: Option<Vec<u8>>,
    pub token: Option<String>,
    pub overdue: bool,
    pub dust: i64,
}

/// Prefer the least recently serviced network. Keep ten live slots, replacing
/// closed keys immediately. At five free slots allow a bounded extra reserve
/// so abandoned requests cannot trigger unlimited treasury withdrawals.
/// Fees pin an idle wallet to one input token. If all idle wallets are
/// pinned, prepare one neutral slot for another token or a custodial payout.
pub(crate) async fn next_chain(
    db: &(impl GenericClient + Sync),
    chains: &[String],
) -> Result<Option<String>> {
    Ok(db.query_opt("WITH capacity AS (
        SELECT n.chain, max(w.pool_polled_at) AS polled,
          count(*) FILTER (WHERE w.pool_state='leased') AS leased,
          count(*) FILTER (WHERE w.pool_state='ready') AS ready,
          count(*) FILTER (WHERE w.pool_state='ready' AND w.pool_token IS NULL) AS fresh,
          count(*) FILTER (WHERE w.pool_state IN ('preparing','funding','funded','deploying')) AS preparing,
          bool_or(w.pool_state IN ('closing','returning') AND
              (w.pool_error IS NULL OR w.pool_polled_at < now()-interval '1 minute')) AS retiring
        FROM unnest($1::text[]) n(chain)
        LEFT JOIN otc_temp_wallets w ON w.chain=n.chain AND w.pool_state IS NOT NULL AND w.pool_state<>'closed'
        GROUP BY n.chain)
        SELECT chain FROM capacity WHERE preparing>0 OR retiring OR leased+ready<10
            OR (leased+ready<15 AND (ready<=5 OR (leased>=5 AND ready<10)))
            OR (fresh=0 AND leased<15)
        ORDER BY polled NULLS FIRST,chain LIMIT 1", &[&chains]).await?.map(|r|r.get(0)))
}

pub(crate) async fn next_job(db: &(impl GenericClient + Sync), chain: &str) -> Result<Option<Job>> {
    Ok(db
        .query_opt(
            "UPDATE otc_temp_wallets SET pool_polled_at=clock_timestamp()
        WHERE id=(SELECT id FROM otc_temp_wallets WHERE chain=$1
            AND pool_state IN ('preparing','funding','funded','deploying','closing','returning')
            AND (pool_state NOT IN ('closing','returning') OR pool_error IS NULL
                OR pool_polled_at < now()-interval '1 minute')
            ORDER BY pool_polled_at NULLS FIRST,id LIMIT 1)
        RETURNING *,updated_at<now()-interval '30 minutes' AS overdue",
            &[&chain],
        )
        .await?
        .map(|r| Job {
            id: r.get("id"),
            chain: r.get("chain"),
            address: r.get("address"),
            index: r.get("derivation_index"),
            salt: r.get("salt"),
            ciphertext: r.get("key_ciphertext"),
            state: r.get("pool_state"),
            treasury: r.get("pool_treasury"),
            reference: r.get("pool_reference"),
            signed: r.get("pool_signed"),
            token: r.get("pool_token"),
            overdue: r.get("overdue"),
            dust: r.get("pool_dust"),
        }))
}

pub(crate) async fn advance(
    db: &(impl GenericClient + Sync),
    job: &Job,
    state: &str,
    envelope: Option<(&str, &str, &[u8])>,
) -> Result<()> {
    let (treasury, reference, signed) = match envelope {
        Some((t, r, s)) => (Some(t), Some(r), Some(s)),
        None => (None, None, None),
    };
    if db.execute("UPDATE otc_temp_wallets SET pool_state=$3,pool_treasury=$4,pool_reference=$5,pool_signed=$6,
        status=CASE WHEN $3='closed' THEN 'deleted' WHEN $3='blocked' THEN 'recycled' ELSE status END,
        pool_token=CASE WHEN $3='ready' AND pool_dust=0 THEN NULL ELSE pool_token END,
        pool_last_sent_at=CASE WHEN $5::text IS NOT NULL THEN now() END,
        pool_failures=CASE WHEN $3 IN ('ready','funded') THEN 0 ELSE pool_failures END,
        pool_error=NULL,updated_at=now()
        WHERE id=$1 AND pool_state=$2 AND pool_reference IS NOT DISTINCT FROM $7
          AND (status='recycled' OR (status='active' AND trade_id IS NULL AND funding_id IS NULL))",
        &[&job.id,&job.state,&state,&treasury,&reference,&signed,&job.reference]).await? != 1 {
        return Err(invalid("temporary wallet queue assignment changed"));
    }
    tracing::debug!(id=%job.id,chain=job.chain,from=job.state,state,?reference,"otc.temp.pool_transition");
    Ok(())
}

pub(crate) async fn claim_replay(db: &(impl GenericClient + Sync), job: &Job) -> Result<bool> {
    Ok(db
        .execute(
            "UPDATE otc_temp_wallets SET pool_last_sent_at=now()
        WHERE id=$1 AND pool_state=$2 AND pool_reference=$3
        AND (pool_last_sent_at IS NULL OR pool_last_sent_at<now()-interval '30 seconds')",
            &[&job.id, &job.state, &job.reference],
        )
        .await?
        == 1)
}

/// Re-sign only after both readers rule out execution. Retain the final
/// failed envelope for inspection and bound failed fee spending per key.
pub(crate) async fn retry(db: &(impl GenericClient + Sync), job: &Job, state: &str) -> Result<()> {
    if db
        .execute(
            "UPDATE otc_temp_wallets SET pool_failures=pool_failures+1,
        pool_state=CASE WHEN pool_failures>=2 THEN 'blocked' ELSE $3 END,
        status=CASE WHEN pool_failures>=2 THEN 'recycled' ELSE status END,
        pool_reference=CASE WHEN pool_failures>=2 THEN pool_reference END,
        pool_signed=CASE WHEN pool_failures>=2 THEN pool_signed END,
        updated_at=now()
        WHERE id=$1 AND pool_state=$2 AND pool_reference=$4",
            &[&job.id, &job.state, &state, &job.reference],
        )
        .await?
        != 1
    {
        return Err(invalid("temporary wallet queue assignment changed"));
    }
    Ok(())
}

pub(crate) async fn close(
    db: &(impl GenericClient + Sync),
    trade: &Uuid,
    role: &str,
) -> Result<()> {
    db.execute("UPDATE otc_temp_wallets w SET status='recycled',pool_state='closing',pool_polled_at=NULL,updated_at=now(),
        pool_token=COALESCE(w.pool_token, CASE WHEN w.role<>'usd_out' THEN t.body->'temp_wallet'->>'token' END,
            t.body->>'stablecoin_contract',t.body->>'usdt_contract')
        FROM otc_p2p_trades t WHERE t.id=$1 AND w.trade_id=t.id AND w.role=$2 AND w.status='active'
          AND w.role IN ('usd','usd_in','usd_out')",
        &[trade,&role]).await?;
    Ok(())
}

pub(crate) async fn dust(db: &(impl GenericClient + Sync), id: &Uuid) -> Result<Option<i64>> {
    Ok(db
        .query_one("SELECT CASE WHEN pool_state='leased' THEN pool_dust END FROM otc_temp_wallets WHERE id=$1", &[id])
        .await?
        .get(0))
}
