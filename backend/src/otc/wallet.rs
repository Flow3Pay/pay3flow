use super::{
    config::PROFILE,
    error::{invalid, Error, Result},
    repo, Service,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::{Duration, Utc};
use ed25519_dalek::{Signature as EdSignature, VerifyingKey};
use k256::ecdsa::{RecoveryId, Signature, VerifyingKey as EvmKey};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::Digest;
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

fn proof_wallet(network: &str, value: &str) -> Result<(String, String)> {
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
        if !matches!(chain.as_str(), "ethereum" | "everscale")
            && !self.wallet_proof_chain_available(&chain)
        {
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
        Ok(
            json!({"id":id,"message":message,"expires_at":expires,"everscale_data":STANDARD.encode(message.as_bytes()),"withSignatureId":false}),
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
        super::avatar::record(&tx, &chain, &address, request.public_key.as_deref()).await?;
        tx.commit().await?;
        Ok(json!({"chain":chain,"address":address,"verified":true}))
    }
    pub(crate) async fn verify_wallet_signature(
        &self,
        chain: &str,
        address: &str,
        message: &str,
        request: &ProofRequest,
    ) -> Result<()> {
        if let Some(chain_id) = super::config::evm_chain_id(chain) {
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
        } else {
            return Err(invalid(
                "wallet ownership proof is not supported on this network",
            ));
        }
        Ok(())
    }
    fn wallet_proof_chain_available(&self, chain: &str) -> bool {
        super::config::evm_chain_id(chain).is_some_and(|_| {
            self.cfg
                .p2p_evm_rpcs(chain)
                .is_some_and(|rpcs| rpcs.len() >= 2)
        })
    }
    pub(crate) fn wallet_proof_chains(&self) -> Vec<&'static str> {
        let mut chains = Vec::new();
        if self.wallet_login_chain_available("ethereum") {
            chains.push("ethereum");
        }
        for chain in [
            "gnosis",
            "arbitrum-one",
            "base",
            "polygon-pos",
            "avalanche-c",
            "bnb-smart-chain",
            "optimism",
            "sei",
        ] {
            if self.wallet_proof_chain_available(chain) {
                chains.push(chain);
            }
        }
        if self.wallet_login_chain_available("everscale") {
            chains.push("everscale");
        }
        chains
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
}
