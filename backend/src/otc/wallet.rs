use super::{
    config::PROFILE,
    error::{invalid, Error, Result},
    repo, Service,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use blake2::{
    digest::{Update, VariableOutput},
    Blake2bVar,
};
use chrono::{Duration, Utc};
use ed25519_dalek::{Signature as EdSignature, VerifyingKey};
use k256::ecdsa::{RecoveryId, Signature, VerifyingKey as EvmKey};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sha3::Keccak256;
use uuid::Uuid;

pub(crate) fn address(chain: &str, value: &str) -> Result<String> {
    let valid = match chain {
        "ethereum" => {
            value.len() == 42
                && value.starts_with("0x")
                && value[2..].bytes().all(|b| b.is_ascii_hexdigit())
        }
        "everscale" => value.split_once(':').is_some_and(|(workchain, hash)| {
            workchain == "0" && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())
        }),
        _ => false,
    };
    if !valid {
        return Err(invalid("invalid wallet address or chain"));
    }
    Ok(value.to_ascii_lowercase())
}

pub(crate) fn custody_wallet(network: &str, value: &str) -> Result<(String, String)> {
    let network = crate::route_engine::canonical_network_id(network);
    if !crate::route_execution::supports_otc_wallet_network(&network) {
        return Err(invalid("unsupported OTC wallet network"));
    }

    let address = match network.as_str() {
        "ethereum" | "gnosis" | "arbitrum-one" | "base" | "polygon-pos" | "avalanche-c"
        | "bnb-smart-chain" | "optimism" | "sei" => value.to_ascii_lowercase(),
        "near" => value.to_ascii_lowercase(),
        "sui" | "aptos" => {
            let value = value
                .strip_prefix("0x")
                .or_else(|| value.strip_prefix("0X"))
                .unwrap_or(value);
            format!("0x{}", value.to_ascii_lowercase())
        }
        "ton" => {
            crate::route_execution::validate_otc_wallet_address(&network, value)
                .map_err(|_| invalid("invalid wallet address or network"))?;
            super::chain::ton::canonical_address(value)
                .ok_or_else(|| invalid("invalid wallet address or network"))?
        }
        _ => value.to_string(),
    };
    crate::route_execution::validate_otc_wallet_address(&network, &address)
        .map_err(|_| invalid("invalid wallet address or network"))?;
    Ok((network, address))
}

pub(crate) fn proof_wallet(network: &str, value: &str) -> Result<(String, String)> {
    if network == "everscale" {
        return Ok((
            network.to_string(),
            address(network, value).map_err(|_| invalid("invalid wallet address or network"))?,
        ));
    }
    custody_wallet(network, value)
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    crate::core::hex::to_hex(bytes)
}
pub(crate) fn unhex(value: &str) -> Result<Vec<u8>> {
    let value = value.strip_prefix("0x").unwrap_or(value);
    if value.len() % 2 != 0
        || value.len() > 100_000
        || !value.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(invalid("invalid hex"));
    }
    value
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let value = std::str::from_utf8(pair).map_err(|_| invalid("invalid hex"))?;
            u8::from_str_radix(value, 16).map_err(|_| invalid("invalid hex"))
        })
        .collect()
}
pub(crate) fn verify_evm(message: &str, signature: &str, expected: &str) -> Result<()> {
    let bytes = unhex(signature)?;
    if bytes.len() != 65 {
        return Err(Error::Unauthorized);
    }
    let signature = Signature::from_slice(&bytes[..64]).map_err(|_| Error::Unauthorized)?;
    let recovery = RecoveryId::try_from(match bytes[64] {
        27 | 28 => bytes[64] - 27,
        0 | 1 => bytes[64],
        _ => return Err(Error::Unauthorized),
    })
    .map_err(|_| Error::Unauthorized)?;
    let prefixed = format!("\x19Ethereum Signed Message:\n{}{message}", message.len());
    let key = EvmKey::recover_from_digest(
        Keccak256::new_with_prefix(prefixed.as_bytes()),
        &signature,
        recovery,
    )
    .map_err(|_| Error::Unauthorized)?;
    let point = key.to_encoded_point(false);
    let hash = Keccak256::digest(&point.as_bytes()[1..]);
    if format!("0x{}", hex(&hash[12..])) != expected {
        return Err(Error::Unauthorized);
    }
    Ok(())
}

