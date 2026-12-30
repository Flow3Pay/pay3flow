//! Build twice, once per immutable route. The application has no contract role.
//! Only the immutable verifier can attest external facts. The matcher has no key.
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

    fn withdrawal(&self, refund: bool) -> (&'static str, u128, &str) {
        if refund {
            (self.asset(), self.locked(), &self.payer)
        } else {
            let s = self.mirror.as_ref().unwrap();
            (token(&s.network, &self.symbol), s.output.0, &s.payee)
        }
    }

    fn external(&self, refund: bool) -> bool {
        if refund {
            self.network != "near"
        } else {
            self.mirror.as_ref().unwrap().network != "near"
        }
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
pub struct Route {
    account: AccountId,
    expires: u64,
}

#[near(serializers = [json, borsh])]
pub struct Order {
    route: Option<Route>,
    terms: Terms,
    phase: Phase,
    fill_deadline: Option<u64>,
    matched_at: Option<u64>,
    solver: Option<AccountId>,
    ever_reference: Option<String>,
    delivery: Option<String>,
}

#[near(contract_state)]
#[derive(PanicOnDefault)]
pub struct Vault {
    verifier: AccountId,
    canister: String,
    liquidity_provider: Option<AccountId>,
    available: LookupMap<String, u128>,
    fee_recipient: AccountId,
    orders: LookupMap<String, Order>,
    used: LookupSet<String>,
    reserved: LookupMap<String, u128>,
    debits: u64,
}

#[near]
impl Vault {
    #[init]
    #[private]
    pub fn new(
        verifier: AccountId,
        canister: String,
        fee_recipient: AccountId,
        liquidity_provider: Option<AccountId>,
    ) -> Self {
        // The verifier is an Ed25519 implicit account controlled by subnet consensus.
        require!(
            verifier.as_str().len() == 64
                && verifier.as_str().bytes().all(|b| b.is_ascii_hexdigit())
        );
        require!(
            (5..=63).contains(&canister.len())
                && canister
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        );
        require!(verifier != fee_recipient && (SWAP || liquidity_provider.is_none()));
        for account in [&verifier, &fee_recipient]
            .into_iter()
            .chain(liquidity_provider.iter())
        {
            require!(account != &env::current_account_id() && account.as_str() != LEDGER);
        }
        Self {
            verifier,
            canister,
            fee_recipient,
            liquidity_provider,
            available: LookupMap::new(b"l"),
            orders: LookupMap::new(b"o"),
            used: LookupSet::new(b"u"),
            reserved: LookupMap::new(b"r"),
            debits: 0,
        }
    }

    pub fn config(&self) -> near_sdk::serde_json::Value {
        json!({"verifier":self.verifier,"canister":self.canister,"liquidity_provider":self.liquidity_provider,
            "fee_recipient":self.fee_recipient,"version":3,"swap":SWAP})
    }

    pub fn order(&self, id: String) -> Option<&Order> {
        self.orders.get(&id)
    }

    pub fn lock(&mut self, id: String, terms: Terms, route: Option<Route>) -> Promise {
        self.require_verifier();
        require!(!self.orders.contains_key(&id));
        terms.validate(&id);
        require!(terms.external(terms.mirror.is_none()) == route.is_some());
        if let Some(route) = &route {
            self.reserve_route(route);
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
                route,
                terms,
                phase: Phase::Unconfirmed,
                fill_deadline: None,
                matched_at: None,
                solver: None,
                ever_reference: None,
                delivery: None,
            },
        );
        self.advance(id)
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
            return self.pay(id);
        }
        if SWAP {
            order.phase = Phase::AwaitingFill;
            order.fill_deadline = Some(now() + 1800);
            if self.allocate(&id) {
                return Some(self.advance(id));
            }
        } else {
            order.matched();
        }
        None
    }

    /// Unfilled swaps can only return to the original payer. A late fill
    /// cannot race a refund past the deadline.
    #[cfg(feature = "swap")]
    pub fn cancel_unfilled(&mut self, id: String) -> Option<Promise> {
        self.require_verifier();
        let order = self.orders.get_mut(&id).unwrap();
        require!(order.phase == Phase::AwaitingFill && now() >= order.fill_deadline.unwrap());
        order.phase = Phase::RefundDue;
        order.route = None; // A seller quote can never serve as a payer refund.
        self.pay(id)
    }

    #[cfg(feature = "swap")]
    pub fn liquidity(&self, asset: String) -> U128 {
        U128(self.available.get(&asset).copied().unwrap_or_default())
    }

    /// A standing offer exchanges stablecoins of the same denomination at
    /// face value plus the quoted spread. Only unallocated units can leave.
    #[cfg(feature = "swap")]
    pub fn remove_liquidity(&mut self, asset: String, amount: U128) -> Promise {
        let provider = env::predecessor_account_id();
        require!(Some(&provider) == self.liquidity_provider.as_ref() && amount.0 > 0);
        let free = self.available.get_mut(&asset).unwrap();
        *free = free.checked_sub(amount.0).unwrap();
        let args = json!({"receiver_id":provider,"token_id":asset,"amount":amount});
        ledger("mt_transfer", args, 1, 40).then(
            Self::ext(env::current_account_id())
                .with_static_gas(Gas::from_tgas(20))
                .removed(asset, amount),
        )
    }

    #[cfg(feature = "swap")]
    #[private]
    pub fn removed(
        &mut self,
        asset: String,
        amount: U128,
        #[callback_result] result: Result<(), near_sdk::PromiseError>,
    ) {
        if result.is_ok() {
            self.debit(&asset, amount.0);
        } else {
            *self.available.get_mut(&asset).unwrap() += amount.0;
        }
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
        if msg == "liquidity" {
            require!(Some(&sender_id) == self.liquidity_provider.as_ref());
            require!(token_ids.len() == 1 && amounts.len() == 1 && amounts[0].0 > 0);
            let asset = &token_ids[0];
            require!(["near", "solana", "ethereum"]
                .iter()
                .any(|n| ["USDT", "USDC"].iter().any(|s| token(n, s) == asset)));
            *self.available.entry(asset.clone()).or_insert(0) += amounts[0].0;
            *self.reserved.entry(asset.clone()).or_insert(0) += amounts[0].0;
            return vec![U128(0)];
        }
        let order = self.orders.get_mut(&msg).unwrap();
        require!(order.phase == Phase::AwaitingFill && now() < order.fill_deadline.unwrap());
        let s = order.terms.mirror.as_ref().unwrap();
        let asset = token(&s.network, &order.terms.symbol);
        require!(token_ids == [asset] && amounts == [s.output]);
        *self.reserved.entry(asset.into()).or_insert(0) += s.output.0;
        order.solver = Some(sender_id);
        order.phase = Phase::SolverDue;
        self.advance(msg).detach();
        vec![U128(0)]
    }

    /// The receipt must also postdate the actual match, including solver payment.
    pub fn release(&mut self, id: String, receipt: String, paid_at: u64) -> Option<Promise> {
        let order = self.orders.get(&id).unwrap();
        require!(order.phase == Phase::Matched && reference(&receipt));
        require!(paid_at >= order.matched_at.unwrap() && paid_at <= now());
        self.require_verifier();
        require!(self.used.insert(format!("ever:{receipt}")));
        let order = self.orders.get_mut(&id).unwrap();
        order.ever_reference = Some(receipt);
        order.phase = Phase::PayoutDue;
        self.pay(id)
    }

    /// Refresh an expired quote or prepare an unfilled swap refund.
    pub fn route(&mut self, id: String, refund: bool, route: Route) -> Promise {
        self.require_verifier();
        let order = self.orders.get(&id).unwrap();
        require!(
            order.phase
                == if refund {
                    Phase::RefundDue
                } else {
                    Phase::PayoutDue
                }
        );
        require!(order.terms.external(refund));
        self.reserve_route(&route);
        self.orders.get_mut(&id).unwrap().route = Some(route);
        self.advance(id)
    }

    /// Confirm the specific 1Click transfer credited by this vault.
    pub fn delivered(
        &mut self,
        id: String,
        receipt: String,
        account: AccountId,
    ) -> Option<Promise> {
        let phase = self.orders.get(&id).unwrap().phase;
        require!(matches!(phase, Phase::Bridging | Phase::Returning) && reference(&receipt));
        self.require_verifier();
        require!(
            self.orders
                .get(&id)
                .unwrap()
                .route
                .as_ref()
                .unwrap()
                .account
                == account
        );
        let order = self.orders.get_mut(&id).unwrap();
        order.delivery = Some(receipt);
        if phase == Phase::Returning {
            order.phase = Phase::Refunded;
            return None;
        }
        order.phase = Phase::FeeDue;
        Some(self.advance(id))
    }

    fn reserve_route(&mut self, route: &Route) {
        require!(
            route.expires > now()
                && route.account.as_str().len() == 64
                && route
                    .account
                    .as_str()
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit())
        );
        require!(self.used.insert(format!("route:{}", route.account)));
    }

    fn pay(&mut self, id: String) -> Option<Promise> {
        let order = self.orders.get(&id).unwrap();
        if order.terms.external(order.phase == Phase::RefundDue)
            && order.route.as_ref().is_none_or(|r| r.expires <= now())
        {
            return None;
        }
        Some(self.advance(id))
    }

    /// Only retry obligations with no successful payment.
    pub fn progress(&mut self, id: String) -> Promise {
        self.require_verifier();
        if self.orders.get(&id).unwrap().phase == Phase::AwaitingFill {
            require!(self.allocate(&id));
        }
        self.advance(id)
    }

    fn advance(&mut self, id: String) -> Promise {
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
                let (asset, amount, recipient) = t.withdrawal(refund);
                if t.external(refund) {
                    let route = order.route.as_ref().unwrap();
                    require!(route.expires > now());
                    let args = json!({"receiver_id":route.account,"token_id":asset,"amount":U128(amount),"memo":id});
                    return ledger("mt_transfer", args, 1, 40)
                        .then(callback.with_static_gas(Gas::from_tgas(20)).routed(id));
                }
                let args = json!({"token":&asset[7..],"receiver_id":recipient,"amount":U128(amount),"memo":null,"msg":null});
                ledger("ft_withdraw", args, 1, 70)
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
    pub fn routed(
        &mut self,
        id: String,
        #[callback_result] result: Result<(), near_sdk::PromiseError>,
    ) {
        use Phase::*;
        let order = self.orders.get_mut(&id).unwrap();
        let refund = order.phase == Refunding;
        require!((refund || order.phase == Paying) && order.terms.external(refund));
        if result.is_err() {
            order.route = None;
            order.phase = if refund { RefundDue } else { PayoutDue };
            return;
        }
        let (asset, amount, _) = order.terms.withdrawal(refund);
        order.phase = if refund { Returning } else { Bridging };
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
        require!(!order.terms.external(refund));
        let (asset, amount, _) = order.terms.withdrawal(refund);
        // Only an explicit zero means Intents restored the entire amount.
        // A missing or partial result must never authorize a second payment.
        let used = used.expect("ambiguous withdrawal").0;
        if used == 0 {
            order.phase = if refund { RefundDue } else { PayoutDue };
            return None;
        }
        require!(used == amount);
        order.phase = if refund { Refunded } else { FeeDue };
        let fee = order.phase == FeeDue;
        self.debit(asset, amount);
        fee.then(|| self.advance(id))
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
    fn require_verifier(&self) {
        require!(env::predecessor_account_id() == self.verifier);
    }

    fn allocate(&mut self, id: &String) -> bool {
        let order = self.orders.get_mut(id).unwrap();
        let s = order.terms.mirror.as_ref().unwrap();
        let asset = token(&s.network, &order.terms.symbol).to_owned();
        let Some(free) = self.available.get_mut(&asset) else {
            return false;
        };
        if now() >= order.fill_deadline.unwrap()
            || *free < s.output.0
            || order.terms.budget.0 < s.output.0
        {
            return false;
        }
        // Already included in reserved at the time of the LP transfer.
        *free -= s.output.0;
        order.solver = self.liquidity_provider.clone();
        order.phase = Phase::SolverDue;
        true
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
        assert_eq!(args, "alice.near");
        assert!(!t.external(true));
        let (_, amount, args) = t.withdrawal(false);
        assert_eq!(amount, 5_000_000);
        assert_eq!(args, "bob.near");
    }

    #[test]
    fn external_delivery_keeps_the_booked_asset_amount_and_payee() {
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
            assert_eq!(args, recipient);
            assert!(t.external(false));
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
