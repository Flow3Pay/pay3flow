use base64::Engine;
use sha2::{Digest, Sha256};
use thiserror::Error;
#[derive(Debug, Error)]
pub enum RouteExecutionError {
    #[error("wallet execution is disabled")]
    Disabled,
    #[error("invalid or expired route execution token")]
    InvalidToken,
    #[error("unsupported executable route")]
    UnsupportedRoute,
    #[error("invalid wallet address for the selected network")]
    InvalidAddress,
    #[error("invalid execution amount")]
    InvalidAmount,
    #[error("route execution was not found")]
    NotFound,
    #[error("invalid execution submission")]
    InvalidSubmission,
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

impl From<tokio_postgres::Error> for RouteExecutionError {
    fn from(error: tokio_postgres::Error) -> Self {
        Self::Internal(error.into())
    }
}

impl From<deadpool_postgres::PoolError> for RouteExecutionError {
    fn from(error: deadpool_postgres::PoolError) -> Self {
        Self::Internal(error.into())
    }
}

impl From<serde_json::Error> for RouteExecutionError {
    fn from(error: serde_json::Error) -> Self {
        Self::Internal(error.into())
    }
}

const OTC_WALLET_NETWORKS: &[&str] = &[
    "ethereum",
    "gnosis",
    "arbitrum-one",
    "base",
    "polygon-pos",
    "avalanche-c",
    "bnb-smart-chain",
    "optimism",
    "sei",
    "near",
    "tron",
    "solana",
    "sui",
    "ton",
    "aptos",
];

pub fn otc_wallet_networks() -> &'static [&'static str] {
    OTC_WALLET_NETWORKS
}

pub fn supported_wallet_network(network: &str) -> bool {
    OTC_WALLET_NETWORKS.contains(&network)
}

pub fn validate_wallet_address(network: &str, address: &str) -> Result<(), RouteExecutionError> {
    let valid = match network {
        "solana" => bs58::decode(address)
            .into_vec()
            .is_ok_and(|bytes| bytes.len() == 32 && bytes.iter().any(|byte| *byte != 0)),
        "sui" => {
            let value = address.strip_prefix("0x").unwrap_or(address);
            value.len() == 64
                && value.bytes().all(|byte| byte.is_ascii_hexdigit())
                && value.bytes().any(|byte| byte != b'0')
        }
        "aptos" => {
            let value = address.strip_prefix("0x").unwrap_or(address);
            (1..=64).contains(&value.len())
                && value.bytes().all(|byte| byte.is_ascii_hexdigit())
                && value.bytes().any(|byte| byte != b'0')
        }
        "ton" => {
            if let Some((workchain, hash)) = address.split_once(':') {
                matches!(workchain, "0" | "-1")
                    && hash.len() == 64
                    && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
            } else {
                use base64::engine::general_purpose::URL_SAFE_NO_PAD;
                let decoded = URL_SAFE_NO_PAD.decode(address).ok();
                decoded.is_some_and(|bytes| {
                    if bytes.len() != 36 || !matches!(bytes[0], 0x11 | 0x51) {
                        return false;
                    }
                    let expected = u16::from_be_bytes([bytes[34], bytes[35]]);
                    ton_crc16(&bytes[..34]) == expected
                })
            }
        }
        "near" => {
            (2..=64).contains(&address.len())
                && address.bytes().all(|byte| {
                    byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"._-".contains(&byte)
                })
                && address.split(['.', '_', '-']).all(|part| !part.is_empty())
        }

        "tron" => bs58::decode(address).into_vec().is_ok_and(|bytes| {
            bytes.len() == 25
                && bytes[0] == 0x41
                && Sha256::digest(Sha256::digest(&bytes[..21]))[..4] == bytes[21..]
        }),
        evm if supported_wallet_network(evm) => {
            address.len() == 42
                && address.starts_with("0x")
                && address[2..].bytes().all(|byte| byte.is_ascii_hexdigit())
                && address[2..].bytes().any(|byte| byte != b'0')
        }
        _ => false,
    };
    if valid {
        Ok(())
    } else {
        Err(RouteExecutionError::InvalidAddress)
    }
}

fn ton_crc16(bytes: &[u8]) -> u16 {
    let mut crc = 0u16;
    for byte in bytes {
        crc ^= u16::from(*byte) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc
}

pub fn supports_otc_wallet_network(network: &str) -> bool {
    supported_wallet_network(network)
}

pub fn validate_otc_wallet_address(
    network: &str,
    address: &str,
) -> Result<(), RouteExecutionError> {
    validate_wallet_address(network, address)
}
