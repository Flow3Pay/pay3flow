use crate::otc::error::Result;
use deadpool_postgres::GenericClient;
use std::collections::HashMap;

const RECORD_AVATAR: &str = "INSERT INTO otc_avatars(chain,address,public_key,avatar,updated_at) VALUES($1,$2,$3,$4,now()) \
             ON CONFLICT(chain,address) DO UPDATE SET \
             public_key=COALESCE(EXCLUDED.public_key,otc_avatars.public_key), \
             updated_at=now()";
const SET_AVATAR: &str =
    "INSERT INTO otc_avatars(chain,address,avatar,updated_at) VALUES($1,$2,$3,now()) \
             ON CONFLICT(chain,address) DO UPDATE SET \
             avatar=EXCLUDED.avatar,updated_at=now()";
const ACTOR_WALLETS: &str =
    "SELECT DISTINCT chain,address FROM otc_wallets WHERE actor=$1 ORDER BY chain,address";
// SQL callers store proven wallet addresses lowercase. Compare case-insensitively
// so a checksummed EVM address still finds the row written at sign-in.
const ACTOR_AVATARS: &str = "SELECT w.chain,w.address,a.avatar FROM otc_wallets w \
             JOIN otc_avatars a ON a.chain=w.chain AND lower(a.address)=lower(w.address) WHERE w.actor=$1";
const AVATARS_FOR: &str =
    "SELECT address,avatar FROM otc_avatars WHERE chain=$1 AND address = ANY($2)";
const AVATAR_FOR: &str =
    "SELECT avatar FROM otc_avatars WHERE chain=$1 AND lower(address)=lower($2)";

/// Record a login-proven wallet. Existing custom avatars are deliberately kept:
/// re-proving ownership is not a request to reset the chosen image.
pub(crate) async fn record_avatar(
    client: &impl GenericClient,
    chain: &str,
    address: &str,
    public_key: &Option<String>,
    avatar: &str,
) -> Result<()> {
    client
        .execute(RECORD_AVATAR, &[&chain, &address, public_key, &avatar])
        .await?;
    Ok(())
}

pub(crate) async fn actor_wallets(
    client: &impl GenericClient,
    actor: &str,
) -> Result<Vec<(String, String)>> {
    Ok(client
        .query(ACTOR_WALLETS, &[&actor])
        .await?
        .iter()
        .map(|row| (row.get(0), row.get(1)))
        .collect())
}

pub(crate) async fn actor_avatars(
    client: &impl GenericClient,
    actor: &str,
) -> Result<HashMap<(String, String), String>> {
    Ok(client
        .query(ACTOR_AVATARS, &[&actor])
        .await?
        .iter()
        .map(|row| ((row.get(0), row.get(1)), row.get(2)))
        .collect())
}

pub(crate) async fn avatars_for(
    client: &impl GenericClient,
    chain: &str,
    addresses: &[String],
) -> Result<HashMap<String, String>> {
    if addresses.is_empty() {
        return Ok(HashMap::new());
    }
    Ok(client
        .query(AVATARS_FOR, &[&chain, &addresses])
        .await?
        .iter()
        .map(|row| (row.get(0), row.get(1)))
        .collect())
}

pub(crate) async fn avatar_for(
    client: &impl GenericClient,
    chain: &str,
    address: &str,
) -> Result<Option<String>> {
    Ok(client
        .query_opt(AVATAR_FOR, &[&chain, &address])
        .await?
        .map(|row| row.get(0)))
}

pub(crate) async fn set_avatar(
    client: &impl GenericClient,
    chain: &str,
    address: &str,
    avatar: &str,
) -> Result<()> {
    let address = address.trim().to_ascii_lowercase();
    client
        .execute(SET_AVATAR, &[&chain, &address, &avatar])
        .await?;
    Ok(())
}
