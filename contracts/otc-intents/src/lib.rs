//! Build twice, once per immutable route. The application has no contract role.
//! External receipts require matching transactions from two separate devices.
use near_sdk::{
    env,
    json_types::U128,
    near, require,
    serde_json::json,
    store::{LookupMap, LookupSet},
    AccountId, Gas, NearToken, PanicOnDefault, Promise,
};

#[path = "../../../core/wallets/src/intents_asset.rs"]
mod intents_asset;

fn token(network: &str, symbol: &str) -> &'static str {
    intents_asset::token(network, symbol).expect("unsupported asset")
}

const SWAP: bool = cfg!(feature = "swap");
const LEDGER: &str = "intents.near";

#[near(serializers = [json, borsh])]
#[derive(Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Mirror {
    wallet: String,
    deposit: String,
    payer: String,
    payee: String,
    network: String,
    net: U128,
    ever: U128,
    /// Includes only the outbound bridge reserve, in destination units.
    output: U128,
}

#[near(serializers = [json, borsh])]
#[derive(Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Terms {
    network: String,
    symbol: String,
    deposit: String,
    payer: String,
    ever_payee: String,
    net: U128,
    ever: U128,
    /// Input on the ledger, excluding the service fee.
    budget: U128,
    /// No mirror means a cancelled or expired deposit, repay only its sender.
    mirror: Option<Mirror>,
}

fn address(network: &str, value: &str) -> bool {
    match network {
        "near" => value.parse::<AccountId>().is_ok(),
        "solana" => near_sdk::bs58::decode(value)
            .into_vec()
            .is_ok_and(|v| v.len() == 32),
        "ethereum" | "everscale" => {
            let (prefix, size) = if network == "ethereum" {
                ("0x", 40)
            } else {
                ("0:", 64)
            };
            value.strip_prefix(prefix).is_some_and(|hex| {
                hex.len() == size
                    && hex
                        .bytes()
                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            })
        }
        _ => false,
    }
}

fn reference(value: &str) -> bool {
    (1..=128).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_alphanumeric())
}

impl Terms {
    fn fee(&self) -> u128 {
        (self.net.0 * 3).div_ceil(100)
    }

    fn locked(&self) -> u128 {
        self.budget.0 + self.fee()
    }

    fn asset(&self) -> &'static str {
        token(&self.network, &self.symbol)
    }

    fn validate(&self, id: &str) {
        self.asset();
        require!(address(&self.network, id) && address(&self.network, &self.payer));
        require!(id != self.payer && reference(&self.deposit));
        require!((1..=1_000_000_000_000).contains(&self.net.0) && self.ever.0 > 0);
        require!((self.net.0..=u64::MAX as u128).contains(&self.budget.0));
        if let Some(s) = &self.mirror {
            require!(s.net == self.net && s.ever == self.ever && s.output.0 >= s.net.0);
            require!(address("everscale", &s.wallet) && address("everscale", &s.payer));
            require!(address("everscale", &self.ever_payee) && s.payer != self.ever_payee);
            require!(reference(&s.deposit) && address(&s.network, &s.payee));
            require!((token(&s.network, &self.symbol) != self.asset()) == SWAP);
            require!(SWAP || (s.payee != self.payer && self.budget == s.output));
            require!(s.network != "near" || s.output == s.net);
        }
    }

    fn withdrawal(&self, refund: bool) -> (&'static str, u128, near_sdk::serde_json::Value) {
        let (network, recipient, amount) = if refund {
            (&self.network, &self.payer, self.locked())
        } else {
            let s = self.mirror.as_ref().unwrap();
            (&s.network, &s.payee, s.output.0)
        };
        let asset = token(network, &self.symbol);
        let contract = asset.strip_prefix("nep141:").unwrap();
        // The PoA token burns on transfer to itself with this exact memo.
        let (receiver, memo) = if network == "near" {
            (recipient.as_str(), None)
        } else {
            (contract, Some(format!("WITHDRAW_TO:{recipient}")))
        };
        (
            asset,
            amount,
            json!({"token":contract,"receiver_id":receiver,"amount":U128(amount),"memo":memo,"msg":null}),
        )
    }
}

#[near(serializers = [json, borsh])]
#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Checking,
    Unconfirmed,
    AwaitingFill,
    SolverDue,
    PayingSolver,
    Matched,
    PayoutDue,
    Paying,
    RefundDue,
    Refunding,
    Bridging,
    Returning,
    FeeDue,
    PayingFee,
    Settled,
    Refunded,
}

#[near(serializers = [json, borsh])]
pub struct Order {
    terms: Terms,
    phase: Phase,
    matched_at: Option<u64>,
    solver: Option<AccountId>,
    ever_reference: Option<String>,
    delivery: Option<String>,
}

