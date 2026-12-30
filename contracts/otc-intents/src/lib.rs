//! Per-order escrow on the NEAR Intents multi-token ledger. Only the
//! independent observer may attest external chain events. No owner withdrawal,
//! arbitrary call, key management or upgrade method.
use near_sdk::{
    env,
    json_types::U128,
    near, require,
    serde_json::json,
    store::{LookupMap, LookupSet},
    AccountId, Gas, NearToken, PanicOnDefault, Promise,
};

// NEP-245 IDs, including the bridge representation of each source token.
// A quote cannot introduce an arbitrary token or spend another order's asset.
fn token(network: &str, symbol: &str) -> &'static str {
    match (network, symbol) {
        ("near", "USDT") => "nep141:usdt.tether-token.near",
        ("ethereum", "USDT") => "nep141:eth-0xdac17f958d2ee523a2206206994597c13d831ec7.omft.near",
        ("solana", "USDT") => "nep141:sol-c800a4bd850783ccb82c2b2c7e84175443606352.omft.near",
        ("near", "USDC") => {
            "nep141:17208628f84f5d6ad33f0da3bbbeb27ffcb398eac501a31bd6ad2011e36133a1"
        }
        ("ethereum", "USDC") => "nep141:eth-0xa0b86991c6218b36c1d19d4a2e9eb0ce3606eb48.omft.near",
        ("solana", "USDC") => "nep141:sol-5ce3bf3a31af18be40ba30f721101b4341690186.omft.near",
        _ => panic!("unsupported asset"),
    }
}

#[near(serializers = [json, borsh])]
#[derive(Clone, Debug)]
pub struct Terms {
    buy: bool,
    network: String,
    asset: String,
    token: String,
    symbol: String,
    net: U128,
    ever: U128,
    /// Amount available for the 1Click withdrawal, including its costs.
    budget: U128,
    /// Amount to send on the funding chain.
    gross: U128,
    supplement: U128,
    payer: String,
    payee: String,
    target: Option<String>,
}

impl Terms {
    fn fee(&self) -> u128 {
        (self.net.0 * 3).div_ceil(100) + self.supplement.0
    }

    fn locked(&self) -> u128 {
        self.budget.0 + self.fee()
    }
}

#[near(serializers = [json, borsh])]
#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Open,
    Funded,
    Matched,
    Sending,
    Sent,
    Refunding,
    RefundSent,
    FeePending,
    Settled,
    Refunded,
}

#[near(serializers = [json, borsh])]
#[derive(Clone)]
pub struct Order {
    terms: Terms,
    phase: Phase,
    // Unix seconds, matching the resolution of Everscale transactions.
    opened_at: u64,
    matched_at: Option<u64>,
    mirror: Option<String>,
    withdrawal: Option<AccountId>,
}

impl Order {
    fn credit(&mut self, payer: String, payee: String, received: u128) {
        let t = &mut self.terms;
        require!(self.phase == Phase::Open && !payer.is_empty());
        require!(t.payer.is_empty() || t.payer == payer);
        require!(t.payee.is_empty() || t.payee == payee);
        require!(received == if t.buy { t.locked() } else { t.gross.0 });
        t.payer = payer;
        t.payee = payee;
        self.phase = Phase::Funded;
    }

    fn pair(&mut self, id: &str, other: &mut Self, seller: &str) {
        let (b, s) = (&self.terms, &other.terms);
        require!(self.phase == Phase::Funded && other.phase == Phase::Funded);
        require!(b.buy && !s.buy && b.net == s.net && b.ever == s.ever && b.symbol == s.symbol);
        require!(!s.payee.is_empty() && !b.payee.is_empty());
        require!(b.payee != s.payer && (b.network != s.network || b.payer != s.payee));
        require!(b.target.as_deref().is_none_or(|target| target == seller));
        require!(s.target.as_deref().is_none_or(|target| target == id));
        require!(b.network == s.network || b.target.is_some());
        self.mirror = Some(seller.into());
        other.mirror = Some(id.into());
        self.phase = Phase::Matched;
        other.phase = Phase::Matched;
    }

    fn send(&mut self, receiver: AccountId, refund: bool) -> u128 {
        require!(self.terms.buy);
        let amount = if refund {
            require!(self.phase == Phase::Funded);
            self.phase = Phase::Refunding;
            self.terms.locked()
        } else {
            require!(self.phase == Phase::Matched);
            self.phase = Phase::Sending;
            self.terms.budget.0
        };
        self.withdrawal = Some(receiver);
        amount
    }

    fn transferred(&mut self, success: bool) {
        use Phase::*;
        self.phase = match (self.phase, success) {
            (Sending, true) => Sent,
            (Sending, false) => Matched,
            (Refunding, true) => RefundSent,
            (Refunding, false) => Funded,
            (FeePending, true) => Settled,
            (FeePending, false) => Sent,
            _ => panic!("unexpected callback"),
        };
    }
}

