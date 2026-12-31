use super::*;
#[path = "fuel.rs"]
mod fuel;
#[cfg(feature = "testnet")]
#[path = "native.rs"]
mod native;
use fuel::Fuel;
use near_sdk::{
    json_types::Base64VecU8,
    serde_json::{self, Value},
    store::LookupMap,
    Gas, NearToken, Promise,
};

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
    /// NEAR input budget excluding service and execution costs.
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

#[near(serializers=[json,borsh])]
#[derive(PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Registration {
    id: String,
    order: String,
    target: Option<String>,
    buy: bool,
    network: String,
    symbol: String,
    net: U128,
    ever: U128,
    gross: U128,
    budget: U128,
    payer: String,
    payee: String,
    key: Option<Base64VecU8>,
}

fn fee(net: u128, bps: u16) -> u128 {
    (net * u128::from(bps)).div_ceil(10_000)
}

impl Registration {
    fn message(&self, execution: u128, bps: u16) -> String {
        let locked = self.budget.0 + fee(self.net.0, bps) + execution;
        let terms = json!([
            self.order,
            self.target,
            self.network,
            self.net,
            self.ever,
            self.budget,
            self.payer,
            self.payee,
            self.key
        ]);
        let hash =
            near_sdk::bs58::encode(env::sha256(&serde_json::to_vec(&terms).unwrap())).into_string();
        format!("v5:{}:{locked}:{hash}", self.symbol)
    }

    fn validate(&self) {
        token(&self.network, &self.symbol);
        require!(
            self.order.len() == 36
                && (1..=1_000_000_000_000).contains(&self.net.0)
                && self.ever.0 > 0
        );
        let (source, dest) = if self.buy {
            (&*self.network, "everscale")
        } else {
            ("everscale", &*self.network)
        };
        require!(address(source, &self.id) && self.id != self.payer);
        require!(address(source, &self.payer) || (!self.buy && self.payer.is_empty()));
        require!(
            address(dest, &self.payee)
                || (cfg!(feature = "testnet")
                    && self.buy
                    && self.network == "near"
                    && self.payee == self.payer
                    && self.payee.ends_with(".testnet"))
                || (self.payee.is_empty() && self.key.as_ref().is_some_and(|k| k.0.len() == 32))
        );
        if self.buy {
            require!((self.net.0..=u64::MAX as u128).contains(&self.budget.0));
        }
    }

    fn matches(&self, other: &Self) -> bool {
        self.target.as_ref().is_none_or(|t| t == &other.order)
            && self.net == other.net
            && self.ever == other.ever
            && self.symbol == other.symbol
            && self.buy != other.buy
    }
}

#[near(serializers=[json,borsh])]
#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    Pricing,
    Routing,
    Matched,
    PayoutDue,
    RefundDue,
    Paying,
    Refunding,
    Bridging,
    Returning,
    FeeDue,
    PayingFee,
    CostsDue,
    PayingCosts,
    Settled,
    Refunded,
    #[cfg(feature = "testnet")]
    PayingNear,
}

#[near(serializers=[json,borsh])]
pub struct Order {
    terms: Terms,
    phase: Phase,
    route: Option<Route>,
    ever_reference: Option<String>,
    delivery: Option<String>,
    fill_deadline: u64,
    refund: bool,
    service_fee: U128,
    profit: Option<U128>,
}

impl Order {
    fn target(&self, execution: u128) -> Target {
        let t = &self.terms;
        let (network, recipient, budget) = if self.refund {
            (
                &t.network,
                &t.payer,
                U128(t.budget.0 + self.service_fee.0 + execution),
            )
        } else {
            let m = t.mirror.as_ref().unwrap();
            (&m.network, &m.payee, t.budget)
        };
        Target {
            network: network.clone(),
            recipient: recipient.clone(),
            symbol: t.symbol.clone(),
            net: t.net,
            budget,
            refund: self.refund,
        }
    }

    fn ready(&self) -> Phase {
        if self.refund {
            Phase::RefundDue
        } else if self.ever_reference.is_some() {
            Phase::PayoutDue
        } else {
            Phase::Matched
        }
    }

