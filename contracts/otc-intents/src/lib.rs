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
