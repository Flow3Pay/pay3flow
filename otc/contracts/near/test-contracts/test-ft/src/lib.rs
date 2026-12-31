//! Minimal NEP-141 token used only by the NEAR testnet OTC harness.
//! It deliberately omits storage accounting so the escrow's
//! `storage_deposit` + `ft_transfer` batch works without extra registration.
use near_sdk::{
    env,
    json_types::U128,
    near, require,
    serde_json::{self, json, Value},
    store::LookupMap,
    AccountId, Gas, NearToken, PanicOnDefault, Promise,
};

#[near(contract_state)]
#[derive(PanicOnDefault)]
pub struct TestFt {
    owner: AccountId,
    total_supply: u128,
    balances: LookupMap<AccountId, u128>,
}

fn one_yocto() -> NearToken {
    NearToken::from_yoctonear(1)
}

impl TestFt {
    fn credit(&mut self, account: &AccountId, amount: u128) {
        if amount == 0 {
            return;
        }
        let current = self.balances.get(account).copied().unwrap_or(0);
        self.balances.insert(account.clone(), current + amount);
        self.total_supply += amount;
    }

    fn debit(&mut self, account: &AccountId, amount: u128) {
        let current = self.balances.get(account).copied().unwrap_or(0);
        require!(current >= amount, "insufficient balance");
        self.balances.insert(account.clone(), current - amount);
        self.total_supply -= amount;
    }
}

#[near]
impl TestFt {
    #[init]
    pub fn new(owner_id: AccountId) -> Self {
        Self {
            owner: owner_id,
            total_supply: 0,
            balances: LookupMap::new(b"b"),
        }
    }

    #[payable]
    pub fn mint(&mut self, account_id: AccountId, amount: U128) {
        require!(env::predecessor_account_id() == self.owner, "only owner");
        self.credit(&account_id, amount.0);
    }

    pub fn ft_balance_of(&self, account_id: AccountId) -> U128 {
        U128(self.balances.get(&account_id).copied().unwrap_or(0))
    }

    pub fn ft_total_supply(&self) -> U128 {
        U128(self.total_supply)
    }

    pub fn ft_metadata(&self) -> Value {
        json!({
            "spec": "ft-1.0.0",
            "name": "Test Tether USD",
            "symbol": "USDT",
            "decimals": 6,
        })
    }

    #[payable]
    pub fn storage_deposit(
        &mut self,
        account_id: Option<AccountId>,
        registration_only: Option<bool>,
    ) -> Value {
        let _ = (account_id, registration_only);
        json!({"total": "0", "available": "0"})
    }

    pub fn storage_balance_of(&self, account_id: AccountId) -> Option<Value> {
        let _ = account_id;
        Some(json!({"total": "0", "available": "0"}))
    }

    #[payable]
    pub fn ft_transfer(&mut self, receiver_id: AccountId, amount: U128, memo: Option<String>) {
        let _ = memo;
        require!(env::attached_deposit() == one_yocto(), "requires 1 yoctoNEAR");
        let sender = env::predecessor_account_id();
        require!(sender != receiver_id, "self transfer");
        self.debit(&sender, amount.0);
        self.credit(&receiver_id, amount.0);
    }

    #[payable]
    pub fn ft_transfer_call(
        &mut self,
        receiver_id: AccountId,
        amount: U128,
        memo: Option<String>,
        msg: String,
    ) -> Promise {
        let _ = memo;
        require!(env::attached_deposit() == one_yocto(), "requires 1 yoctoNEAR");
        let sender = env::predecessor_account_id();
        require!(sender != receiver_id, "self transfer");
        self.debit(&sender, amount.0);
        self.credit(&receiver_id, amount.0);
        let on_transfer = serde_json::to_vec(&json!({
            "sender_id": sender,
            "amount": amount,
            "msg": msg,
        }))
        .unwrap();
        let resolve = serde_json::to_vec(&json!({
            "sender_id": sender,
            "receiver_id": receiver_id,
            "amount": amount,
        }))
        .unwrap();
        Promise::new(receiver_id)
            .function_call(
                "ft_on_transfer".to_owned(),
                on_transfer,
                NearToken::from_yoctonear(0),
                Gas::from_tgas(25),
            )
            .then(Promise::new(env::current_account_id()).function_call(
                "ft_resolve_transfer".to_owned(),
                resolve,
                NearToken::from_yoctonear(0),
                Gas::from_tgas(25),
            ))
    }

    #[private]
    pub fn ft_resolve_transfer(
        &mut self,
        sender_id: AccountId,
        receiver_id: AccountId,
        amount: U128,
    ) -> U128 {
        let unused = match env::promise_result_checked(0, 64) {
            Ok(value) => serde_json::from_slice::<U128>(&value)
                .map(|amount| amount.0)
                .unwrap_or(amount.0),
            Err(_) => amount.0,
        }
        .min(amount.0);
        if unused > 0 {
            let receiver_balance = self.balances.get(&receiver_id).copied().unwrap_or(0);
            let refund = unused.min(receiver_balance);
            if refund > 0 {
                self.balances
                    .insert(receiver_id.clone(), receiver_balance - refund);
                self.total_supply -= refund;
                self.credit(&sender_id, refund);
            }
        }
        U128(unused)
    }
}