    fn price(&mut self, execution: u128) {
        let t = self.target(execution);
        if t.network == "near" {
            self.route = Some(Route {
                account: t.recipient.parse().unwrap(),
                input: if t.refund { t.budget } else { t.net },
                expires: u64::MAX,
            });
            self.phase = self.ready();
        } else {
            self.route = None;
            self.phase = Phase::Pricing;
        }
    }
}

#[near(contract_state)]
#[derive(PanicOnDefault)]
pub struct Vault {
    swap: AccountId,
    fee_recipient: AccountId,
    costs_recipient: AccountId,
    execution: U128,
    fee_bps: u16,
    fuel: Fuel,
    registrations: LookupMap<String, Registration>,
    registered: LookupSet<String>,
    credits: LookupSet<String>,
    orders: LookupMap<String, Order>,
    used: LookupSet<String>,
}

fn call(account: AccountId, method: &str, args: Value, deposit: u128, gas: u64) -> Promise {
    Promise::new(account).function_call(
        method.to_owned(),
        serde_json::to_vec(&args).unwrap(),
        NearToken::from_yoctonear(deposit),
        Gas::from_tgas(gas),
    )
}
fn callback(method: &str, id: &str) -> Promise {
    call(env::current_account_id(), method, json!({"id":id}), 0, 25)
}

#[near]
impl Vault {
    #[init]
    #[private]
    pub fn new(
        swap: AccountId,
        fee_recipient: AccountId,
        costs_recipient: AccountId,
        execution: U128,
        fee_bps: u16,
        fuel: FuelPolicy,
    ) -> Self {
        for account in [&swap, &fee_recipient, &costs_recipient] {
            require!(*account != env::current_account_id());
        }
        require!(execution.0 <= u64::MAX as u128);
        require!((1..=10_000).contains(&fee_bps));
        Self {
            fee_bps,
            fuel: Fuel::new(fuel),
            swap,
            fee_recipient,
            costs_recipient,
            execution,
            registrations: LookupMap::new(b"r"),
            registered: LookupSet::new(b"m"),
            credits: LookupSet::new(b"c"),
            orders: LookupMap::new(b"o"),
            used: LookupSet::new(b"u"),
        }
    }

    pub fn config(&self) -> Value {
        json!({"version":5,"fee_bps":self.fee_bps,"fuel":self.fuel.policy,"swap":self.swap,"fee_recipient":self.fee_recipient,"execution":self.execution,"costs_recipient":self.costs_recipient})
    }
    pub fn order(&self, id: String) -> Option<&Order> {
        self.orders.get(&id)
    }
    pub fn credited(&self, id: String) -> bool {
        self.credits.contains(&id)
    }

    /// Only a real withdrawal by Intents to this token receiver can create an
    /// order credit. No balance snapshots or off-chain transaction IDs confer it.
    pub fn ft_on_transfer(&mut self, sender_id: AccountId, amount: U128, msg: String) -> U128 {
        require!(sender_id.as_str() == INTENTS_ACCOUNT);
        // The quote commits to the buyer's terms. No transaction or
        // contract storage is needed for an unpaid payment instruction.
        require!(msg.len() <= 96 && amount.0 > 0);
        let mut parts = msg.split(':');
        require!(parts.next() == Some("v5"));
        let symbol = parts.next().unwrap();
        require!(near_token(symbol) == env::predecessor_account_id().as_str());
        require!(parts.next().unwrap() == amount.0.to_string());
        require!(
            near_sdk::bs58::decode(parts.next().unwrap())
                .into_vec()
                .unwrap()
                .len()
                == 32
                && parts.next().is_none()
        );
        require!(self.credits.insert(msg), "duplicate funding");
        U128(0)
    }

