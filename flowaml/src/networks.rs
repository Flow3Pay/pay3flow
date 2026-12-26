use sha2::{Digest, Sha256};

pub const NETWORKS: &[&str] = &[
    "ethereum",
    "optimism",
    "bnb-smart-chain",
    "gnosis",
    "polygon-pos",
    "avalanche-c",
    "arbitrum-one",
    "base",
    "sei",
    "linea",
    "plasma",
    "ink",
    "ton",
    "near",
    "everscale",
    "solana",
    "tron",
    "sui",
    "aptos",
];

pub const EVM_NETWORKS: &[&str] = &[
    "ethereum",
    "optimism",
    "bnb-smart-chain",
    "gnosis",
    "polygon-pos",
    "avalanche-c",
    "arbitrum-one",
    "base",
    "sei",
    "linea",
    "plasma",
    "ink",
];

pub fn canonical_network(value: &str) -> Option<String> {
    let raw = value.trim().to_ascii_lowercase();
    let network = match raw.as_str() {
        "eth" | "erc20" | "ethereum" => "ethereum",
        "op" | "optimism" => "optimism",
        "bsc" | "bnb" | "bep20" | "bnb-smart-chain" => "bnb-smart-chain",
        "gnosis" | "xdai" => "gnosis",
        "polygon" | "matic" | "pol" | "polygon-pos" => "polygon-pos",
        "avax" | "avalanche" | "avalanche-c" => "avalanche-c",
        "arb" | "arbitrum" | "arbitrum-one" => "arbitrum-one",
        "base" => "base",
        "sei" => "sei",
        "linea" => "linea",
        "plasma" => "plasma",
        "ink" => "ink",
        "ton" => "ton",
        "near" => "near",
        "ever" | "everscale" => "everscale",
        "sol" | "solana" => "solana",
        "trx" | "trc20" | "tron" => "tron",
        "sui" => "sui",
        "aptos" | "apt" => "aptos",
        _ => return None,
    };
    Some(network.to_string())
}

pub fn is_supported_network(network: &str) -> bool {
    NETWORKS.contains(&network)
}

pub fn canonical_address(network: &str, value: &str) -> Result<String, String> {
    let value = value.trim();
    if value.is_empty() {
        return Err("address is required".into());
    }
    if EVM_NETWORKS.contains(&network) {
        if value.len() != 42 || !value.starts_with("0x") {
            return Err("EVM address must be 0x followed by 40 hex characters".into());
        }
        if !value[2..].bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("EVM address contains non-hex characters".into());
        }
        return Ok(value.to_ascii_lowercase());
    }
    match network {
        "everscale" => {
            let (workchain, hash) = value
                .split_once(':')
                .ok_or_else(|| "Everscale address must use workchain:hash format".to_string())?;
            if !matches!(workchain, "0" | "-1") {
                return Err("unsupported Everscale workchain".into());
            }
            if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err("Everscale address hash must be 64 hex characters".into());
            }
            Ok(format!("{workchain}:{}", hash.to_ascii_lowercase()))
        }
        "ton" => canonical_ton(value),
        "near" => {
            let value = value.to_ascii_lowercase();
            if !(2..=64).contains(&value.len()) {
                return Err("NEAR account must be 2 to 64 characters".into());
            }
            if !value.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'_')
            }) {
                return Err("NEAR account contains unsupported characters".into());
            }
            if value.split(['.', '_', '-']).any(str::is_empty) {
                return Err("NEAR account has an empty segment".into());
            }
            Ok(value)
        }
        "solana" => {
            let bytes = bs58::decode(value)
                .into_vec()
                .map_err(|_| "invalid Solana base58 address".to_string())?;
            if bytes.len() != 32 {
                return Err("Solana address must decode to 32 bytes".into());
            }
            Ok(value.to_string())
        }
        "tron" => {
            let bytes = bs58::decode(value)
                .into_vec()
                .map_err(|_| "invalid TRON base58 address".to_string())?;
            if bytes.len() != 25 || bytes[0] != 0x41 {
                return Err("TRON address must be a 25-byte 0x41 payload".into());
            }
            let checksum = Sha256::digest(Sha256::digest(&bytes[..21]));
            if checksum[..4] != bytes[21..] {
                return Err("TRON address checksum mismatch".into());
            }
            Ok(value.to_string())
        }
        "sui" | "aptos" => {
            let raw = value
                .strip_prefix("0x")
                .or_else(|| value.strip_prefix("0X"))
                .unwrap_or(value);
            if raw.is_empty() || raw.len() > 64 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(format!("{network} address must be up to 64 hex characters"));
            }
            Ok(format!("0x{:0>64}", raw.to_ascii_lowercase()))
        }
        other => Err(format!("unsupported network {other:?}")),
    }
}

