//! The only source of these balances is FeeDue, after seller delivery.
//! A single persisted job spans both contracts, tokens and every receipt.
use super::*;

#[near(serializers=[json,borsh])]
#[derive(Clone, Copy, PartialEq)]
enum Step {
    Booking,
    Ready,
    Paying,
    Awaiting,
    Withdrawing,
    Recovering,
    Unwrap,
    Unwrapping,
    Forward,
    Forwarding,
}

#[near(serializers=[json,borsh])]
struct Job {
    symbol: String,
    to_swap: bool,
    amount: U128,
    route: Option<Route>,
    step: Step,
}

#[near(serializers=[json,borsh])]
pub(super) struct Fuel {
    pub(super) policy: FuelPolicy,
    usdt: U128,
    usdc: U128,
    job: Option<Job>,
    retry_after: u64,
}

impl Fuel {
    pub(super) fn new(policy: FuelPolicy) -> Self {
        require!(
            (ONE..=1000 * ONE).contains(&policy.minimum.0)
                && (policy.minimum.0 + LOT..=1001 * ONE).contains(&policy.target.0)
                && (1..=1_000_000_000).contains(&policy.max_price.0)
        );
        Self {
            policy,
            usdt: U128(0),
            usdc: U128(0),
            job: None,
            retry_after: 0,
        }
    }

    fn reserve(&mut self, symbol: &str) -> &mut U128 {
        match symbol {
            "USDT" => &mut self.usdt,
            "USDC" => &mut self.usdc,
            _ => env::panic_str("unsupported reserve"),
        }
    }

    pub(super) fn accrue(&mut self, symbol: &str, fee: u128) -> U128 {
        let p = self.policy;
        let cap = (2 * (p.target.0 - p.minimum.0) * p.max_price.0).div_ceil(ONE);
        // Leave room to restore a solver refund even if new trades settle
        // while the old job is awaiting delivery.
        let pending = self
            .job
            .as_ref()
            .filter(|j| {
                j.symbol == symbol
                    && matches!(
                        j.step,
                        Step::Awaiting | Step::Withdrawing | Step::Recovering
                    )
            })
            .map_or(0, |j| j.route.as_ref().unwrap().input.0);
        let pool = self.reserve(symbol);
        let retained = fee.min(cap - pool.0 - pending);
        pool.0 += retained;
        U128(fee - retained)
    }
}

#[near]
impl Vault {
    pub fn fuel_status(&self) -> Value {
        json!({"liquid":U128(liquid_near()), "fuel":self.fuel})
    }

    #[private]
    pub fn fuel_reserved(&mut self, id: String) {
        let job = self.fuel.job.as_mut().unwrap();
        require!(job.step == Step::Booking && job.symbol == id);
        job.route = env::promise_result_checked(0, 512)
            .ok()
            .and_then(|v| serde_json::from_slice(&v).ok());
        if job.route.is_some() {
            job.step = Step::Ready;
        } else {
            self.fuel.job = None;
            self.fuel.retry_after = now() + 300;
        }
    }

    #[private]
    pub fn fuel_result(&mut self, id: String) {
        let job = self.fuel.job.as_mut().unwrap();
        let route = job.route.as_ref().unwrap();
        require!(route.account.as_str() == id);
        let result = env::promise_result_checked(0, 128);
        let ok = result.is_ok();
        let mut retry = false;
        match job.step {
            Step::Paying if ok => {
                // From here on there is no transition back to a solver payment.
                let debit = route.input.0;
                let symbol = job.symbol.clone();
                job.step = Step::Awaiting;
                self.fuel.reserve(&symbol).0 -= debit;
            }
            Step::Paying => {
                job.step = Step::Ready;
                retry = true;
            }
            Step::Withdrawing | Step::Recovering => {
                // Defuse restores a failed plain NEP-141 withdrawal. It returns
                // the amount actually withdrawn, including zero on failure.
                let amount = result
                    .ok()
                    .and_then(|v| serde_json::from_slice::<U128>(&v).ok());
                if job.step == Step::Recovering && amount == Some(route.input) {
                    // The plain withdrawal credited the escrow's NEP-141
                    // account. Provider status alone never recreates a fee.
                    let credit = route.input.0;
                    let symbol = job.symbol.clone();
                    self.fuel.reserve(&symbol).0 += credit;
                    self.fuel.job = None;
                    retry = true;
                } else if job.step == Step::Withdrawing && amount == Some(job.amount) {
                    job.step = Step::Unwrap;
                } else {
                    job.step = Step::Awaiting;
                    retry = true;
                }
            }
            Step::Unwrapping if !ok => {
                job.step = Step::Unwrap;
                retry = true;
            }
            Step::Unwrapping if job.to_swap => job.step = Step::Forward,
            Step::Forwarding if !ok => {
                job.step = Step::Forward;
                retry = true;
            }
            Step::Unwrapping | Step::Forwarding => self.fuel.job = None,
            _ => env::panic_str("unexpected refill callback"),
        }
        if retry {
            self.fuel.retry_after = now() + 300;
        }
    }
}

