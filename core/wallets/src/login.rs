//! Wallet sign-in keeps relay identity and delegation on the server.
use super::{
    config::PROFILE,
    error::{invalid, Error, Result},
    repo,
    wallet::{proof_wallet, ChallengeRequest, ProofRequest},
    Service,
};
use chrono::{Duration, Utc};
use deadpool_postgres::GenericClient;
use serde_json::{json, Value};
use uuid::Uuid;

// Serialize account creation and binding for a wallet, including historical accounts.
pub async fn lock_wallet(client: &impl GenericClient, chain: &str, address: &str) -> Result<()> {
    repo::login::lock_wallet(client, &format!("otc-login:{chain}:{address}")).await
}

pub async fn wallet_owner(
    client: &impl GenericClient,
    chain: &str,
    address: &str,
) -> Result<Option<String>> {
    let rows = repo::login::wallet_owners(client, chain, address).await?;
    match rows.as_slice() {
        [] => Ok(None),
        [owner] => Ok(Some(owner.clone())),
        _ => Err(Error::Conflict(
            "Wallet has conflicting account mappings; contact support.".into(),
        )),
    }
}

pub async fn attach_wallet(
    client: &impl GenericClient,
    actor: &str,
    chain: &str,
    address: &str,
) -> Result<()> {
    lock_wallet(client, chain, address).await?;
    if wallet_owner(client, chain, address)
        .await?
        .is_some_and(|owner| owner != actor)
    {
        return Err(Error::Conflict(
            "Wallet already belongs to another OTC account.".into(),
        ));
    }
    repo::login::bind_login_wallet(client, chain, address, actor).await
}

impl Service {
    pub fn wallet_login_available(&self) -> bool {
        !self.cfg.relay_origin.trim().is_empty() && !self.wallet_proof_chains().is_empty()
    }
    pub async fn login_challenge(&self, request: ChallengeRequest) -> Result<Value> {
        if !self.wallet_login_available() || !self.wallet_proof_chain_available(&request.chain) {
            return Err(invalid(
                "Wallet sign-in is not configured. Contact support.",
            ));
        }
        let (chain, address) = proof_wallet(&request.chain, &request.address)?;
        let id = Uuid::new_v4();
        let expires = Utc::now() + Duration::minutes(5);
        let message = format!("Pay3Flow OTC sign-in\nOrigin: {}\nChain: {chain}\nAddress: {address}\nNonce: {id}\nExpires: {expires}\nSign in to your OTC account. This authorizes no transfer.", self.cfg.origin);
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        lock_wallet(&tx, &chain, &address).await?;
        let count = repo::login::recent_challenges(&tx, &chain, &address).await?;
        if count >= 10 {
            return Err(invalid(
                "Too many sign-in requests. Try again in five minutes.",
            ));
        }
        repo::login::insert_login_challenge(&tx, &id, &chain, &address, &message, &expires).await?;
        tx.commit().await?;
        self.wallet_challenge_response(id, &message, expires)
    }

