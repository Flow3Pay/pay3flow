use bech32::FromBase32;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::route_engine::{canonical_network_id, NearToken};

use super::Error;

#[derive(Debug, Serialize)]
pub struct ReceivingAsset {
    pub asset_id: String,
    pub network: String,
    pub symbol: String,
    pub decimals: u8,
    pub contract_address: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ValidateAddress {
    pub asset_id: String,
    pub address: String,
}

impl ReceivingAsset {
    pub(super) fn from_token(token: NearToken) -> Option<Self> {
        let network = canonical_network_id(&token.blockchain);
        if token.asset_id.is_empty() || token.symbol.ends_with("(DEPRECATED)") {
            return None;
        }
        address_format(&network)?;
        let asset = token.asset().ok()?;
        Some(Self {
            asset_id: token.asset_id,
            network,
            symbol: asset.symbol,
            decimals: token.decimals?,
            contract_address: token.contract_address.filter(|value| !value.is_empty()),
        })
    }

    pub(super) fn validate(&self, address: &str) -> Result<(), Error> {
        if address.len() <= 256 && valid_address(&self.network, address) {
            return Ok(());
        }
        Err(Error::Invalid(
            "Address does not match the receiving network or requires a memo or tag".into(),
        ))
    }
}

#[derive(Clone, Copy)]
enum AddressFormat {
    Otc,
    Hex(usize),
    Utxo(&'static [u8], Option<&'static str>),
    Bech32(&'static str, usize),
    Stellar,
    Xrpl,
    Zcash,
}

fn address_format(network: &str) -> Option<AddressFormat> {
    use AddressFormat::*;
    Some(match network {
        "bitcoin" => Utxo(&[0, 5], Some("bc")),
        "litecoin" => Utxo(&[48, 50, 5], Some("ltc")),
        "bitcoin-cash" => Utxo(&[0, 5], None),
        "dogecoin" => Utxo(&[30, 22], None),
        "dash" => Utxo(&[76, 16], None),
        "zcash" => Zcash,
        "stellar" => Stellar,
        "xrpl" => Xrpl,
        "cardano" => Bech32("addr", 0),
        "aleo" => Bech32("aleo", 32),
        "cosmos" | "cosmos-hub" => Bech32("cosmos", 20),
        "osmosis" => Bech32("osmo", 20),
        "injective" => Bech32("inj", 20),
        "abstract" | "adi" | "aurora" | "berachain" | "celo" | "cronos" | "fantom"
        | "hyperliquid" | "hyperevm" | "linea" | "mantle" | "monad" | "plasma" | "robinhood"
        | "scroll" | "sonic" | "unichain" | "world-chain" | "xlayer" | "zksync" => Hex(40),
        "starknet" => Hex(64),
        other if crate::route_execution::supports_otc_wallet_network(other) => Otc,
        _ => return None,
    })
}

fn base58check(address: &str, alphabet: &bs58::Alphabet) -> Option<Vec<u8>> {
    let mut decoded = bs58::decode(address)
        .with_alphabet(alphabet)
        .into_vec()
        .ok()?;
    let end = decoded.len().checked_sub(4)?;
    let checksum = Sha256::digest(Sha256::digest(&decoded[..end]));
    if decoded[end..] != checksum[..4] {
        return None;
    }
    decoded.truncate(end);
    Some(decoded)
}

fn valid_address(network: &str, address: &str) -> bool {
    use AddressFormat::*;
    if address.is_empty() || address.len() > 256 {
        return false;
    }
    match address_format(network) {
        Some(Otc) => crate::route_execution::validate_otc_wallet_address(network, address).is_ok(),
        Some(Hex(max)) => address.strip_prefix("0x").is_some_and(|body| {
            !body.is_empty() && body.len() <= max && (max > 40 || body.len() == max)
                && body.bytes().all(|byte| byte.is_ascii_hexdigit())
                && body.bytes().any(|byte| byte != b'0')
        }),
        Some(Utxo(versions, hrp)) => {
            base58check(address, bs58::Alphabet::BITCOIN)
                .is_some_and(|bytes| bytes.len() == 21 && versions.contains(&bytes[0]))
                || hrp.is_some_and(|hrp| valid_witness(address, hrp))
                || network == "bitcoin-cash" && valid_cashaddr(address)
        }
        Some(Bech32(expected, size)) => bech32::decode(address).is_ok_and(|(hrp, data, variant)| {
            hrp == expected && variant == bech32::Variant::Bech32
                && Vec::<u8>::from_base32(&data).is_ok_and(|bytes| {
                    if expected == "addr" {
                        matches!((bytes.first(), bytes.len()), (Some(header), 57) if matches!(header >> 4, 0..=3) && header & 15 == 1)
                            || matches!((bytes.first(), bytes.len()), (Some(header), 29) if matches!(header >> 4, 6..=7) && header & 15 == 1)
                    } else {
                        bytes.len() == size
                    }
                })
        }),
        Some(Stellar) => data_encoding::BASE32_NOPAD.decode(address.as_bytes()).is_ok_and(|bytes| {
            if bytes.len() != 35 || bytes[0] != 48 {
                return false;
            }
            let mut crc = 0u16;
            for byte in &bytes[..33] {
                crc ^= u16::from(*byte) << 8;
                for _ in 0..8 {
                    crc = (crc << 1) ^ if crc & 0x8000 != 0 { 0x1021 } else { 0 };
                }
            }
            crc.to_le_bytes() == bytes[33..]
        }),
        Some(Xrpl) => base58check(address, bs58::Alphabet::RIPPLE)
            .is_some_and(|bytes| bytes.len() == 21 && bytes[0] == 0),
        Some(Zcash) => base58check(address, bs58::Alphabet::BITCOIN)
            .is_some_and(|bytes| bytes.len() == 22 && matches!(bytes[..2], [0x1c, 0xb8 | 0xbd])),
        None => false,
    }
}

fn valid_witness(address: &str, expected_hrp: &str) -> bool {
    let Ok((hrp, data, variant)) = bech32::decode(address) else {
        return false;
    };
    let Some((version, data)) = data.split_first() else {
        return false;
    };
    let Ok(program) = Vec::<u8>::from_base32(data) else {
        return false;
    };
    hrp == expected_hrp
        && match version.to_u8() {
            0 => variant == bech32::Variant::Bech32 && matches!(program.len(), 20 | 32),
            1..=16 => variant == bech32::Variant::Bech32m && (2..=40).contains(&program.len()),
            _ => false,
        }
}

fn valid_cashaddr(address: &str) -> bool {
    const ALPHABET: &[u8] = b"qpzry9x8gf2tvdw0s3jn54khce6mua7l";
    const GENERATOR: [u64; 5] = [
        0x98f2bc8e61,
        0x79b76d99e2,
        0xf33e5fb3c4,
        0xae2eabe2a8,
        0x1e4f43e470,
    ];
    if address.bytes().any(|byte| byte.is_ascii_lowercase())
        && address.bytes().any(|byte| byte.is_ascii_uppercase())
    {
        return false;
    }
    let address = address.to_ascii_lowercase();
    let (prefix, payload) = address.split_once(':').unwrap_or(("bitcoincash", &address));
    if prefix != "bitcoincash" || payload.len() != 42 || !payload.starts_with(['q', 'p']) {
        return false;
    }
    let mut checksum = 1u64;
    let update = |checksum: &mut u64, value: u8| {
        let high = *checksum >> 35;
        *checksum = ((*checksum & 0x07ffffffff) << 5) ^ u64::from(value);
        for (index, generator) in GENERATOR.iter().enumerate() {
            if high >> index & 1 != 0 {
                *checksum ^= generator;
            }
        }
    };
    for value in prefix
        .bytes()
        .map(|byte| byte & 31)
        .chain(std::iter::once(0))
    {
        update(&mut checksum, value);
    }
    for byte in payload.bytes() {
        let Some(value) = ALPHABET.iter().position(|character| *character == byte) else {
            return false;
        };
        update(&mut checksum, value as u8);
    }
    checksum == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_receiving_addresses_for_the_selected_chain() {
        assert!(valid_address(
            "bitcoin",
            "1A1zP1eP5QGefi2DMPTfTL5SLmv7DivfNa"
        ));
        assert!(!valid_address(
            "litecoin",
            "1A1zP1eP5QGefi2DMPTfTL5SLmv7DivfNa"
        ));
        assert!(valid_address(
            "bitcoin-cash",
            "bitcoincash:qpm2qsznhks23z7629mms6s4cwef74vcwvy22gdx6a"
        ));
        assert!(!valid_address(
            "bitcoin-cash",
            "bitcoincash:qpm2qsznhks23z7629mms6s4cwef74vcwvy22gdx6q"
        ));
        assert!(valid_address("xrpl", "rHb9CJAWyB4rj91VRWn96DkukG4bwdtyTh"));
        assert!(!valid_address(
            "xrpl",
            "rHb9CJAWyB4rj91VRWn96DkukG4bwdtyTh:123"
        ));
        assert!(valid_address(
            "ethereum",
            "0x1111111111111111111111111111111111111111"
        ));
        assert!(!valid_address(
            "unknown",
            "0x1111111111111111111111111111111111111111"
        ));
    }
}