#[near(contract_state)]
#[derive(PanicOnDefault)]
pub struct Vault {
    devices: [AccountId; 2],
    fee_recipient: AccountId,
    votes: LookupMap<String, (AccountId, Vec<u8>)>,
    orders: LookupMap<String, Order>,
    used: LookupSet<String>,
    reserved: LookupMap<String, u128>,
    debits: u64,
}

#[near]
impl Vault {
    #[init]
    #[private]
    pub fn new(devices: [AccountId; 2], fee_recipient: AccountId) -> Self {
        require!(devices[0] != devices[1] && !devices.contains(&fee_recipient));
        for account in devices.iter().chain([&fee_recipient]) {
            require!(account != &env::current_account_id() && account.as_str() != LEDGER);
        }
        Self {
            devices,
            fee_recipient,
            votes: LookupMap::new(b"v"),
            orders: LookupMap::new(b"o"),
            used: LookupSet::new(b"u"),
            reserved: LookupMap::new(b"r"),
            debits: 0,
        }
    }

    pub fn revoke(&mut self, id: String) {
        require!(self.votes.get(&id).unwrap().0 == env::predecessor_account_id());
        self.votes.remove(&id);
    }

    pub fn config(&self) -> near_sdk::serde_json::Value {
        json!({"devices":self.devices,"fee_recipient":self.fee_recipient,"version":2,"swap":SWAP})
    }

    pub fn order(&self, id: String) -> Option<&Order> {
        self.orders.get(&id)
    }

    /// Approve only after checking both deposits and the parties' original
    /// instructions independently. The ledger balance alone identifies no payer.
    pub fn lock(&mut self, id: String, terms: Terms) -> Option<Promise> {
        require!(!self.orders.contains_key(&id));
        terms.validate(&id);
        if !self.approved(&id, json!(["lock", terms])) {
            return None;
        }
        require!(self
            .used
            .insert(format!("deposit:{}:{}", terms.network, terms.deposit)));
        if let Some(s) = &terms.mirror {
            require!(self.used.insert(format!("wallet:{}", s.wallet)));
            require!(self.used.insert(format!("ever:{}", s.deposit)));
        }
        self.orders.insert(
            id.clone(),
            Order {
                terms,
                phase: Phase::Unconfirmed,
                matched_at: None,
                solver: None,
                ever_reference: None,
                delivery: None,
            },
        );
        Some(self.progress(id))
    }

    #[private]
    pub fn checked(
        &mut self,
        id: String,
        debits: u64,
        #[callback_result] balance: Result<U128, near_sdk::PromiseError>,
    ) -> Option<Promise> {
        let order = self.orders.get_mut(&id).unwrap();
        require!(order.phase == Phase::Checking);
        let t = &order.terms;
        let reserved = self.reserved.entry(t.asset().into()).or_insert(0);
        // A completed debit after a balance snapshot can make that snapshot stale.
        if debits != self.debits || balance.map_or(true, |b| b.0 < *reserved + t.locked()) {
            order.phase = Phase::Unconfirmed;
            return None;
        }
        *reserved += t.locked();
        if t.mirror.is_none() {
            order.phase = Phase::RefundDue;
            return Some(self.progress(id));
        }
        if SWAP {
            order.phase = Phase::AwaitingFill;
        } else {
            order.matched();
        }
        None
    }

    /// A fill and cancellation are mutually exclusive on the ledger.
    #[cfg(feature = "swap")]
    pub fn cancel_unfilled(&mut self, id: String) -> Option<Promise> {
        require!(self.orders.get(&id).unwrap().phase == Phase::AwaitingFill);
        if !self.approved(&id, json!(["cancel_unfilled"])) {
            return None;
        }
        self.orders.get_mut(&id).unwrap().phase = Phase::RefundDue;
        Some(self.progress(id))
    }

    /// A taker buys the locked input by *delivering* the entire required output.
    /// Only the Intents ledger can call this receiver. Invalid fills revert
    /// and the ledger's transfer resolver refunds the taker.
    #[cfg(feature = "swap")]
    pub fn mt_on_transfer(
        &mut self,
        sender_id: AccountId,
        previous_owner_ids: Vec<AccountId>,
        token_ids: Vec<String>,
        amounts: Vec<U128>,
        msg: String,
    ) -> Vec<U128> {
        require!(env::predecessor_account_id().as_str() == LEDGER);
        require!(
            previous_owner_ids == [sender_id.clone()] && sender_id != env::current_account_id()
        );
        let order = self.orders.get_mut(&msg).unwrap();
        require!(order.phase == Phase::AwaitingFill);
        let s = order.terms.mirror.as_ref().unwrap();
        let asset = token(&s.network, &order.terms.symbol);
        require!(token_ids == [asset] && amounts == [s.output]);
        *self.reserved.entry(asset.into()).or_insert(0) += s.output.0;
        self.votes.remove(&msg); // Discard a pending cancellation.
        order.solver = Some(sender_id);
        order.phase = Phase::SolverDue;
        self.progress(msg).detach();
        vec![U128(0)]
    }

