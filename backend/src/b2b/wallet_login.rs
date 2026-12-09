//! One-time Ethereum proofs and short-lived sessions for B2B Projects.

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::{random_token, Error, Result, Service};
use crate::otc::{verify_evm_message, wallet_address};

const SESSION_PREFIX: &str = "b2b_wallet_";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WalletChallengeRequest {
    pub address: String,
}

#[derive(Serialize)]
pub struct WalletChallenge {
    pub id: Uuid,
    pub message: String,
    pub origin: String,
    pub expires_at: DateTime<Utc>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WalletProof {
    pub challenge_id: Uuid,
    pub signature: String,
}

#[derive(Serialize)]
pub struct WalletSession {
    pub token: String,
}

pub(crate) fn origin(value: &str) -> anyhow::Result<String> {
    let url = reqwest::Url::parse(value)?;
    let loopback = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    anyhow::ensure!(
        (url.scheme() == "https" || (url.scheme() == "http" && loopback))
            && url.host_str().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.path() == "/"
            && url.query().is_none()
            && url.fragment().is_none(),
        "B2B wallet sign-in needs an HTTPS origin or a loopback HTTP origin"
    );
    Ok(url.origin().ascii_serialization())
}

pub(crate) fn is_wallet_session(token: &str) -> bool {
    token.starts_with(SESSION_PREFIX)
}

fn session_hash(token: &str) -> Result<Vec<u8>> {
    let value = token
        .strip_prefix(SESSION_PREFIX)
        .ok_or_else(unauthorized)?;
    if value.len() != 64 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(unauthorized());
    }
    Ok(Sha256::digest(token.as_bytes()).to_vec())
}

fn unauthorized() -> Error {
    Error::Unauthorized("Invalid or expired B2B wallet session".into())
}

impl Service {
    pub(crate) async fn wallet_challenge(
        &self,
        request: WalletChallengeRequest,
    ) -> Result<WalletChallenge> {
        let address = wallet_address("ethereum", request.address.trim())
            .map_err(|_| Error::Invalid("Enter an Ethereum wallet address".into()))?;
        let origin =
            origin(self.wallet_origin.as_deref().unwrap_or(&self.public_origin)).map_err(|_| {
                Error::Unavailable("B2B wallet sign-in origin is not configured".into())
            })?;
        let id = Uuid::new_v4();
        let expires_at = Utc::now() + Duration::minutes(5);
        let message = format!(
            "Pay3Flow B2B Projects\n\nSign in to manage your business projects and API tokens.\nThis signature authorizes no transaction.\n\nOrigin: {origin}\nChain ID: 1\nAddress: {address}\nNonce: {id}\nExpires: {expires_at}"
        );
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        tx.execute(
            "DELETE FROM b2b_wallet_challenges WHERE expires_at <= now()",
            &[],
        )
        .await?;
        tx.query_one(
            "SELECT pg_advisory_xact_lock(hashtextextended('b2b-wallet:' || $1, 0))",
            &[&address],
        )
        .await?;
        let recent: i64 = tx.query_one(
            "SELECT count(*) FROM b2b_wallet_challenges WHERE address = $1 AND expires_at > now()",
            &[&address],
        ).await?.get(0);
        if recent >= 10 {
            return Err(Error::Conflict(
                "Too many wallet sign-in requests. Try again in five minutes.".into(),
            ));
        }
        tx.execute(
            "INSERT INTO b2b_wallet_challenges (id, address, message, expires_at) VALUES ($1, $2, $3, $4)",
            &[&id, &address, &message, &expires_at],
        ).await?;
        tx.commit().await?;
        Ok(WalletChallenge {
            id,
            message,
            origin,
            expires_at,
        })
    }

    pub(crate) async fn wallet_proof(&self, proof: WalletProof) -> Result<WalletSession> {
        if !matches!(proof.signature.len(), 130 | 132) {
            return Err(Error::Unauthorized(
                "Invalid Ethereum wallet signature".into(),
            ));
        }
        let mut client = self.client().await?;
        let challenge = client
            .query_opt(
                "SELECT address, message FROM b2b_wallet_challenges \
             WHERE id = $1 AND expires_at > now() AND consumed_at IS NULL",
                &[&proof.challenge_id],
            )
            .await?
            .ok_or_else(|| {
                Error::Unauthorized("Wallet sign-in challenge is invalid or expired".into())
            })?;
        let address: String = challenge.get(0);
        let message: String = challenge.get(1);
        verify_evm_message(&message, &proof.signature, &address)
            .map_err(|_| Error::Unauthorized("Invalid Ethereum wallet signature".into()))?;

        let tx = client.transaction().await?;
        if tx
            .execute(
                "UPDATE b2b_wallet_challenges SET consumed_at = now() \
             WHERE id = $1 AND expires_at > now() AND consumed_at IS NULL",
                &[&proof.challenge_id],
            )
            .await?
            != 1
        {
            return Err(Error::Unauthorized(
                "Wallet sign-in challenge is invalid or expired".into(),
            ));
        }
        tx.execute(
            "INSERT INTO b2b_merchants (wallet_address, name, status) VALUES ($1, 'Ethereum wallet', 'draft') \
             ON CONFLICT (wallet_address) DO NOTHING",
            &[&address],
        ).await?;
        let merchant_id: Uuid = tx
            .query_opt(
                "SELECT id FROM b2b_merchants WHERE wallet_address = $1 AND status <> 'suspended'",
                &[&address],
            )
            .await?
            .ok_or_else(unauthorized)?
            .get(0);
        tx.execute(
            "DELETE FROM b2b_wallet_sessions WHERE expires_at <= now()",
            &[],
        )
        .await?;
        let token = format!("{SESSION_PREFIX}{}", random_token());
        tx.execute(
            "INSERT INTO b2b_wallet_sessions (token_hash, merchant_id, expires_at) \
             VALUES ($1, $2, now() + interval '1 hour')",
            &[&session_hash(&token)?, &merchant_id],
        )
        .await?;
        tx.commit().await?;
        Ok(WalletSession { token })
    }

    pub(crate) async fn wallet_merchant(&self, token: &str) -> Result<Uuid> {
        let hash = session_hash(token)?;
        Ok(self.client().await?.query_opt(
            "SELECT m.id FROM b2b_wallet_sessions s JOIN b2b_merchants m ON m.id = s.merchant_id \
             WHERE s.token_hash = $1 AND s.expires_at > now() AND m.status <> 'suspended'",
            &[&hash],
        ).await?.ok_or_else(unauthorized)?.get(0))
    }

    pub(crate) async fn revoke_wallet_session(&self, token: &str) -> Result<()> {
        let hash = session_hash(token)?;
        self.client()
            .await?
            .execute(
                "DELETE FROM b2b_wallet_sessions WHERE token_hash = $1",
                &[&hash],
            )
            .await?;
        Ok(())
    }
}
