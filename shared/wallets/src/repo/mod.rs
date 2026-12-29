use super::{
    error::{Error, Result},
    Service,
};
use uuid::Uuid;
pub mod aml;
pub mod avatar;
pub mod custody;
pub mod login;
/// How long a wallet signature keeps granting authority over an OTC account.
pub const WALLET_VERIFICATION_DAYS: i32 = 7;

const SESSION_ACTOR: &str =
    "SELECT actor FROM otc_sessions WHERE id=$1 AND NOT revoked AND expires_at>now()";
impl Service {
    pub async fn session(&self, token: &str) -> Result<(Uuid, String)> {
        let session = self.order_session(token).await?;
        if session.1.starts_with("guest:") {
            return Err(Error::Unauthorized);
        }
        Ok(session)
    }

    /// Only order operations accept a guest. No relay, login or wallet proof rights.
    pub async fn order_session(&self, token: &str) -> Result<(Uuid, String)> {
        let sub = self.jwt.verify(token).map_err(|_| Error::Unauthorized)?;
        let id = sub
            .strip_prefix("otc:")
            .and_then(|s| Uuid::parse_str(s).ok())
            .ok_or(Error::Unauthorized)?;
        let client = self.pool.get().await?;
        let row = client
            .query_opt(SESSION_ACTOR, &[&id])
            .await?
            .ok_or(Error::Unauthorized)?;
        Ok((id, row.get(0)))
    }
}
