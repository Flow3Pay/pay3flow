//! One-time wallet proofs and short-lived sessions for B2B Projects.

use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::{random_token, Error, Result, Service};
use pay3flow_wallets::{
    self as wallets, proof_wallet, verify_evm_message, wallet_address, wallet_origin_host,
};

pub(crate) use pay3flow_wallets::WalletProofRequest as WalletProof;

const SESSION_PREFIX: &str = "b2b_wallet_";
const WALLET_CHAINS: [&str; 8] = [
    "ethereum",
    "tron",
    "solana",
    "sui",
    "aptos",
    "ton",
    "near",
    "everscale",
];

pub(crate) fn wallet_chains(wallets: &wallets::Service) -> Vec<&'static str> {
    WALLET_CHAINS
        .into_iter()
        .filter(|chain| *chain == "ethereum" || wallets.wallet_proof_chain_available(chain))
        .collect()
}

fn ethereum() -> String {
    "ethereum".into()
}

fn merchant_wallet_key(chain: &str, address: &str) -> String {
    if chain == "ethereum" {
        address.to_owned()
    } else {
        format!("{chain}:{address}")
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WalletChallengeRequest {
    pub address: String,
    #[serde(default = "ethereum")]
    pub chain: String,
    /// Origin of the dashboard that asked for the challenge, reported by its
    /// server-side proxy. The signed message has to name the page the merchant
    /// is looking at, and in development that page runs on its own loopback
    /// port instead of the backend's own origin.
    #[serde(default)]
    pub origin: Option<String>,
}

#[derive(Serialize)]
pub struct WalletChallenge {
    pub id: Uuid,
    pub chain: String,
    pub message: String,
    pub origin: String,
    pub expires_at: DateTime<Utc>,
    pub everscale_data: String,
    pub near_nonce: String,
    pub near_recipient: String,
    pub ton_network: &'static str,
}

#[derive(Serialize)]
pub struct WalletSession {
    pub token: String,
}

pub(crate) fn origin(value: &str) -> anyhow::Result<String> {
    let url = reqwest::Url::parse(value)?;
    let loopback = is_loopback(&url);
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

fn is_loopback(url: &reqwest::Url) -> bool {
    matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
}

/// The origin the signed message names. A dashboard that reports its own origin
/// is honoured only when it is as local as this instance: development runs the
/// pages on a loopback port of their own, while a deployed instance keeps its
/// configured origin so no other page can have a message signed for itself.
pub(crate) fn sign_in_origin(configured: &str, requested: Option<&str>) -> String {
    let Some(requested) = requested
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .and_then(|value| origin(value).ok())
    else {
        return configured.to_string();
    };
    let local = |value: &str| {
        reqwest::Url::parse(value)
            .as_ref()
            .is_ok_and(|url| is_loopback(url))
    };
    if requested == configured || (local(configured) && local(&requested)) {
        requested
    } else {
        configured.to_string()
    }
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
        wallets: &wallets::Service,
        request: WalletChallengeRequest,
    ) -> Result<WalletChallenge> {
        let chain = request.chain;
        if !wallet_chains(wallets).contains(&chain.as_str()) {
            return Err(Error::Invalid(
                "This network is unavailable for wallet sign-in".into(),
            ));
        }
        let address = if chain == "ethereum" {
            wallet_address(&chain, request.address.trim())
        } else {
            proof_wallet(&chain, request.address.trim()).map(|(_, address)| address)
        }
        .map_err(|_| Error::Invalid("Enter a valid address for the selected network".into()))?;
        let configured = origin(self.wallet_origin.as_deref().unwrap_or(&self.public_origin))
            .map_err(|_| {
                Error::Unavailable("B2B wallet sign-in origin is not configured".into())
            })?;
        let origin = sign_in_origin(&configured, request.origin.as_deref());
        let id = Uuid::new_v4();
        let near_recipient = wallet_origin_host(&origin).map_err(|_| {
            Error::Unavailable("B2B wallet sign-in origin is not configured".into())
        })?;
        let expires_at = Utc::now() + Duration::minutes(5);
        let message = format!(
            "Pay3Flow B2B Projects\n\nSign in to manage your business projects and API tokens.\nThis signature authorizes no transaction.\n\nOrigin: {origin}\nChain: {chain}\nAddress: {address}\nNonce: {id}\nExpires: {expires_at}"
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
            &[&merchant_wallet_key(&chain, &address)],
        )
        .await?;
        let recent: i64 = tx.query_one(
            "SELECT count(*) FROM b2b_wallet_challenges WHERE address = $1 AND chain = $2 AND expires_at > now()",
            &[&address, &chain],
        ).await?.get(0);
        if recent >= 10 {
            return Err(Error::Conflict(
                "Too many wallet sign-in requests. Try again in five minutes.".into(),
            ));
        }
        tx.execute(
            "INSERT INTO b2b_wallet_challenges (id, address, message, expires_at, chain, sign_in_origin) VALUES ($1, $2, $3, $4, $5, $6)",
            &[&id, &address, &message, &expires_at, &chain, &origin],
        ).await?;
        tx.commit().await?;
        Ok(WalletChallenge {
            id,
            chain,
            everscale_data: STANDARD.encode(message.as_bytes()),
            near_nonce: STANDARD.encode(Sha256::digest(id.as_bytes())),
            near_recipient,
            ton_network: "-239",
            message,
            origin,
            expires_at,
        })
    }

    pub(crate) async fn wallet_proof(
        &self,
        wallets: &wallets::Service,
        proof: WalletProof,
    ) -> Result<WalletSession> {
        let invalid_signature = || Error::Unauthorized("Invalid wallet signature".into());
        let challenge = self
            .client()
            .await?
            .query_opt(
                "SELECT address, message, chain, sign_in_origin FROM b2b_wallet_challenges \
             WHERE id = $1 AND expires_at > now() AND consumed_at IS NULL",
                &[&proof.challenge_id],
            )
            .await?
            .ok_or_else(|| {
                Error::Unauthorized("Wallet sign-in challenge is invalid or expired".into())
            })?;
        let address: String = challenge.get(0);
        let message: String = challenge.get(1);
        let chain: String = challenge.get(2);
        if chain == "ethereum" {
            if proof.proof.is_some() || !matches!(proof.signature.len(), 130 | 132) {
                return Err(invalid_signature());
            }
            verify_evm_message(&message, &proof.signature, &address)
                .map_err(|_| invalid_signature())?;
        } else {
            let origin: Option<String> = challenge.get(3);
            let origin = origin.as_deref().ok_or_else(invalid_signature)?;
            if !wallet_chains(wallets).contains(&chain.as_str()) {
                return Err(Error::Unavailable(
                    "This network is unavailable for wallet sign-in".into(),
                ));
            }
            wallets
                .verify_wallet_signature_at_origin(&chain, &address, &message, &proof, origin)
                .await
                .map_err(|err| match err {
                    wallets::Error::Unavailable | wallets::Error::Http(_) => {
                        Error::Unavailable("Wallet verification is temporarily unavailable".into())
                    }
                    _ => invalid_signature(),
                })?;
        }
        let address = merchant_wallet_key(&chain, &address);
        let name = if chain == "ethereum" {
            "Ethereum wallet"
        } else {
            "Wallet"
        };

        let mut client = self.client().await?;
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
            "INSERT INTO b2b_merchants (wallet_address, name, status) VALUES ($1, $2, 'draft') \
             ON CONFLICT (wallet_address) DO NOTHING",
            &[&address, &name],
        )
        .await?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wallet_identity_keeps_old_ethereum_owners_and_separates_networks() {
        let address = "0x1111111111111111111111111111111111111111";
        assert_eq!(merchant_wallet_key("ethereum", address), address);
        assert_ne!(
            merchant_wallet_key("sui", address),
            merchant_wallet_key("aptos", address)
        );
        let legacy: WalletChallengeRequest =
            serde_json::from_value(serde_json::json!({"address": address})).unwrap();
        assert_eq!(legacy.chain, "ethereum");
    }

    #[test]
    fn a_deployment_keeps_its_configured_sign_in_origin() {
        let configured = "https://pay3flow.example";
        for requested in [
            None,
            Some(""),
            Some("https://phishing.example"),
            Some("http://127.0.0.1:5173"),
            Some("not an origin"),
            Some("https://pay3flow.example/business"),
        ] {
            assert_eq!(
                sign_in_origin(configured, requested),
                configured,
                "requested {requested:?}"
            );
        }
        assert_eq!(
            sign_in_origin(configured, Some("https://pay3flow.example")),
            configured
        );
    }

    /// The development dashboard runs on its own loopback port, so the message
    /// it asks the merchant to sign has to name that page and not the backend.
    #[test]
    fn a_local_dashboard_signs_for_its_own_loopback_origin() {
        for (configured, requested) in [
            ("http://localhost:8080", "http://127.0.0.1:5173"),
            ("http://localhost:8080", "http://localhost:3000"),
            ("http://127.0.0.1:8080", "http://[::1]:5173"),
        ] {
            assert_eq!(sign_in_origin(configured, Some(requested)), requested);
        }
    }
}