#[near(contract_state)]
#[derive(PanicOnDefault)]
pub struct Vault {
    observer: AccountId,
    fee_recipient: AccountId,
    orders: LookupMap<String, Order>,
    withdrawals: LookupSet<AccountId>,
}

#[near]
impl Vault {
    #[init]
    #[private]
    pub fn new(observer: AccountId, fee_recipient: AccountId) -> Self {
        require!(
            observer != env::current_account_id() && fee_recipient != env::current_account_id()
        );
        require!(observer != fee_recipient);
        Self {
            observer,
            fee_recipient,
            orders: LookupMap::new(b"o"),
            withdrawals: LookupSet::new(b"w"),
        }
    }

    pub fn config(&self) -> near_sdk::serde_json::Value {
        json!({"observer":self.observer, "fee_recipient":self.fee_recipient, "version":1})
    }

    pub fn order(&self, id: String) -> Option<&Order> {
        self.orders.get(&id)
    }

    /// id is the unique 1Click deposit address or the seller's EVER wallet.
    pub fn open(&mut self, id: String, terms: Terms) {
        self.authorize();
        require!(!id.is_empty() && id.len() <= 128 && !self.orders.contains_key(&id));
        require!(terms.asset == token(&terms.network, &terms.symbol));
        require!((1..=1_000_000_000_000).contains(&terms.net.0) && terms.ever.0 > 0);
        require!(terms.gross.0 > 0 && terms.supplement.0 <= 1_000_000_000);
        if terms.buy {
            require!(terms.budget.0 >= terms.net.0 && terms.gross.0 >= terms.locked());
        } else {
            require!(terms.gross.0 >= terms.ever.0);
        }
        self.orders.insert(
            id,
            Order {
                terms,
                phase: Phase::Open,
                opened_at: env::block_timestamp() / 1_000_000_000,
                matched_at: None,
                mirror: None,
                withdrawal: None,
            },
        );
    }

    pub fn credit(&mut self, id: String, payer: String, payee: String, received: U128) {
        self.authorize();
        self.orders
            .get_mut(&id)
            .unwrap()
            .credit(payer, payee, received.0);
    }

    pub fn pair(&mut self, id: String, seller: String) {
        self.authorize();
        require!(id != seller);
        let mut other = self.orders.get(&seller).unwrap().clone();
        let bid = self.orders.get_mut(&id).unwrap();
        bid.pair(&id, &mut other, &seller);
        bid.matched_at = Some(env::block_timestamp() / 1_000_000_000);
        other.matched_at = bid.matched_at;
        self.orders.insert(seller, other);
    }

    /// The observer verifies final EVER delivery and obtains a withdrawal quote
    /// for the immutable mirror payee, or for the original payer on cancellation.
    pub fn dispatch(&mut self, id: String, receiver: AccountId, refund: bool) -> Promise {
        self.authorize();
        require!(self.withdrawals.insert(receiver.clone()));
        let order = self.orders.get_mut(&id).unwrap();
        let amount = order.send(receiver.clone(), refund);
        Self::transfer(id, receiver, &order.terms.asset, amount)
    }

    /// A terminal 1Click refund to the vault restores only that withdrawal.
    /// A stale notification must never reopen a subsequent attempt.
    pub fn returned(&mut self, id: String, receiver: AccountId, amount: U128) {
        self.authorize();
        let order = self.orders.get_mut(&id).unwrap();
        require!(order.withdrawal.as_ref() == Some(&receiver));
        order.phase = match order.phase {
            Phase::Sent if amount == order.terms.budget => Phase::Matched,
            Phase::RefundSent if amount.0 == order.terms.locked() => Phase::Funded,
            _ => panic!("invalid return"),
        };
        order.withdrawal = None;
    }

    /// Only after 1Click confirms delivery to the destination chain.
    pub fn delivered(&mut self, id: String) -> Option<Promise> {
        self.authorize();
        let order = self.orders.get_mut(&id).unwrap();
        if order.phase == Phase::RefundSent {
            order.phase = Phase::Refunded;
            return None;
        }
        require!(order.phase == Phase::Sent);
        order.phase = Phase::FeePending;
        Some(Self::transfer(
            id,
            self.fee_recipient.clone(),
            &order.terms.asset,
            order.terms.fee(),
        ))
    }

    #[private]
    pub fn resolved(
        &mut self,
        id: String,
        #[callback_result] result: Result<(), near_sdk::PromiseError>,
    ) {
        let order = self.orders.get_mut(&id).unwrap();
        order.transferred(result.is_ok());
        if order.phase == Phase::Settled {
            let seller = order.mirror.clone().unwrap();
            self.orders.get_mut(&seller).unwrap().phase = Phase::Settled;
        }
    }
}