impl Vault {
    pub(super) fn refuel(&mut self, symbol: String, receiver: String, quote: Value) {
        require!(self.fuel.job.is_none() && now() >= self.fuel.retry_after);
        let policy = self.fuel.policy;
        let amount: u128 = quote["fields"]["amount"].as_str().unwrap().parse().unwrap();
        require!((LOT..=policy.target.0).contains(&amount) && amount % LOT == 0);
        let to_swap = receiver == self.swap.as_str();
        if !to_swap {
            require!(receiver == env::current_account_id().as_str());
            policy.check_balance(amount);
        }
        let budget = self
            .fuel
            .reserve(&symbol)
            .0
            .min(amount * policy.max_price.0 / ONE);
        require!(budget > 0);
        let target = Target {
            symbol: symbol.clone(),
            network: "fuel".into(),
            recipient: env::current_account_id().to_string(),
            budget: U128(budget),
            net: U128(amount),
            refund: false,
        };
        self.fuel.job = Some(Job {
            symbol: symbol.clone(),
            to_swap,
            amount: U128(amount),
            route: None,
            step: Step::Booking,
        });
        call(
            self.swap.clone(),
            "reserve",
            json!({"target":target,"quote":quote,
            "refill_swap":to_swap.then_some(policy)}),
            0,
            55,
        )
        .then(callback("fuel_reserved", &symbol))
        .detach();
    }

    pub(super) fn fuel_step(&mut self, id: &str, recover: bool) {
        require!(now() >= self.fuel.retry_after);
        let job = self.fuel.job.as_mut().unwrap();
        let route = job.route.as_ref().unwrap();
        require!(route.account.as_str() == id);
        require!(!recover || job.step == Step::Awaiting);
        let action = match job.step {
            Step::Ready => {
                if now() + 600 >= route.expires {
                    self.fuel.job = None;
                    return;
                }
                job.step = Step::Paying;
                transfer(&job.symbol, route.account.clone(), route.input.0)
            }
            Step::Awaiting => {
                let (asset, amount) = if recover {
                    job.step = Step::Recovering;
                    (
                        token("near", &job.symbol).strip_prefix("nep141:").unwrap(),
                        route.input,
                    )
                } else {
                    job.step = Step::Withdrawing;
                    ("wrap.near", job.amount)
                };
                call(
                    "intents.near".parse().unwrap(),
                    "ft_withdraw",
                    json!({"token":asset,"receiver_id":env::current_account_id(),"amount":amount}),
                    1,
                    100,
                )
            }
            Step::Unwrap => {
                job.step = Step::Unwrapping;
                call(
                    "wrap.near".parse().unwrap(),
                    "near_withdraw",
                    json!({"amount":job.amount}),
                    1,
                    40,
                )
            }
            Step::Forward => {
                job.step = Step::Forwarding;
                Promise::new(self.swap.clone()).transfer(NearToken::from_yoctonear(job.amount.0))
            }
            _ => env::panic_str("refill already in progress"),
        };
        action.then(callback("fuel_result", id)).detach();
    }
}
