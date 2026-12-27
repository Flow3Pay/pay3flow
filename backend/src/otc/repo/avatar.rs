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
const ACTOR_WALLETS: &str = "SELECT chain,address FROM otc_login_wallets WHERE actor=$1
     UNION SELECT chain,address FROM otc_wallets WHERE actor=$1 ORDER BY chain,address";
// Only legacy wallets need case folding. Proofs supply canonical addresses
// for the other chains, including case-sensitive Solana and TRON keys.
const ACTOR_AVATARS: &str = "SELECT w.chain,w.address,a.avatar FROM (
             SELECT chain,address FROM otc_login_wallets WHERE actor=$1
             UNION SELECT chain,address FROM otc_wallets WHERE actor=$1
             ) w \
             JOIN otc_avatars a ON a.chain=w.chain AND a.address=\
             CASE WHEN w.chain IN ('ethereum','everscale') THEN lower(w.address) ELSE w.address END";
const AVATARS_FOR: &str =
    "SELECT address,avatar FROM otc_avatars WHERE chain=$1 AND address = ANY($2)";
const AVATAR_FOR: &str = "SELECT avatar FROM otc_avatars WHERE chain=$1 AND address=\
     CASE WHEN $1 IN ('ethereum','everscale') THEN lower($2) ELSE $2 END";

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
    let address = match chain {
        "ethereum" | "everscale" => address.trim().to_ascii_lowercase(),
        _ => address.trim().to_string(),
    };
    client
        .execute(SET_AVATAR, &[&chain, &address, &avatar])
        .await?;
    Ok(())
}