pub fn canonicalize_any(value: &str) -> Result<String, String> {
    let value = value.trim();
    if value.is_empty() {
        return Err("address is required".into());
    }
    if value.len() == 42 && value.starts_with("0x") {
        return canonical_address("ethereum", value);
    }
    if value.starts_with('T') {
        if let Ok(address) = canonical_address("tron", value) {
            return Ok(address);
        }
    }
    if value.contains(':') && !value.starts_with("0x") {
        if let Ok(address) = canonical_address("everscale", value) {
            return Ok(address);
        }
    }
    if value.contains(':') {
        return canonical_address("ton", value);
    }
    if let Ok(address) = canonical_address("solana", value) {
        return Ok(address);
    }
    if let Ok(address) = canonical_address("near", value) {
        return Ok(address);
    }
    canonical_address("ton", value).or_else(|_| canonical_address("sui", value))
}

fn canonical_ton(value: &str) -> Result<String, String> {
    if let Some((workchain, hash)) = value.split_once(':') {
        if !matches!(workchain, "0" | "-1") {
            return Err("unsupported TON workchain".into());
        }
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("TON raw address hash must be 64 hex characters".into());
        }
        return Ok(format!("{workchain}:{}", hash.to_ascii_lowercase()));
    }
    // Friendly form is 36 bytes in URL-safe base64 without padding: tag, workchain, 32-byte hash, CRC16.
    let mut decoded = value.as_bytes().to_vec();
    // Normalise standard base64 to URL-safe alphabet before decoding.
    for byte in &mut decoded {
        if *byte == b'+' {
            *byte = b'-';
        } else if *byte == b'/' {
            *byte = b'_';
        }
    }
    let raw = String::from_utf8(decoded).map_err(|_| "invalid TON address".to_string())?;
    let bytes =
        base64_url_nopad_decode(&raw).ok_or_else(|| "invalid TON friendly address".to_string())?;
    if bytes.len() != 36 || !matches!(bytes[0], 0x11 | 0x51) {
        return Err("TON friendly address has an unsupported tag".into());
    }
    let checksum = ton_crc16(&bytes[..34]);
    if checksum != u16::from_be_bytes([bytes[34], bytes[35]]) {
        return Err("TON friendly address checksum mismatch".into());
    }
    let workchain = if bytes[1] == 0xff {
        -1i8
    } else {
        bytes[1] as i8
    };
    if !matches!(workchain, 0 | -1) {
        return Err("unsupported TON workchain".into());
    }
    Ok(format!("{workchain}:{}", hex(&bytes[2..34])))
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