    /// Both devices must see the same finalized, fresh EVER receipt.
    pub fn release(&mut self, id: String, receipt: String, paid_at: u64) -> Option<Promise> {
        let order = self.orders.get(&id).unwrap();
        require!(order.phase == Phase::Matched && reference(&receipt));
        require!(paid_at >= order.matched_at.unwrap() && paid_at <= now());
        if !self.approved(&id, json!(["release", receipt, paid_at])) {
            return None;
        }
        require!(self.used.insert(format!("ever:{receipt}")));
        let order = self.orders.get_mut(&id).unwrap();
        order.ever_reference = Some(receipt);
        order.phase = Phase::PayoutDue;
        Some(self.progress(id))
    }

    /// A burn is not evidence of a successful Ethereum or Solana payout.
    pub fn delivered(&mut self, id: String, receipt: String) -> Option<Promise> {
        let phase = self.orders.get(&id).unwrap().phase;
        require!(matches!(phase, Phase::Bridging | Phase::Returning) && reference(&receipt));
        if !self.approved(&id, json!(["delivered", receipt])) {
            return None;
        }
        require!(self.used.insert(format!("delivery:{receipt}")));
        let order = self.orders.get_mut(&id).unwrap();
        order.delivery = Some(receipt);
        if phase == Phase::Returning {
            order.phase = Phase::Refunded;
            return None;
        }
        order.phase = Phase::FeeDue;
        Some(self.progress(id))
    }

    /// Anyone can pay gas to retry a proven outstanding obligation. The caller
    /// can't choose a token, amount, receiver, memo or method.
    pub fn progress(&mut self, id: String) -> Promise {
        use Phase::*;
        let order = self.orders.get_mut(&id).unwrap();
        let t = &order.terms;
        let callback = Self::ext(env::current_account_id());
        match order.phase {
            Unconfirmed => {
                order.phase = Checking;
                let args = json!({"account_id":env::current_account_id(),"token_id":t.asset()});
                ledger("mt_balance_of", args, 0, 12).then(
                    callback
                        .with_static_gas(Gas::from_tgas(215))
                        .checked(id, self.debits),
                )
            }
            FeeDue | SolverDue => {
                let (receiver, amount) = if order.phase == FeeDue {
                    order.phase = PayingFee;
                    (&self.fee_recipient, t.fee())
                } else {
                    order.phase = PayingSolver;
                    (order.solver.as_ref().unwrap(), t.budget.0)
                };
                let args = json!({"receiver_id":receiver,"token_id":t.asset(),"amount":U128(amount),"memo":id});
                ledger("mt_transfer", args, 1, 40)
                    .then(callback.with_static_gas(Gas::from_tgas(20)).transferred(id))
            }
            PayoutDue | RefundDue => {
                let refund = order.phase == RefundDue;
                order.phase = if refund { Refunding } else { Paying };
                ledger("ft_withdraw", t.withdrawal(refund).2, 1, 70)
                    .then(callback.with_static_gas(Gas::from_tgas(95)).withdrawn(id))
            }
            _ => panic!("no pending obligation"),
        }
    }

    #[private]
    pub fn transferred(
        &mut self,
        id: String,
        #[callback_result] result: Result<(), near_sdk::PromiseError>,
    ) {
        let order = self.orders.get_mut(&id).unwrap();
        let fee = order.phase == Phase::PayingFee;
        require!(fee || order.phase == Phase::PayingSolver);
        if result.is_err() {
            order.phase = if fee { Phase::FeeDue } else { Phase::SolverDue };
            return;
        }
        let asset = order.terms.asset();
        let amount = if fee {
            order.phase = Phase::Settled;
            order.terms.fee()
        } else {
            order.matched();
            order.terms.budget.0
        };
        self.debit(asset, amount);
    }

    #[private]
    pub fn withdrawn(
        &mut self,
        id: String,
        #[callback_result] used: Result<U128, near_sdk::PromiseError>,
    ) -> Option<Promise> {
        use Phase::*;
        let order = self.orders.get_mut(&id).unwrap();
        let refund = order.phase == Refunding;
        require!(refund || order.phase == Paying);
        let (asset, amount, args) = order.terms.withdrawal(refund);
        // Only an explicit zero means Intents restored the entire amount.
        // A missing or partial result must never authorize a second payment.
        let used = used.expect("ambiguous withdrawal").0;
        if used == 0 {
            order.phase = if refund { RefundDue } else { PayoutDue };
            return None;
        }
        require!(used == amount);
        order.phase = match (refund, args["memo"].is_null()) {
            (true, true) => Refunded,
            (true, false) => Returning,
            (false, true) => FeeDue,
            (false, false) => Bridging,
        };
        let fee = order.phase == FeeDue;
        self.debit(asset, amount);
        fee.then(|| self.progress(id))
    }
}

