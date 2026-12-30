//! The direct contract owns the NEP-141 escrow. Its immutable companion
//! verifies and reserves executable NEAR Intents solver quotes.
use near_sdk::{
    env, json_types::U128, near, require, serde_json::json, store::LookupSet, AccountId,
    PanicOnDefault,
};

#[cfg(not(feature = "swap"))]
mod escrow;
#[path = "../../../core/wallets/src/intents_asset.rs"]
mod intents_asset;
#[cfg(feature = "swap")]
mod quote;

fn token(network: &str, symbol: &str) -> &'static str {
    intents_asset::token(network, symbol).expect("unsupported asset")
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