impl Vault {
    fn authorize(&self) {
        require!(env::predecessor_account_id() == self.observer);
    }

    fn transfer(id: String, receiver: AccountId, asset: &str, amount: u128) -> Promise {
        let args = json!({"receiver_id":receiver,"token_id":asset,"amount":U128(amount),"memo":id});
        Promise::new("intents.near".parse().unwrap())
            .function_call(
                "mt_transfer",
                args.to_string().into_bytes(),
                NearToken::from_yoctonear(1),
                Gas::from_tgas(35),
            )
            .then(
                Self::ext(env::current_account_id())
                    .with_static_gas(Gas::from_tgas(15))
                    .resolved(id),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(buy: bool) -> Order {
        Order {
            terms: Terms {
                buy,
                network: "near".into(),
                symbol: "USDT".into(),
                asset: token("near", "USDT").into(),
                token: "usdt.tether-token.near".into(),
                net: U128(5_000_000),
                ever: U128(1_000_000_000),
                budget: U128(5_000_000),
                gross: U128(if buy { 5_150_000 } else { 1_050_000_000 }),
                supplement: U128(0),
                payer: String::new(),
                payee: String::new(),
                target: None,
            },
            phase: Phase::Open,
            opened_at: 1,
            matched_at: None,
            mirror: None,
            withdrawal: None,
        }
    }

    fn funded(buy: bool) -> Order {
        let mut order = open(buy);
        order.credit(
            format!("payer-{buy}"),
            format!("payee-{buy}"),
            order.terms.gross.0,
        );
        order
    }

    #[test]
    fn mirror_locks_refunds_and_failed_transfers_retry_only_the_unpaid_leg() {
        let mut bid = funded(true);
        bid.pair("bid", &mut funded(false), "ask");
        let receiver = || "route.near".parse().unwrap();
        assert_eq!(bid.send(receiver(), false), 5_000_000);
        assert_eq!(bid.terms.fee(), 150_000);
        bid.transferred(false);
        assert_eq!(bid.send(receiver(), false), 5_000_000);
        bid.transferred(true);
        assert_eq!(bid.phase, Phase::Sent);
        bid.phase = Phase::FeePending;
        bid.transferred(false);
        assert_eq!(bid.phase, Phase::Sent);
        bid.phase = Phase::FeePending;
        bid.transferred(true);
        assert_eq!(bid.phase, Phase::Settled);
    }

    #[test]
    fn cross_chain_requires_the_booked_ask_and_keeps_the_input_token() {
        let mut bid = funded(true);
        let mut ask = funded(false);
        bid.terms.network = "solana".into();
        bid.terms.asset = token("solana", "USDT").into();
        bid.terms.target = Some("ask".into());
        bid.pair("bid", &mut ask, "ask");
        assert_eq!(bid.terms.asset, token("solana", "USDT"));
        assert_eq!(ask.terms.asset, token("near", "USDT"));
    }

    #[test]
    fn service_fee_uses_any_booked_net_and_excludes_route_costs() {
        for (net, service_fee) in [
            (1, 1),
            (10_000, 300),
            (5_000_000, 150_000),
            (11_889_000, 356_670),
            (100_000_001, 3_000_001),
            (1_000_000_000_000, 30_000_000_000),
        ] {
            let mut bid = open(true);
            bid.terms.net = U128(net);
            bid.terms.budget = U128(net + 25_000);
            assert_eq!(bid.terms.fee(), service_fee);
            assert_eq!(bid.terms.locked(), net + 25_000 + service_fee);
        }
    }

    #[test]
    fn refund_includes_the_fee_and_reserved_route_cost() {
        let mut bid = open(true);
        bid.terms.budget.0 += 100;
        bid.credit("payer".into(), String::new(), 5_150_100);
        assert_eq!(bid.send("refund.near".parse().unwrap(), true), 5_150_100);
        bid.transferred(true);
        assert_eq!(bid.phase, Phase::RefundSent);
    }

    #[test]
    #[should_panic]
    fn no_partial_deposit() {
        open(true).credit("alice".into(), "bob".into(), 5_149_999);
    }

    #[test]
    #[should_panic]
    fn no_replayed_withdrawal() {
        let mut bid = funded(true);
        bid.pair("bid", &mut funded(false), "ask");
        for _ in 0..2 {
            bid.send("route.near".parse().unwrap(), false);
        }
    }

    #[test]
    #[should_panic]
    fn no_substitution() {
        let mut bid = funded(true);
        bid.terms.target = Some("selected".into());
        bid.pair("bid", &mut funded(false), "other");
    }

    #[test]
    #[should_panic]
    fn no_refund_after_match() {
        let mut bid = funded(true);
        bid.pair("bid", &mut funded(false), "ask");
        bid.send("refund.near".parse().unwrap(), true);
    }
}
