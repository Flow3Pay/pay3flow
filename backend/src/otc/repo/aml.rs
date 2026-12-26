//! The pending rows are the queue. A successful score has no expiry.
use super::super::error::Result;
use deadpool_postgres::GenericClient;
use std::collections::HashMap;

pub(crate) type Wallet = (String, String);
pub(crate) type Scores = HashMap<Wallet, i16>;

pub(crate) const BATCH_SIZE: i64 = 4;

/// Batch both sides of the entire book in one round trip. The SELECT observes
/// the snapshot before the INSERT, so absent keys naturally start at zero.
pub(crate) async fn scores(
    client: &impl GenericClient,
    wallets: impl IntoIterator<Item = Wallet>,
    public_lookup: bool,
) -> Result<Scores> {
    let (networks, addresses): (Vec<_>, Vec<_>) = wallets.into_iter().unzip();
    if networks.is_empty() {
        return Ok(Scores::new());
    }
    // Bound the backlog from unsigned connections independently of verified
    // wallets and published orders. Existing scores can always be read.
    let rows = client.query(
        "WITH requested AS (
             SELECT DISTINCT network,address FROM unnest($1::text[], $2::text[]) AS w(network,address)
         ), queued AS (
             INSERT INTO otc_wallet_aml(network,address)
             SELECT network,address FROM requested r
             WHERE NOT EXISTS (SELECT FROM otc_wallet_aml a WHERE (a.network,a.address)=(r.network,r.address))
             AND (NOT $3 OR NOT EXISTS (
                 SELECT FROM otc_wallet_aml WHERE score=0 OFFSET 1023 LIMIT 1
             ))
             ORDER BY network,address ON CONFLICT DO NOTHING
         )
         SELECT network,address,score FROM requested JOIN otc_wallet_aml USING(network,address)",
        &[&networks, &addresses, &public_lookup],
    ).await?;
    Ok(rows
        .iter()
        .map(|r| ((r.get(0), r.get(1)), r.get(2)))
        .collect())
}

/// Claim a small batch across replicas. Never hold a connection or lock over
/// HTTP. A crashed worker or a failed check becomes eligible again by itself.
pub(crate) async fn claim(client: &impl GenericClient) -> Result<Vec<Wallet>> {
    let rows = client
        .query(
            "UPDATE otc_wallet_aml a SET next_attempt_at=now()+interval '1 minute'
         FROM (SELECT network,address FROM otc_wallet_aml
               WHERE score=0 AND next_attempt_at<=now()
               ORDER BY next_attempt_at LIMIT $1 FOR UPDATE SKIP LOCKED) w
         WHERE a.network=w.network AND a.address=w.address
         RETURNING a.network,a.address",
            &[&BATCH_SIZE],
        )
        .await?;
    Ok(rows.iter().map(|r| (r.get(0), r.get(1))).collect())
}

pub(crate) async fn complete(
    client: &impl GenericClient,
    wallet: &Wallet,
    score: i16,
) -> Result<()> {
    client
        .execute(
            "UPDATE otc_wallet_aml SET score=$3,assessed_at=now()
         WHERE network=$1 AND address=$2 AND score=0",
            &[&wallet.0, &wallet.1, &score],
        )
        .await?;
    Ok(())
}