    /// The only method allowed on the server's zero-deposit function-call key.
    /// No generic transactions, arbitrary callbacks, or withdrawal instructions.
    #[private]
    pub fn command(
        &mut self,
        op: String,
        id: String,
        registration: Option<Registration>,
        payee: Option<String>,
        signature: Option<Base64VecU8>,
        terms: Option<Terms>,
        receipt: Option<String>,
        quote: Option<Value>,
    ) {
        match op.as_str() {
            "refuel" => self.refuel(id, payee.unwrap(), quote.unwrap()),
            "fuel_step" | "recover_fuel" => self.fuel_step(&id, op == "recover_fuel"),
            "register" => {
                let mut r = registration.unwrap();
                r.validate();
                require!(r.id == id);
                if r.buy {
                    require!(
                        self.credits
                            .contains(&r.message(self.execution.0, self.fee_bps)),
                        "missing credit"
                    );
                }
                if let Some(dest) = payee {
                    require!(
                        r.payee.is_empty()
                            && address(if r.buy { "everscale" } else { &r.network }, &dest)
                    );
                    let message = format!("pay3flow/otc/v3\n{}\n{}\n{}", r.order, id, dest);
                    require!(env::ed25519_verify(
                        &signature.unwrap().0.try_into().unwrap(),
                        message.as_bytes(),
                        &r.key.as_ref().unwrap().0.clone().try_into().unwrap()
                    ));
                    r.payee = dest;
                }
                if let Some(saved) = self.registrations.get(&id) {
                    require!(saved == &r);
                    return;
                }
                require!(self.registered.insert(r.order.clone()));
                require!(
                    !self.orders.contains_key(&id) && !self.used.contains(&format!("seller:{id}"))
                );
                self.registrations.insert(id, r);
            }
            "lock" => self.lock(id, terms.unwrap()),
            "release" => {
                let o = self.orders.get_mut(&id).unwrap();
                #[cfg(feature = "testnet")]
                if o.terms.ever_payee.ends_with(".testnet") {
                    o.pay_near(&id);
                    return;
                }
                let hash = receipt.unwrap();
                require!(
                    o.phase == Phase::Matched
                        && reference(&hash)
                        && self.used.insert(format!("ever:{hash}"))
                );
                o.ever_reference = Some(hash);
                o.phase = Phase::PayoutDue;
            }
            "route" => {
                let o = self.orders.get_mut(&id).unwrap();
                require!(o.phase == Phase::Pricing);
                o.phase = Phase::Routing;
                call(
                    self.swap.clone(),
                    "reserve",
                    json!({"target":o.target(self.execution.0),"quote":quote.unwrap()}),
                    0,
                    55,
                )
                .then(callback("reserved", &id))
                .detach();
            }
            "cancel_unfilled" => {
                let o = self.orders.get_mut(&id).unwrap();
                require!(
                    o.phase == Phase::Pricing
                        && !o.refund
                        && o.ever_reference.is_none()
                        && now() >= o.fill_deadline
                );
                o.refund = true;
                o.price(self.execution.0);
            }
            "delivered" => {
                let o = self.orders.get_mut(&id).unwrap();
                require!(matches!(o.phase, Phase::Bridging | Phase::Returning));
                let hash = receipt.unwrap();
                require!(reference(&hash) && self.used.insert(format!("delivered:{hash}")));
                o.delivery = Some(hash);
                o.phase = if o.refund {
                    Phase::Refunded
                } else {
                    Phase::FeeDue
                };
            }
            "progress" => self.progress(&id),
            _ => env::panic_str("unknown command"),
        }
    }

    #[private]
    pub fn reserved(&mut self, id: String) {
        let o = self.orders.get_mut(&id).unwrap();
        require!(o.phase == Phase::Routing);
        o.route = env::promise_result_checked(0, 512)
            .ok()
            .and_then(|v| serde_json::from_slice(&v).ok());
        o.phase = if o.route.is_some() {
            o.ready()
        } else {
            Phase::Pricing
        };
    }

    #[private]
    pub fn transferred(&mut self, id: String) {
        let o = self.orders.get_mut(&id).unwrap();
        // Both actions are in a single receipt. A failed storage registration
        // or ft_transfer rolls back the token debit and can safely be retried.
        let ok = env::promise_result_checked(0, 64).is_ok();
        o.phase = match (o.phase, ok) {
            (Phase::Paying, false) => Phase::PayoutDue,
            (Phase::Refunding, false) => Phase::RefundDue,
            (Phase::PayingFee, false) => Phase::FeeDue,
            (Phase::PayingCosts, false) => Phase::CostsDue,
            (Phase::Paying, true) if o.target(self.execution.0).network != "near" => {
                Phase::Bridging
            }
            (Phase::Refunding, true) if o.terms.network != "near" => Phase::Returning,
            (Phase::Paying, true) => Phase::FeeDue,
            (Phase::Refunding, true) => Phase::Refunded,
            (Phase::PayingFee, true) => Phase::CostsDue,
            (Phase::PayingCosts, true) => Phase::Settled,
            _ => env::panic_str("unexpected callback"),
        };
    }
}