    pub async fn login_prove(&self, request: ProofRequest) -> Result<Value> {
        if !self.wallet_login_available() {
            return Err(invalid(
                "Wallet sign-in is not configured. Contact support.",
            ));
        }
        let (chain, address, message) =
            repo::login::login_challenge(&self.pool.get().await?, &request.challenge_id)
                .await?
                .ok_or(Error::Unauthorized)?;
        self.verify_wallet_signature(&chain, &address, &message, &request)
            .await?;

        // Wallet accounts exist independently of relay availability. Reserve a stable
        // handle locally; federation provisions it only when a trade needs delegation.
        let actor = {
            let mut client = self.pool.get().await?;
            let tx = client.transaction().await?;
            lock_wallet(&tx, &chain, &address).await?;
            let actor = match wallet_owner(&tx, &chain, &address).await? {
                Some(actor) => actor,
                None => {
                    // Inventory wallets cannot acquire desk privileges through public signup.
                    if address == self.cfg.usdt_wallet || address == self.cfg.ever_wallet {
                        return Err(invalid(
                            "The desk account must be onboarded by an operator.",
                        ));
                    }
                    let actor = format!(
                        "{}/actors/otc-{}",
                        self.cfg.relay_origin.trim_end_matches('/'),
                        Uuid::new_v4().simple()
                    );
                    self.relay_actor_url(&actor)?;
                    let encrypted = self.secrets.encrypt("")?;
                    repo::login::insert_actor_link(&tx, &actor, &encrypted).await?;
                    actor
                }
            };
            attach_wallet(&tx, &actor, &chain, &address).await?;
            tx.commit().await?;
            actor
        };

        let id = Uuid::new_v4();
        let expires = Utc::now() + Duration::hours(8);
        let token = self.jwt.sign(&format!("otc:{id}"))?;
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        // Both replay races and expiry during provisioning must fail before issuing access.
        if repo::login::consume_login_challenge(&tx, &request.challenge_id).await? != 1 {
            return Err(Error::Unauthorized);
        }
        attach_wallet(&tx, &actor, &chain, &address).await?;
        let credential: String = repo::login::unrevoked_credential(&tx, &actor)
            .await?
            .ok_or(Error::Unauthorized)?;
        repo::login::insert_session(
            &tx,
            &id,
            &actor,
            &credential,
            &expires,
            Some(&chain),
            Some(&address),
        )
        .await?;
        repo::login::verify_wallet(&tx, &actor, &chain, &address).await?;
        super::avatar::record(&tx, &actor, &chain, &address, request.public_key.as_deref()).await?;
        tx.commit().await?;
        tracing::debug!(%chain, "otc.session.wallet_signed_in");
        drop(client);
        self.session_info(&token).await
    }