fn verify_ed25519(message: &[u8], signature: &[u8], public_key: &[u8]) -> Result<()> {
    let signature = EdSignature::from_slice(signature).map_err(|_| Error::Unauthorized)?;
    let public_key: [u8; 32] = public_key.try_into().map_err(|_| Error::Unauthorized)?;
    VerifyingKey::from_bytes(&public_key)
        .map_err(|_| Error::Unauthorized)?
        .verify_strict(message, &signature)
        .map_err(|_| Error::Unauthorized)
}

fn decode_near_public_key(value: &str) -> Result<Vec<u8>> {
    let key = value.strip_prefix("ed25519:").ok_or(Error::Unauthorized)?;
    bs58::decode(key)
        .into_vec()
        .map_err(|_| Error::Unauthorized)
}

fn aptos_address(public_key: &[u8]) -> Result<String> {
    if public_key.len() != 32 {
        return Err(Error::Unauthorized);
    }
    let mut hasher = sha3::Sha3_256::new();
    sha3::Digest::update(&mut hasher, public_key);
    sha3::Digest::update(&mut hasher, [0]);
    Ok(format!("0x{}", hex(&hasher.finalize())))
}

fn solana_address(public_key: &[u8]) -> Result<String> {
    if public_key.len() != 32 {
        return Err(Error::Unauthorized);
    }
    Ok(bs58::encode(public_key).into_string())
}

fn sui_address(public_key: &[u8]) -> Result<String> {
    if public_key.len() != 32 {
        return Err(Error::Unauthorized);
    }
    let mut hasher = Blake2bVar::new(32).map_err(|_| Error::Unauthorized)?;
    hasher.update(&[0]);
    hasher.update(public_key);
    let mut digest = [0; 32];
    hasher
        .finalize_variable(&mut digest)
        .map_err(|_| Error::Unauthorized)?;
    Ok(format!("0x{}", hex(&digest)))
}

fn sui_personal_message_digest(message: &[u8]) -> Result<[u8; 32]> {
    let mut bcs_length = Vec::new();
    let mut length = message.len();
    while length >= 0x80 {
        bcs_length.push((length as u8) | 0x80);
        length >>= 7;
    }
    bcs_length.push(length as u8);

    let mut hasher = Blake2bVar::new(32).map_err(|_| Error::Unauthorized)?;
    hasher.update(&[3, 0, 0]);
    hasher.update(&bcs_length);
    hasher.update(message);
    let mut digest = [0; 32];
    hasher
        .finalize_variable(&mut digest)
        .map_err(|_| Error::Unauthorized)?;
    Ok(digest)
}

fn tron_address_from_signature(message: &[u8], signature: &[u8]) -> Result<String> {
    if signature.len() != 65 {
        return Err(Error::Unauthorized);
    }
    let signature_bytes =
        Signature::from_slice(&signature[..64]).map_err(|_| Error::Unauthorized)?;
    let recovery = RecoveryId::try_from(match signature[64] {
        27 | 28 => signature[64] - 27,
        0 | 1 => signature[64],
        _ => return Err(Error::Unauthorized),
    })
    .map_err(|_| Error::Unauthorized)?;
    let prefix = format!("\x19TRON Signed Message:\n{}", message.len());
    let mut preimage = Vec::with_capacity(prefix.len() + message.len());
    preimage.extend_from_slice(prefix.as_bytes());
    preimage.extend_from_slice(message);
    let key = EvmKey::recover_from_digest(
        Keccak256::new_with_prefix(preimage),
        &signature_bytes,
        recovery,
    )
    .map_err(|_| Error::Unauthorized)?;
    let point = key.to_encoded_point(false);
    let hash = Keccak256::digest(&point.as_bytes()[1..]);
    let mut payload = Vec::with_capacity(21);
    payload.push(0x41);
    payload.extend_from_slice(&hash[12..]);
    let checksum = Sha256::digest(Sha256::digest(&payload));
    payload.extend_from_slice(&checksum[..4]);
    Ok(bs58::encode(payload).into_string())
}

pub(crate) fn origin_host(origin: &str) -> Result<String> {
    let origin = origin.trim().trim_end_matches('/');
    let authority = origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"))
        .ok_or_else(|| invalid("OTC origin is invalid"))?;
    let host = authority
        .split('/')
        .next()
        .filter(|host| !host.is_empty() && !host.contains('@'))
        .ok_or_else(|| invalid("OTC origin is invalid"))?;
    Ok(host.to_ascii_lowercase())
}

