use super::super::error::Result;
use chrono::{DateTime, Utc};
use deadpool_postgres::GenericClient;

const GET: &str = "SELECT COALESCE(p.custodial,FALSE),p.created_at,p.updated_at FROM otc_login_wallets w LEFT JOIN otc_wallet_custody_preferences p ON p.network=w.chain AND p.address=w.address WHERE w.actor=$1 AND w.chain=$2 AND w.address=$3";
const SET: &str = "INSERT INTO otc_wallet_custody_preferences(network,address,custodial) SELECT w.chain,w.address,$4 FROM otc_login_wallets w WHERE w.actor=$1 AND w.chain=$2 AND w.address=$3 ON CONFLICT(network,address) DO UPDATE SET custodial=EXCLUDED.custodial,updated_at=now() RETURNING custodial,created_at,updated_at";
const CUSTODIAL_FOR: &str =
    "SELECT custodial FROM otc_wallet_custody_preferences WHERE network=$1 AND address=$2";

#[derive(Debug)]
pub(crate) struct Preference {
    pub custodial: bool,
    pub created_at: Option<DateTime<Utc>>,
    pub updated_at: Option<DateTime<Utc>>,
}

pub(crate) async fn get(
    client: &(impl GenericClient + Sync),
    actor: &str,
    network: &str,
    address: &str,
) -> Result<Option<Preference>> {
    let row = client.query_opt(GET, &[&actor, &network, &address]).await?;
    Ok(row.map(|row| Preference {
        custodial: row.get(0),
        created_at: row.get(1),
        updated_at: row.get(2),
    }))
}

/// Whether the payout wallet prefers delivery through an output temporary
/// wallet. A missing preference means direct delivery, per the product rule.
pub(crate) async fn custodial_for(
    client: &(impl GenericClient + Sync),
    network: &str,
    address: &str,
) -> Result<bool> {
    let row = client
        .query_opt(CUSTODIAL_FOR, &[&network, &address])
        .await?;
    Ok(row.map(|row| row.get(0)).unwrap_or(false))
}

pub(crate) async fn set(
    client: &(impl GenericClient + Sync),
    actor: &str,
    network: &str,
    address: &str,
    custodial: bool,
) -> Result<Option<Preference>> {
    let row = client
        .query_opt(SET, &[&actor, &network, &address, &custodial])
        .await?;
    Ok(row.map(|row| Preference {
        custodial: row.get(0),
        created_at: row.get(1),
        updated_at: row.get(2),
    }))
}
