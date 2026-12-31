//! The direct contract owns the NEP-141 escrow. Its immutable companion
//! verifies and reserves executable NEAR Intents solver quotes.
use near_sdk::{
    env, json_types::U128, near, require, serde_json::json, store::LookupSet, AccountId,
    PanicOnDefault,
};

#[cfg(not(feature = "swap"))]
mod escrow;
#[path = "../../../../core/wallets/src/intents_asset.rs"]
mod intents_asset;
#[cfg(feature = "swap")]
mod quote;

#[cfg(all(not(feature = "swap"), feature = "testnet"))]
pub(crate) const INTENTS_ACCOUNT: &str = match option_env!("OTC_TESTNET_INTENTS") {
    Some(value) => value,
    None => "otc-intents.testnet",
};
#[cfg(all(not(feature = "swap"), not(feature = "testnet")))]
pub(crate) const INTENTS_ACCOUNT: &str = "intents.near";
#[cfg(all(not(feature = "swap"), feature = "testnet"))]
pub(crate) const WRAP_ACCOUNT: &str = "wrap.testnet";
#[cfg(all(not(feature = "swap"), not(feature = "testnet")))]
pub(crate) const WRAP_ACCOUNT: &str = "wrap.near";
#[cfg(all(feature = "swap", feature = "testnet"))]
pub(crate) const WRAP_ASSET: &str = "nep141:wrap.testnet";
#[cfg(all(feature = "swap", not(feature = "testnet")))]
pub(crate) const WRAP_ASSET: &str = "nep141:wrap.near";

fn token(network: &str, symbol: &str) -> &'static str {
    intents_asset::token(network, symbol).expect("unsupported asset")
}

/// The on-chain NEP-141 contract for a NEAR asset. The test build swaps only
/// the token account and leaves Intents asset IDs (used to verify signed
/// quotes) at their mainnet values.
#[cfg(not(feature = "swap"))]
fn near_token(symbol: &str) -> &'static str {
    #[cfg(feature = "testnet")]
    if symbol == "USDT" {
        return match option_env!("OTC_TESTNET_USDT") {
            Some(value) => value,
            None => "otc-usdt.testnet",
        };
    }
    token("near", symbol)
        .strip_prefix("nep141:")
        .expect("near asset")
}
fn now() -> u64 {
    env::block_timestamp() / 1_000_000_000
}

#[near(serializers=[json])]
pub struct Target {
    symbol: String,
    network: String,
    recipient: String,
    budget: U128,
    net: U128,
    refund: bool,
}

#[near(serializers=[json,borsh])]
#[derive(Clone)]
pub struct Route {
    account: AccountId,
    input: U128,
    expires: u64,
}

#[cfg(not(feature = "swap"))]
const ONE: u128 = 10u128.pow(24);
#[cfg(not(feature = "swap"))]
const LOT: u128 = ONE / 10;

fn liquid_near() -> u128 {
    env::account_balance()
        .as_yoctonear()
        .saturating_sub(u128::from(env::storage_usage()) * env::storage_byte_cost().as_yoctonear())
}

#[near(serializers=[json,borsh])]
#[derive(Clone, Copy)]
pub struct FuelPolicy {
    minimum: U128,
    target: U128,
    /// Millionths of a stablecoin per NEAR.
    max_price: U128,
}

impl FuelPolicy {
    fn check_balance(&self, amount: u128) {
        let balance = liquid_near();
        require!(balance < self.minimum.0 && amount <= self.target.0 - balance);
    }
}