fn near_nep413_payload(message: &str, nonce: &[u8], recipient: &str) -> Result<Vec<u8>> {
    if nonce.len() != 32 {
        return Err(Error::Unauthorized);
    }
    let mut payload = Vec::new();
    payload.extend_from_slice(&2_147_484_061u32.to_le_bytes());
    let message_length = u32::try_from(message.len()).map_err(|_| Error::Unauthorized)?;
    payload.extend_from_slice(&message_length.to_le_bytes());
    payload.extend_from_slice(message.as_bytes());
    payload.extend_from_slice(nonce);
    let recipient_length = u32::try_from(recipient.len()).map_err(|_| Error::Unauthorized)?;
    payload.extend_from_slice(&recipient_length.to_le_bytes());
    payload.extend_from_slice(recipient.as_bytes());
    payload.push(0);
    Ok(Sha256::digest(payload).to_vec())
}

pub(super) fn ton_sign_data_digest(
    address: &str,
    domain: &str,
    timestamp: u64,
    payload: &str,
) -> Result<[u8; 32]> {
    let (workchain, account) = address.split_once(':').ok_or(Error::Unauthorized)?;
    let workchain: i32 = workchain.parse().map_err(|_| Error::Unauthorized)?;
    let account = unhex(account)?;
    if account.len() != 32 {
        return Err(Error::Unauthorized);
    }
    let mut message = Vec::new();
    message.extend_from_slice(&0xffffu16.to_be_bytes());
    message.extend_from_slice(b"ton-connect/sign-data/");
    message.extend_from_slice(&workchain.to_be_bytes());
    message.extend_from_slice(&account);
    let domain_length = u32::try_from(domain.len()).map_err(|_| Error::Unauthorized)?;
    message.extend_from_slice(&domain_length.to_be_bytes());
    message.extend_from_slice(domain.as_bytes());
    message.extend_from_slice(&timestamp.to_be_bytes());
    message.extend_from_slice(b"txt");
    let payload_length = u32::try_from(payload.len()).map_err(|_| Error::Unauthorized)?;
    message.extend_from_slice(&payload_length.to_be_bytes());
    message.extend_from_slice(payload.as_bytes());
    Ok(Sha256::digest(message).into())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LinkRequest {
    pub actor: String,
    pub credential: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ChallengeRequest {
    pub chain: String,
    pub address: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProofRequest {
    pub challenge_id: Uuid,
    pub signature: String,
    pub public_key: Option<String>,
    pub proof: Option<WalletProofData>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum WalletProofData {
    Near {
        account_id: String,
        recipient: String,
        nonce: String,
    },
    Solana {
        signed_message: String,
    },
    Sui {
        bytes: String,
    },
    Aptos {
        full_message: String,
        message: String,
        nonce: String,
        address: String,
        chain_id: u64,
        prefix: String,
    },
    Ton {
        address: String,
        network: String,
        timestamp: u64,
        domain: String,
        payload: String,
    },
}
impl Service {
    pub(crate) async fn link(&self, request: LinkRequest) -> Result<Value> {
        let actor = self.relay_actor_url(&request.actor)?;
        if !request.credential.starts_with("lf-") || request.credential.len() > 512 {
            return Err(Error::Unauthorized);
        }
        let response = self
            .http
            .get(format!("{actor}/outbox"))
            .bearer_auth(&request.credential)
            .send()
            .await?;
        if (!self.cfg.demo
            && response
                .headers()
                .get("x-relay-signatures")
                .and_then(|h| h.to_str().ok())
                != Some("required"))
            || !response.status().is_success()
            || response
                .headers()
                .get("x-relay-owner")
                .and_then(|h| h.to_str().ok())
                != Some(&request.actor)
            || response
                .headers()
                .get("x-relay-profile")
                .and_then(|h| h.to_str().ok())
                != Some(PROFILE)
        {
            return Err(Error::Unauthorized);
        }
        let id = Uuid::new_v4();
        let expires = Utc::now() + Duration::hours(8);
        let encrypted = self.secrets.encrypt(&request.credential)?;
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        repo::login::upsert_actor_link(&tx, &request.actor, &encrypted).await?;
        repo::login::insert_plain_session(&tx, &id, &request.actor, &encrypted, &expires).await?;
        tx.commit().await?;
        Ok(
            json!({"token":self.jwt.sign(&format!("otc:{id}"))?,"actor":request.actor,"desk":request.actor==self.cfg.desk_actor,"expires_at":expires}),
        )
    }
    pub(crate) async fn challenge(
        &self,
        session: Uuid,
        actor: &str,
        request: ChallengeRequest,
    ) -> Result<Value> {
        let (chain, address) = proof_wallet(&request.chain, &request.address)?;
        if !self.wallet_proof_chain_available(&chain) {
            return Err(Error::Unavailable);
        }
        let id = Uuid::new_v4();
        let expires = Utc::now() + Duration::minutes(5);
        let message=format!("Pay3flow OTC wallet ownership\nOrigin: {}\nActor: {actor}\nChain: {chain}\nAddress: {address}\nNonce: {id}\nExpires: {expires}\nThis authorizes no transfer.",self.cfg.origin);
        let client = self.pool.get().await?;
        repo::login::insert_wallet_challenge(
            &client, &id, &session, &chain, &address, &message, &expires,
        )
        .await?;
        self.wallet_challenge_response(id, &message, expires)
    }
    pub(super) fn wallet_challenge_response(
        &self,
        id: Uuid,
        message: &str,
        expires: chrono::DateTime<Utc>,
    ) -> Result<Value> {
        let near_nonce = STANDARD.encode(Sha256::digest(id.as_bytes()));
        let near_recipient = origin_host(&self.cfg.origin)?;
        Ok(
            json!({"id":id,"message":message,"expires_at":expires,"everscale_data":STANDARD.encode(message.as_bytes()),"withSignatureId":false,"near_nonce":near_nonce,"near_recipient":near_recipient,"ton_network":"-239"}),
        )
    }
    pub(crate) async fn prove(
        &self,
        session: Uuid,
        actor: &str,
        request: ProofRequest,
    ) -> Result<Value> {
        let client = self.pool.get().await?;
        let (chain, address, message) =
            repo::login::wallet_challenge(&client, &request.challenge_id, &session)
                .await?
                .ok_or(Error::Unauthorized)?;
        drop(client);
        self.verify_wallet_signature(&chain, &address, &message, &request)
            .await?;
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        if repo::login::consume_wallet_challenge(&tx, &request.challenge_id, &session).await? != 1 {
            return Err(Error::Unauthorized);
        }
        if !repo::login::live_session(&tx, &session).await? {
            return Err(Error::Unauthorized);
        }
        super::login::attach_wallet(&tx, actor, &chain, &address).await?;
        repo::login::verify_wallet(&tx, &actor, &chain, &address).await?;
        super::avatar::record(&tx, actor, &chain, &address, request.public_key.as_deref()).await?;
        tx.commit().await?;
        self.queue_wallet_aml(&chain, &address);
        Ok(json!({"chain":chain,"address":address,"verified":true}))
    }
    pub(crate) async fn verify_wallet_signature(
        &self,
        chain: &str,
        address: &str,
        message: &str,
        request: &ProofRequest,
    ) -> Result<()> {
        self.verify_wallet_signature_at_origin(chain, address, message, request, &self.cfg.origin)
            .await
    }

    pub(crate) async fn verify_wallet_signature_at_origin(
        &self,
        chain: &str,
        address: &str,
        message: &str,
        request: &ProofRequest,
        origin: &str,
    ) -> Result<()> {
        if let Some(chain_id) = super::config::evm_chain_id(chain) {
            if request.proof.is_some() {
                return Err(Error::Unauthorized);
            }
            verify_evm(message, &request.signature, address)?;
            let net = if chain == "ethereum" {
                self.desk_evm()
            } else {
                let rpcs = self
                    .cfg
                    .p2p_evm_rpcs(chain)
                    .filter(|rpcs| rpcs.len() >= 2)
                    .ok_or(Error::Unavailable)?;
                super::chain::EvmNet {
                    rpcs: rpcs.to_vec(),
                    chain_id,
                    usdt: self.cfg.p2p_usdt().to_string(),
                }
            };
            self.evm_chain_matches(&net).await?;
            let code = self
                .evm_agree(&net, "eth_getCode", json!([address, "finalized"]))
                .await?;
            if code.as_str() != Some("0x") {
                return Err(invalid(
                    "contract wallets are outside the OTC ownership-proof MVP",
                ));
            }
        } else if chain == "everscale" {
            if request.proof.is_some() {
                return Err(Error::Unauthorized);
            }
            let public = unhex(request.public_key.as_deref().ok_or(Error::Unauthorized)?)?;
            let public: [u8; 32] = public.try_into().map_err(|_| Error::Unauthorized)?;
            let signature = STANDARD
                .decode(&request.signature)
                .map_err(|_| Error::Unauthorized)?;
            let signature = EdSignature::from_slice(&signature).map_err(|_| Error::Unauthorized)?;
            VerifyingKey::from_bytes(&public)
                .map_err(|_| Error::Unauthorized)?
                .verify_strict(&sha2::Sha256::digest(message.as_bytes()), &signature)
                .map_err(|_| Error::Unauthorized)?;
            self.verify_ever_key(address, &public).await?;
        } else if chain == "tron" {
            if request.proof.is_some() {
                return Err(Error::Unauthorized);
            }
            let signature = unhex(&request.signature)?;
            if tron_address_from_signature(message.as_bytes(), &signature)? != address {
                return Err(Error::Unauthorized);
            }
        } else if chain == "solana" {
            let Some(WalletProofData::Solana { signed_message }) = request.proof.as_ref() else {
                return Err(Error::Unauthorized);
            };
            let signed_message = STANDARD
                .decode(signed_message)
                .map_err(|_| Error::Unauthorized)?;
            if signed_message != message.as_bytes() {
                return Err(Error::Unauthorized);
            }
            let public = unhex(request.public_key.as_deref().ok_or(Error::Unauthorized)?)?;
            if solana_address(&public)? != address {
                return Err(Error::Unauthorized);
            }
            verify_ed25519(&signed_message, &unhex(&request.signature)?, &public)?;
        } else if chain == "sui" {
            let Some(WalletProofData::Sui { bytes }) = request.proof.as_ref() else {
                return Err(Error::Unauthorized);
            };
            let bytes = STANDARD.decode(bytes).map_err(|_| Error::Unauthorized)?;
            if bytes != message.as_bytes() {
                return Err(Error::Unauthorized);
            }
            let signature = STANDARD
                .decode(&request.signature)
                .map_err(|_| Error::Unauthorized)?;
            if signature.len() != 97 || signature[0] != 0 {
                return Err(Error::Unauthorized);
            }
            let public: [u8; 32] = signature[65..]
                .try_into()
                .map_err(|_| Error::Unauthorized)?;
            if sui_address(&public)? != address {
                return Err(Error::Unauthorized);
            }
            verify_ed25519(
                &sui_personal_message_digest(&bytes)?,
                &signature[1..65],
                &public,
            )?;
        } else if chain == "aptos" {
            let Some(WalletProofData::Aptos {
                full_message,
                message: signed_message,
                nonce,
                address: signed_address,
                chain_id,
                prefix,
            }) = request.proof.as_ref()
            else {
                return Err(Error::Unauthorized);
            };
            let expected_nonce = message
                .lines()
                .find_map(|line| line.strip_prefix("Nonce: "))
                .ok_or(Error::Unauthorized)?;
            if nonce != expected_nonce
                || signed_message != message
                || *chain_id != 1
                || prefix != "APTOS"
                || custody_wallet("aptos", signed_address)?.1 != address
                || !full_message.contains(message)
                || !full_message.contains(nonce)
                || !full_message.contains(signed_address)
                || !full_message.contains(&chain_id.to_string())
            {
                return Err(Error::Unauthorized);
            }
            let public = unhex(request.public_key.as_deref().ok_or(Error::Unauthorized)?)?;
            if aptos_address(&public)? != address {
                return Err(Error::Unauthorized);
            }
            verify_ed25519(
                full_message.as_bytes(),
                &unhex(&request.signature)?,
                &public,
            )?;
        } else if chain == "near" {
            let Some(WalletProofData::Near {
                account_id,
                recipient,
                nonce,
            }) = request.proof.as_ref()
            else {
                return Err(Error::Unauthorized);
            };
            let nonce = STANDARD.decode(nonce).map_err(|_| Error::Unauthorized)?;
            let expected_nonce = Sha256::digest(request.challenge_id.as_bytes());
            let expected_recipient = origin_host(origin)?;
            if account_id != address
                || recipient != &expected_recipient
                || nonce.as_slice() != expected_nonce.as_slice()
            {
                return Err(Error::Unauthorized);
            }
            let public_key = request.public_key.as_deref().ok_or(Error::Unauthorized)?;
            let public = decode_near_public_key(public_key)?;
            let signature = STANDARD
                .decode(&request.signature)
                .map_err(|_| Error::Unauthorized)?;
            verify_ed25519(
                &near_nep413_payload(message, &nonce, recipient)?,
                &signature,
                &public,
            )?;
            let endpoints = self
                .cfg
                .p2p_chain_endpoints("near")
                .ok_or(Error::Unavailable)?;
            if !self
                .near_full_access_key_matches(endpoints, account_id, public_key)
                .await?
            {
                return Err(Error::Unauthorized);
            }
        } else if chain == "ton" {
            let Some(WalletProofData::Ton {
                address: signed_address,
                network,
                timestamp,
                domain,
                payload,
            }) = request.proof.as_ref()
            else {
                return Err(Error::Unauthorized);
            };
            let canonical_signed_address =
                super::chain::ton::canonical_address(signed_address).ok_or(Error::Unauthorized)?;
            let expected_domain = origin_host(origin)?;
            let now = Utc::now().timestamp().max(0) as u64;
            if canonical_signed_address != address
                || network != "-239"
                || domain != &expected_domain
                || payload != message
                || timestamp.saturating_add(600) < now
                || *timestamp > now.saturating_add(60)
            {
                return Err(Error::Unauthorized);
            }
            let public = unhex(request.public_key.as_deref().ok_or(Error::Unauthorized)?)?;
            if !super::temp_wallet::ton::public_key_matches_address(&public, address)? {
                return Err(Error::Unauthorized);
            }
            let signature = STANDARD
                .decode(&request.signature)
                .map_err(|_| Error::Unauthorized)?;
            verify_ed25519(
                &ton_sign_data_digest(address, domain, *timestamp, payload)?,
                &signature,
                &public,
            )?;
        } else {
            return Err(invalid(
                "wallet ownership proof is not supported on this network",
            ));
        }
        Ok(())
    }
    pub(crate) fn wallet_proof_chain_available(&self, chain: &str) -> bool {
        match chain {
            "ethereum" => self.cfg.ethereum_rpc.len() >= 2,
            "everscale" => {
                super::everwallet::approved(&self.cfg.everwallet_code_hashes)
                    || (self.cfg.everscale_graphql.len() >= 2
                        && !self.cfg.everwallet_code_hashes.is_empty())
            }
            "near" => self.cfg.p2p_chain_endpoints("near").is_some(),
            "tron" | "solana" | "sui" | "aptos" | "ton" => true,
            _ => super::config::evm_chain_id(chain).is_some_and(|_| {
                self.cfg
                    .p2p_evm_rpcs(chain)
                    .is_some_and(|rpcs| rpcs.len() >= 2)
            }),
        }
    }
    pub(crate) fn wallet_proof_chains(&self) -> Vec<&'static str> {
        [
            "ethereum",
            "gnosis",
            "arbitrum-one",
            "base",
            "polygon-pos",
            "avalanche-c",
            "bnb-smart-chain",
            "optimism",
            "sei",
            "everscale",
            "near",
            "tron",
            "solana",
            "sui",
            "aptos",
            "ton",
        ]
        .into_iter()
        .filter(|chain| self.wallet_proof_chain_available(chain))
        .collect()
    }
    pub(super) async fn verify_ever_key(&self, address: &str, key: &[u8; 32]) -> Result<()> {
        // This exact immutable wallet's address commits to its signing key.
        // Deployment and RPC availability are not prerequisites for identity.
        // All balance/settlement checks still require the chain observers.
        if super::everwallet::approved(&self.cfg.everwallet_code_hashes)
            && super::everwallet::address(key)? == address
        {
            return Ok(());
        }
        let query="query($address:String!){accounts(filter:{id:{eq:$address}},limit:1){id acc_type code_hash code data}}";
        let data = self.ever_agree(query, json!({"address":address})).await?;
        let account = data["accounts"]
            .as_array()
            .and_then(|a| a.first())
            .ok_or(Error::Unauthorized)?;
        let code_hash = account["code_hash"].as_str().ok_or(Error::Unauthorized)?;
        if account["id"].as_str() != Some(address)
            || account["acc_type"].as_i64() != Some(1)
            || !self
                .cfg
                .everwallet_code_hashes
                .iter()
                .any(|h| h.eq_ignore_ascii_case(code_hash))
        {
            return Err(invalid("unsupported or inactive EverWallet account"));
        }
        let code = STANDARD
            .decode(account["code"].as_str().ok_or(Error::Unauthorized)?)
            .map_err(|_| Error::Unauthorized)?;
        let cell = everscale_types::boc::Boc::decode(&code).map_err(|_| Error::Unauthorized)?;
        if hex(&cell.repr_hash().0) != code_hash.to_ascii_lowercase() {
            return Err(Error::Unauthorized);
        }
        let data = STANDARD
            .decode(account["data"].as_str().ok_or(Error::Unauthorized)?)
            .map_err(|_| Error::Unauthorized)?;
        let cell = everscale_types::boc::Boc::decode(&data).map_err(|_| Error::Unauthorized)?;
        let actual = cell
            .as_slice()
            .map_err(|_| Error::Unauthorized)?
            .load_u256()
            .map_err(|_| Error::Unauthorized)?;
        if actual.0 != *key {
            return Err(Error::Unauthorized);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey as EdSigningKey};
    use k256::ecdsa::SigningKey as EcdsaSigningKey;

    #[test]
    fn wallet_addresses_are_chain_specific() {
        assert!(address("ethereum", "0x123").is_err());
        assert!(address("everscale", &format!("0:{}", "a".repeat(64))).is_ok());
        assert!(address("tron", "x").is_err());
    }

    #[test]
    fn custody_wallets_use_canonical_network_and_address_keys() {
        let ethereum = format!("0x{}", "AB".repeat(20));
        assert_eq!(
            custody_wallet("ETH", &ethereum).unwrap(),
            ("ethereum".into(), ethereum.to_ascii_lowercase())
        );

        assert_eq!(
            custody_wallet("SUI", &format!("0X{}", "AB".repeat(32))).unwrap(),
            ("sui".into(), format!("0x{}", "ab".repeat(32)))
        );
        assert_eq!(
            custody_wallet("near", "alice.near").unwrap(),
            ("near".into(), "alice.near".into())
        );

        let solana_address = bs58::encode([1_u8; 32]).into_string();
        assert_eq!(
            custody_wallet("sol", &solana_address).unwrap(),
            ("solana".into(), solana_address)
        );
        assert_eq!(
            custody_wallet("ton", &format!("0:{}", "AB".repeat(32))).unwrap(),
            ("ton".into(), format!("0:{}", "ab".repeat(32)))
        );
        let mut ton_friendly = vec![0x11, 0];
        ton_friendly.extend([0xab; 32]);
        let mut crc = 0_u16;
        for byte in &ton_friendly {
            crc ^= u16::from(*byte) << 8;
            for _ in 0..8 {
                crc = if crc & 0x8000 != 0 {
                    (crc << 1) ^ 0x1021
                } else {
                    crc << 1
                };
            }
        }
        ton_friendly.extend(crc.to_be_bytes());
        let ton_friendly = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(ton_friendly);
        assert_eq!(
            custody_wallet("ton", &ton_friendly).unwrap(),
            ("ton".into(), format!("0:{}", "ab".repeat(32)))
        );
    }

    #[test]
    fn custody_wallet_rejects_unsupported_or_invalid_addresses() {
        assert!(custody_wallet("everscale", &format!("0:{}", "a".repeat(64))).is_err());
        assert!(custody_wallet("near", "Alice.near").is_ok());
        assert!(custody_wallet("sui", "0x1234").is_err());
    }

    #[test]
    fn wallet_proof_uses_canonical_network_scoped_evm_addresses() {
        let address = format!("0x{}", "CD".repeat(20));
        assert_eq!(
            proof_wallet("base", &address).unwrap(),
            ("base".into(), address.to_ascii_lowercase())
        );
        assert_eq!(
            proof_wallet("everscale", &format!("0:{}", "AB".repeat(32))).unwrap(),
            ("everscale".into(), format!("0:{}", "ab".repeat(32)))
        );
    }

    #[test]
    fn near_nep413_proof_binds_message_recipient_and_nonce() {
        let key = EdSigningKey::from_bytes(&[7; 32]);
        let message = "origin-bound NEAR challenge";
        let nonce = [9; 32];
        let recipient = "pay3flow.example";
        let digest = near_nep413_payload(message, &nonce, recipient).unwrap();
        let signature = key.sign(&digest);
        verify_ed25519(
            &digest,
            &signature.to_bytes(),
            key.verifying_key().as_bytes(),
        )
        .unwrap();

        let other_recipient = near_nep413_payload(message, &nonce, "attacker.example").unwrap();
        assert!(verify_ed25519(
            &other_recipient,
            &signature.to_bytes(),
            key.verifying_key().as_bytes()
        )
        .is_err());
        assert_eq!(
            origin_host("https://Pay3Flow.example/").unwrap(),
            "pay3flow.example"
        );
    }

    #[test]
    fn solana_sui_and_aptos_derive_only_their_native_ed25519_addresses() {
        let key = EdSigningKey::from_bytes(&[8; 32]);
        let verifying_key = key.verifying_key();
        let public = verifying_key.as_bytes();
        let message = b"network-bound wallet challenge";

        let solana_signature = key.sign(message);
        assert_eq!(
            solana_address(public).unwrap(),
            bs58::encode(public).into_string()
        );
        verify_ed25519(message, &solana_signature.to_bytes(), public).unwrap();

        let sui_digest = sui_personal_message_digest(message).unwrap();
        let sui_signature = key.sign(&sui_digest);
        assert!(sui_address(public).unwrap().starts_with("0x"));
        verify_ed25519(&sui_digest, &sui_signature.to_bytes(), public).unwrap();
        assert!(verify_ed25519(message, &sui_signature.to_bytes(), public).is_err());

        let aptos_message = b"APTOS\nmessage: ownership\nnonce: one-time";
        let aptos_signature = key.sign(aptos_message);
        assert!(aptos_address(public).unwrap().starts_with("0x"));
        verify_ed25519(aptos_message, &aptos_signature.to_bytes(), public).unwrap();
        assert!(verify_ed25519(
            b"APTOS\nmessage: altered",
            &aptos_signature.to_bytes(),
            public
        )
        .is_err());
    }

    #[test]
    fn tron_sign_message_v2_recovers_case_sensitive_base58_address() {
        let key = EcdsaSigningKey::from_bytes((&[6; 32]).into()).unwrap();
        let message = b"Pay3flow TRON ownership challenge";
        let mut preimage = format!("\x19TRON Signed Message:\n{}", message.len()).into_bytes();
        preimage.extend_from_slice(message);
        let (signature, recovery) = key
            .sign_digest_recoverable(Keccak256::new_with_prefix(preimage))
            .unwrap();
        let mut bytes = signature.to_bytes().to_vec();
        bytes.push(recovery.to_byte() + 27);
        let address = tron_address_from_signature(message, &bytes).unwrap();
        assert_eq!(
            tron_address_from_signature(message, &bytes).unwrap(),
            address
        );
        assert_ne!(
            tron_address_from_signature(b"another message", &bytes).unwrap(),
            address
        );
    }

    #[test]
    fn ton_sign_data_is_bound_to_domain_payload_timestamp_and_derived_wallet() {
        let key = EdSigningKey::from_bytes(&[5; 32]);
        let verifying_key = key.verifying_key();
        let public = verifying_key.as_bytes();
        let friendly = super::super::temp_wallet::ton::address(public).unwrap();
        let address = super::super::chain::ton::canonical_address(&friendly).unwrap();
        assert!(
            super::super::temp_wallet::ton::public_key_matches_address(public, &address).unwrap()
        );

        let digest =
            ton_sign_data_digest(&address, "pay3flow.example", 1_800_000_000, "challenge").unwrap();
        let signature = key.sign(&digest);
        verify_ed25519(&digest, &signature.to_bytes(), public).unwrap();
        let altered =
            ton_sign_data_digest(&address, "attacker.example", 1_800_000_000, "challenge").unwrap();
        assert!(verify_ed25519(&altered, &signature.to_bytes(), public).is_err());
        assert!(
            !super::super::temp_wallet::ton::public_key_matches_address(&[4; 32], &address)
                .unwrap()
        );
    }
}