    // The relay's signup transport creates an account-scoped federation key.
    // A dedicated advisory lock serializes delegation creation for each account.
    async fn create_login_delegation(&self, actor: &str) -> Result<String> {
        let response = self
            .http
            .post(format!(
                "{}/api/auth/api-key/generate",
                self.cfg.relay_origin.trim_end_matches('/')
            ))
            .json(&json!({"label":format!("Pay3Flow OTC {actor}")}))
            .send()
            .await?;
        if !response.status().is_success() {
            return Err(invalid("Wallet account creation failed. Please try again."));
        }
        let body: Value = response.json().await?;
        let credential = body["apiKey"].as_str().ok_or(Error::Unauthorized)?;
        if body["created"] != true
            || body["oratorLinked"] != true
            || !credential.starts_with("lf-")
            || credential.len() < 16
            || credential.len() > 512
            || !credential
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(Error::Unauthorized);
        }
        Ok(credential.to_owned())
    }

    pub async fn provision_login_actor(&self, actor: &str) -> Result<()> {
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        repo::login::lock_relay_link(&tx, &format!("otc-relay:{actor}")).await?;
        let (stored, managed, provisioned) = repo::login::actor_link(&tx, actor)
            .await?
            .ok_or_else(|| invalid("Account relay access must be restored by an operator."))?;
        if provisioned {
            return Ok(());
        }
        if !managed {
            return Err(Error::Unauthorized);
        }
        let mut credential = self.secrets.decrypt(&stored)?;
        if credential.is_empty() {
            credential = self.create_login_delegation(actor).await?;
            let encrypted = self.secrets.encrypt(&credential)?;
            repo::login::set_credential(&tx, actor, &encrypted).await?;
        }
        // Persist delegation before claiming so network failures retry with the same key.
        tx.commit().await?;
        drop(client);
        let url = self.relay_actor_url(actor)?;
        let handle = url.rsplit('/').next().ok_or(Error::Unauthorized)?;
        let response = self.http.post(format!("{}/actors", self.cfg.relay_origin.trim_end_matches('/')))
            .bearer_auth(&credential)
            .json(&json!({"@context":"https://www.w3.org/ns/activitystreams","type":"Create","object":{"type":"Service","preferredUsername":handle}}))
            .send().await?;
        if !response.status().is_success() {
            return Err(invalid("Wallet account creation failed. Please try again."));
        }
        let body: Value = response.json().await?;
        if body["id"] != actor {
            return Err(Error::Unauthorized);
        }
        // Verify ownership and the same relay contract required for existing LF sessions.
        let response = self
            .http
            .get(format!("{url}/outbox"))
            .bearer_auth(&credential)
            .send()
            .await?;
        if !response.status().is_success()
            || response
                .headers()
                .get("x-relay-owner")
                .and_then(|v| v.to_str().ok())
                != Some(actor)
            || response
                .headers()
                .get("x-relay-profile")
                .and_then(|v| v.to_str().ok())
                != Some(PROFILE)
            || (!self.cfg.demo
                && response
                    .headers()
                    .get("x-relay-signatures")
                    .and_then(|v| v.to_str().ok())
                    != Some("required"))
        {
            return Err(Error::Unauthorized);
        }
        repo::login::mark_provisioned(&self.pool.get().await?, actor).await?;
        Ok(())
    }

    pub async fn guest_session(&self) -> Result<Value> {
        if self.cfg.configured_routes().is_empty() || !self.p2p_available() {
            return Err(Error::Disabled);
        }
        let id = Uuid::new_v4();
        // The actor identifier can be visible to a peer. It is independent
        // of the session secret and never derived from a submitted address.
        let actor = format!("guest:{}", Uuid::new_v4());
        let token = self.jwt.sign(&format!("otc:{id}"))?;
        let expires = Utc::now() + Duration::days(7);
        let db = self.pool.get().await?;
        repo::login::insert_session(&db, &id, &actor, "", &expires, None, None).await?;
        drop(db);
        self.session_info(&token).await
    }

    pub async fn session_info(&self, token: &str) -> Result<Value> {
        let (id, actor) = self.order_session(token).await?;
        let client = self.pool.get().await?;
        let (expires_at, login_chain, login_address) = repo::login::session_info(&client, &id)
            .await?
            .ok_or(Error::Unauthorized)?;
        if actor.starts_with("guest:") {
            return Ok(
                json!({"token":token,"actor":actor,"guest":true,"desk":false,
                "expires_at":expires_at,"signing_wallet":null,"wallets":[]}),
            );
        }
        // Login identities outlive the time-limited proof needed to transfer funds.
        let linked = repo::avatar::actor_wallets(&client, &actor).await?;
        let login_wallets: Vec<_> = linked
            .iter()
            .map(|(chain, address)| json!({"chain":chain,"address":address}))
            .collect();
        let avatars = repo::avatar::actor_avatars(&client, &actor).await?;
        let profile = super::avatar::custom_avatar(&avatars);
        let verified =
            repo::login::verified_wallets(&client, &actor, super::repo::WALLET_VERIFICATION_DAYS)
                .await?;
        let keys = verified
            .iter()
            .map(|(chain, address, _)| super::aml::key(chain, address).ok())
            .collect::<Vec<_>>();
        let scores = super::aml::scores(&client, keys.iter().flatten().cloned()).await;
        let wallets: Vec<Value> = verified
            .into_iter()
            .zip(keys)
            .map(|((chain, address, verified_at), key)| {
                let aml_score = key
                    .and_then(|key| scores.get(&key))
                    .copied()
                    .unwrap_or_default();
                let avatar = profile
                    .or_else(|| avatars.get(&(chain.clone(), address.clone())))
                    .cloned()
                    .unwrap_or_else(|| super::avatar::identicon(&address));
                json!({
                    "chain":chain, "address":address, "verified_at":verified_at,
                    "avatar":avatar, "aml_score":aml_score
                })
            })
            .collect();
        let signing_wallet = login_chain
            .zip(login_address)
            .map(|(chain, address)| json!({"chain":chain,"address":address}));
        Ok(
            json!({"token":token,"actor":actor,"desk":actor==self.cfg.desk_actor,"expires_at":expires_at,"signing_wallet":signing_wallet,"login_wallets":login_wallets,"wallets":wallets}),
        )
    }
}