fn base64_url_nopad_decode(value: &str) -> Option<Vec<u8>> {
    if value.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(value.len() * 3 / 4);
    let mut buffer: u32 = 0;
    let mut bits = 0u32;
    for byte in value.bytes() {
        let sextet = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return None,
        };
        buffer = (buffer << 6) | u32::from(sextet);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    if buffer != 0 {
        return None;
    }
    Some(out)
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

pub fn is_zero_or_burn_address(network: &str, address: &str) -> bool {
    match network {
        "solana" => address.chars().all(|c| c == '1'),
        "tron" => address == "T9yD14Nj9j7xAB4dbGeiX9h8unkKHxuWwb",
        "sui" | "aptos" => address
            .strip_prefix("0x")
            .is_some_and(|hex| hex.bytes().all(|b| b == b'0')),
        "ton" | "everscale" => address
            .split_once(':')
            .is_some_and(|(_, hash)| hash.bytes().all(|b| b == b'0')),
        _ => address
            .strip_prefix("0x")
            .is_some_and(|hex| hex.len() == 40 && hex.bytes().all(|b| b == b'0')),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_network_aliases_resolve() {
        assert_eq!(canonical_network("ETH").as_deref(), Some("ethereum"));
        assert_eq!(canonical_network("bsc").as_deref(), Some("bnb-smart-chain"));
        assert_eq!(canonical_network("EVER").as_deref(), Some("everscale"));
        assert_eq!(canonical_network("trc20").as_deref(), Some("tron"));
        assert_eq!(canonical_network("unknown"), None);
        for network in NETWORKS {
            assert_eq!(canonical_network(network).as_deref(), Some(*network));
        }
    }

    #[test]
    fn validates_all_supported_networks() {
        assert_eq!(
            canonical_address("ethereum", &format!("0x{}", "AB".repeat(20))).unwrap(),
            format!("0x{}", "ab".repeat(20))
        );
        assert_eq!(
            canonical_address("everscale", &format!("0:{}", "AB".repeat(32))).unwrap(),
            format!("0:{}", "ab".repeat(32))
        );
        assert_eq!(
            canonical_address("ton", &format!("-1:{}", "AB".repeat(32))).unwrap(),
            format!("-1:{}", "ab".repeat(32))
        );
        assert_eq!(
            canonical_address("near", "Alice.Near").unwrap(),
            "alice.near"
        );
        let sol = bs58::encode([7u8; 32]).into_string();
        assert_eq!(canonical_address("solana", &sol).unwrap(), sol);
        let sui = format!("0x{}", "ab".repeat(32));
        assert_eq!(
            canonical_address("sui", &sui.to_ascii_uppercase().replacen("0X", "0x", 1)).unwrap(),
            sui
        );
        assert_eq!(
            canonical_address("aptos", "0x1").unwrap(),
            format!("0x{:0>64}", "1")
        );
    }

    #[test]
    fn rejects_invalid_addresses() {
        assert!(canonical_address("ethereum", "0x123").is_err());
        assert!(canonical_address("everscale", &format!("0:{}", "g".repeat(64))).is_err());
        assert!(canonical_address("solana", "not-a-wallet").is_err());
        assert!(canonical_address("sui", "0xzz").is_err());
        assert!(canonical_address("unknown", "0x1").is_err());
    }

    #[test]
    fn ton_friendly_address_roundtrips() {
        let mut payload = vec![0x11, 0];
        payload.extend([0xab; 32]);
        let mut crc = 0u16;
        for byte in &payload {
            crc ^= u16::from(*byte) << 8;
            for _ in 0..8 {
                crc = if crc & 0x8000 != 0 {
                    (crc << 1) ^ 0x1021
                } else {
                    crc << 1
                };
            }
        }
        payload.extend(crc.to_be_bytes());
        let friendly = base64_url_nopad_encode(&payload);
        assert_eq!(
            canonical_address("ton", &friendly).unwrap(),
            format!("0:{}", "ab".repeat(32))
        );
    }

    fn base64_url_nopad_encode(bytes: &[u8]) -> String {
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut out = String::new();
        let mut buffer: u32 = 0;
        let mut bits = 0u32;
        for byte in bytes {
            buffer = (buffer << 8) | u32::from(*byte);
            bits += 8;
            while bits >= 6 {
                bits -= 6;
                out.push(ALPHABET[((buffer >> bits) & 63) as usize] as char);
            }
        }
        if bits > 0 {
            out.push(ALPHABET[((buffer << (6 - bits)) & 63) as usize] as char);
        }
        out
    }

    #[test]
    fn detects_zero_and_burn_addresses() {
        assert!(is_zero_or_burn_address(
            "ethereum",
            &format!("0x{}", "0".repeat(40))
        ));
        assert!(is_zero_or_burn_address(
            "sui",
            &format!("0x{}", "0".repeat(64))
        ));
        assert!(is_zero_or_burn_address(
            "solana",
            "11111111111111111111111111111111"
        ));
        assert!(!is_zero_or_burn_address(
            "ethereum",
            &format!("0x{}", "1".repeat(40))
        ));
    }
}