fn now() -> u64 {
    env::block_timestamp() / 1_000_000_000
}

impl Order {
    fn matched(&mut self) {
        self.phase = Phase::Matched;
        self.matched_at = Some(now());
    }
}

fn ledger(
    method: &'static str,
    args: near_sdk::serde_json::Value,
    yocto: u128,
    gas: u64,
) -> Promise {
    Promise::new(LEDGER.parse().unwrap()).function_call(
        method,
        args.to_string().into_bytes(),
        NearToken::from_yoctonear(yocto),
        Gas::from_tgas(gas),
    )
}

impl Vault {
    fn approved(&mut self, id: &str, action: near_sdk::serde_json::Value) -> bool {
        let device = env::predecessor_account_id();
        require!(self.devices.contains(&device));
        let hash = env::sha256(action.to_string().as_bytes());
        let id = id.to_owned();
        if let Some((other, expected)) = self.votes.get(&id) {
            require!(other != &device && expected == &hash);
            self.votes.remove(&id);
            true
        } else {
            self.votes.insert(id, (device, hash));
            false
        }
    }

    fn debit(&mut self, asset: &str, amount: u128) {
        *self.reserved.get_mut(asset).unwrap() -= amount;
        self.debits += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn terms() -> Terms {
        Terms {
            network: "near".into(),
            symbol: "USDT".into(),
            deposit: "deposit".into(),
            payer: "alice.near".into(),
            ever_payee: format!("0:{}", "a".repeat(64)),
            net: U128(5_000_000),
            ever: U128(1_000_000_000),
            budget: U128(5_000_000),
            mirror: Some(Mirror {
                wallet: format!("0:{}", "b".repeat(64)),
                deposit: "sale".into(),
                payer: format!("0:{}", "c".repeat(64)),
                payee: "bob.near".into(),
                network: "near".into(),
                net: U128(5_000_000),
                ever: U128(1_000_000_000),
                output: U128(5_000_000),
            }),
        }
    }

    #[test]
    fn fee_uses_any_net_excluding_costs() {
        for (net, fee) in [
            (1, 1),
            (10_000, 300),
            (5_000_000, 150_000),
            (11_889_000, 356_670),
            (100_000_001, 3_000_001),
            (1_000_000_000_000, 30_000_000_000),
        ] {
            let mut t = terms();
            t.net = U128(net);
            t.budget = U128(net + 22);
            assert_eq!(t.fee(), fee);
            assert_eq!(t.locked(), net + 22 + fee);
        }
    }

    #[test]
    fn direct_only_refunds_the_payer_with_fee() {
        let t = terms();
        let (_, amount, args) = t.withdrawal(true);
        assert_eq!(amount, 5_150_000);
        assert_eq!(args["receiver_id"], "alice.near");
        assert_eq!(args["memo"], json!(null));
        let (_, amount, args) = t.withdrawal(false);
        assert_eq!(amount, 5_000_000);
        assert_eq!(args["receiver_id"], "bob.near");
    }

    #[test]
    fn bridge_memo_is_derived_from_destination() {
        for (network, recipient) in [
            ("ethereum", format!("0x{}", "a".repeat(40))),
            ("solana", near_sdk::bs58::encode([1; 32]).into_string()),
        ] {
            let mut t = terms();
            let s = t.mirror.as_mut().unwrap();
            s.network = network.into();
            s.payee = recipient.clone();
            s.output = U128(5_010_000);
            let (asset, amount, args) = t.withdrawal(false);
            assert_eq!(asset, token(network, "USDT"));
            assert_eq!(args["receiver_id"], args["token"]);
            assert_eq!(args["memo"], format!("WITHDRAW_TO:{recipient}"));
            assert_eq!(amount, 5_010_000);
        }
    }

    #[test]
    fn refuses_mismatched_mirror_or_mode() {
        let mut t = terms();
        let validate = |t: &Terms| std::panic::catch_unwind(|| t.validate("bid.near")).is_ok();
        assert_eq!(validate(&t), !SWAP);
        t.mirror.as_mut().unwrap().network = "ethereum".into();
        t.mirror.as_mut().unwrap().payee = format!("0x{}", "b".repeat(40));
        assert_eq!(validate(&t), SWAP);
        t.mirror.as_mut().unwrap().ever = U128(42);
        assert!(!validate(&t));
        t.mirror = None;
        assert!(validate(&t));
    }
}