impl Vault {
    fn lock(&mut self, id: String, t: Terms) {
        // Once the terms are locked, retain only the immutable order and
        // replay markers. A failed lock rolls both removals back.
        let b = self.registrations.remove(&id).unwrap();
        require!(
            b.buy
                && b.network == t.network
                && b.symbol == t.symbol
                && b.net == t.net
                && b.ever == t.ever
                && b.budget == t.budget
        );
        require!(b.payer == t.payer && b.payee == t.ever_payee && reference(&t.deposit));
        let refund = t.mirror.is_none();
        if let Some(m) = &t.mirror {
            let s = self.registrations.remove(&m.wallet).unwrap();
            require!(
                s.matches(&b)
                    && b.matches(&s)
                    && s.network == m.network
                    && s.payee == m.payee
                    && !m.payee.is_empty()
            );
            require!(m.net == s.net && m.ever == s.ever && m.output == t.budget);
            require!(!b.payee.is_empty() && b.payee != m.payer);
            #[cfg(feature = "testnet")]
            native::check_pair(&b, &s, m);
            #[cfg(not(feature = "testnet"))]
            require!(address("everscale", &m.payer));
            require!(
                (s.payer.is_empty() || s.payer == m.payer)
                    && (s.network != b.network || b.payer != s.payee)
            );
            require!(
                reference(&m.deposit)
                    && self.used.insert(format!("seller:{}", m.wallet))
                    && self.used.insert(format!("deposit:{}", m.deposit))
            );
        }
        let mut o = Order {
            service_fee: U128(fee(t.net.0, self.fee_bps)),
            profit: None,
            terms: t,
            phase: Phase::Pricing,
            refund,
            route: None,
            ever_reference: None,
            delivery: None,
            fill_deadline: now() + 1800,
        };
        o.price(self.execution.0);
        require!(self.orders.insert(id, o).is_none());
    }

    fn progress(&mut self, id: &str) {
        let o = self.orders.get_mut(id).unwrap();
        let route = o.route.as_ref().unwrap();
        let (receiver, amount) = match o.phase {
            Phase::PayoutDue | Phase::RefundDue => {
                if now() + 600 >= route.expires {
                    o.phase = Phase::Pricing;
                    o.route = None;
                    return;
                }
                o.phase = if o.refund {
                    Phase::Refunding
                } else {
                    Phase::Paying
                };
                (route.account.clone(), route.input.0)
            }
            Phase::FeeDue => {
                // Freeze the split once, even if the profit transfer fails
                // and a refill spends some of the reserve between retries.
                let profit = *o
                    .profit
                    .get_or_insert_with(|| self.fuel.accrue(&o.terms.symbol, o.service_fee.0));
                if profit.0 == 0 {
                    o.phase = Phase::CostsDue;
                    return;
                }
                o.phase = Phase::PayingFee;
                (self.fee_recipient.clone(), profit.0)
            }
            Phase::CostsDue => {
                let costs = self.execution.0 + o.terms.budget.0 - route.input.0;
                if costs == 0 {
                    o.phase = Phase::Settled;
                    return;
                }
                o.phase = Phase::PayingCosts;
                (self.costs_recipient.clone(), costs)
            }
            _ => env::panic_str("no transfer due"),
        };
        transfer(&o.terms.symbol, receiver, amount)
            .then(callback("transferred", id))
            .detach();
    }
}

fn transfer(symbol: &str, receiver: AccountId, amount: u128) -> Promise {
    let token = near_token(symbol).parse().unwrap();
    call(
        token,
        "storage_deposit",
        json!({"account_id":receiver,"registration_only":true}),
        NearToken::from_millinear(10).as_yoctonear(),
        25,
    )
    .function_call(
        "ft_transfer",
        serde_json::to_vec(&json!({"receiver_id":receiver,"amount":U128(amount)})).unwrap(),
        NearToken::from_yoctonear(1),
        Gas::from_tgas(35),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn fee_rounds_up_in_base_units() {
        for (net, expected) in [(1, 1), (5_000_000, 150_000), (11_889_000, 356_670)] {
            assert_eq!(super::fee(net, 300), expected);
        }
    }
}
