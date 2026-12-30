use super::{
    error::{invalid, Result},
    wallet,
};
use base64::Engine;
use tonlib_core::wallet::{
    mnemonic::KeyPair, ton_wallet::TonWallet, wallet_version::WalletVersion,
};
pub fn canonical_address(address: &str) -> Option<String> {
    if let Some((workchain, hash)) = address.split_once(':') {
        let workchain: i8 = workchain.parse().ok()?;
        if hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        return Some(format!("{workchain}:{}", hash.to_ascii_lowercase()));
    }
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let bytes = URL_SAFE_NO_PAD.decode(address).ok()?;
    if bytes.len() != 36 || !matches!(bytes[0], 0x11 | 0x51) {
        return None;
    }
    Some(format!("{}:{}", bytes[1] as i8, wallet::hex(&bytes[2..34])))
}

pub fn wallet(public_key: &[u8], secret_key: Vec<u8>) -> Result<TonWallet> {
    if public_key.len() != 32 {
        return Err(invalid("TON public key has the wrong length"));
    }
    TonWallet::new(
        WalletVersion::V4R2,
        KeyPair {
            public_key: public_key.to_vec(),
            secret_key,
        },
    )
    .map_err(|_| invalid("temporary wallet TON address could not be derived"))
}

pub fn address(public_key: &[u8]) -> Result<String> {
    let wallet = wallet(public_key, Vec::new())?;
    Ok(wallet.address.to_base64_url_flags(true, false))
}

pub fn public_key_matches_address(public_key: &[u8], expected: &str) -> Result<bool> {
    if public_key.len() != 32 {
        return Ok(false);
    }
    let versions = [
        WalletVersion::V1R1,
        WalletVersion::V1R2,
        WalletVersion::V1R3,
        WalletVersion::V2R1,
        WalletVersion::V2R2,
        WalletVersion::V3R1,
        WalletVersion::V3R2,
        WalletVersion::V4R1,
        WalletVersion::V4R2,
        WalletVersion::V5R1,
    ];
    for version in versions {
        let derived = TonWallet::new(
            version,
            KeyPair {
                public_key: public_key.to_vec(),
                secret_key: Vec::new(),
            },
        )
        .map_err(|_| invalid("TON wallet address could not be derived"))?;
        if canonical_address(&derived.address.to_base64_url_flags(true, false)).as_deref()
            == Some(expected)
        {
            return Ok(true);
        }
    }
    Ok(false)
}
