//! Minimal NEAR Intents mock for the testnet OTC harness.
//!
//! It holds NEP-141 tokens on its own account (like `intents.near`), tracks
//! per-owner balances and exposes `ft_withdraw`. The withdrawal calls the
//! token with `ft_transfer_call`, so the token reports this mock's account
//! as `sender_id` to the OTC escrow's `ft_on_transfer`.
use near_sdk::{
    env,
    json_types::U128,
    near, require,
    serde_json::{self, json},
    store::LookupMap,
    AccountId, Gas, NearToken, PanicOnDefault, Promise,
};

#[near(contract_state)]
#[derive(PanicOnDefault)]
pub struct MockIntents {
    balances: LookupMap<String, u128>,
}

fn balance_key(account: &AccountId, token: &AccountId) -> String {
    format!("{account}|{token}")
}

fn token_account(token: &str) -> AccountId {
    token
        .strip_prefix("nep141:")
        .unwrap_or(token)
        .parse()
        .expect("invalid token account")
}

impl MockIntents {
    fn credit(&mut self, account: &AccountId, token: &AccountId, amount: u128) {
        let key = balance_key(account, token);
        let current = self.balances.get(&key).copied().unwrap_or(0);
        self.balances.insert(key, current + amount);
    }
}

#[near]
impl MockIntents {
    #[init]
    pub fn new() -> Self {
        Self {
            balances: LookupMap::new(b"b"),
        }
    }

    #[payable]
    pub fn ft_on_transfer(&mut self, sender_id: AccountId, amount: U128, msg: String) -> U128 {
        let _ = msg;
        let token = env::predecessor_account_id();
        self.credit(&sender_id, &token, amount.0);
        U128(0)
    }

    pub fn mt_balance_of(&self, account_id: AccountId, token_id: String) -> U128 {
        let token = token_account(&token_id);
        U128(
            self.balances
                .get(&balance_key(&account_id, &token))
                .copied()
                .unwrap_or(0),
        )
    }

    #[payable]
    pub fn ft_withdraw(
        &mut self,
        token: String,
        receiver_id: AccountId,
        amount: U128,
        msg: Option<String>,
    ) -> Promise {
        require!(
            env::attached_deposit() >= NearToken::from_yoctonear(1),
            "requires 1 yoctoNEAR"
        );
        let owner = env::predecessor_account_id();
        let token = token_account(&token);
        let key = balance_key(&owner, &token);
        let current = self.balances.get(&key).copied().unwrap_or(0);
        require!(amount.0 > 0 && current >= amount.0, "insufficient balance");
        self.balances.insert(key, current - amount.0);
        let callback_args = serde_json::to_vec(&json!({
            "owner": owner,
            "token": token,
            "amount": amount,
        }))
        .unwrap();
        Promise::new(token)
            .function_call(
                "ft_transfer_call".to_owned(),
                serde_json::to_vec(&json!({
                    "receiver_id": receiver_id,
                    "amount": amount,
                    "msg": msg.unwrap_or_default(),
                }))
                .unwrap(),
                NearToken::from_yoctonear(1),
                Gas::from_tgas(80),
            )
            .then(Promise::new(env::current_account_id()).function_call(
                "withdraw_callback".to_owned(),
                callback_args,
                NearToken::from_yoctonear(0),
                Gas::from_tgas(25),
            ))
    }

    #[private]
    pub fn withdraw_callback(&mut self, owner: AccountId, token: AccountId, amount: U128) {
        let unused = match env::promise_result_checked(0, 128) {
            Ok(value) => serde_json::from_slice::<U128>(&value)
                .map(|amount| amount.0)
                .unwrap_or(0),
            Err(_) => amount.0,
        };
        if unused > 0 {
            self.credit(&owner, &token, unused);
        }
    }
}
