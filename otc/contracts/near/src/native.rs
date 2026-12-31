//! Testnet only. A native NEAR deposit replaces the off-chain EVER leg.
//! The existing v5 terms carry yoctoNEAR in `ever` for this pair.
use super::*;

#[near]
impl Vault {
    #[payable]
    pub fn sell_near(&mut self, order: String, net: U128) {
        let seller = env::predecessor_account_id();
        let amount = env::attached_deposit().as_yoctonear();
        require!(seller.as_str().ends_with(".testnet") && amount > 0);
        require!((1..=1_000_000_000_000).contains(&net.0));
        require!(order.len() == 36 && address("near", &order));
        require!(self.registered.insert(order.clone()));
        require!(!self.registrations.contains_key(&order) && !self.orders.contains_key(&order));
        self.registrations.insert(
            order.clone(),
            Registration {
                id: order.clone(),
                order,
                target: None,
                buy: false,
                network: "near".into(),
                symbol: "USDT".into(),
                net,
                ever: U128(amount),
                gross: net,
                budget: net,
                payer: seller.to_string(),
                payee: seller.to_string(),
                key: None,
            },
        );
    }

    pub fn registration(&self, id: String) -> Option<&Registration> {
        self.registrations.get(&id)
    }

    #[private]
    pub fn near_paid(&mut self, id: String) {
        let o = self.orders.get_mut(&id).unwrap();
        require!(o.phase == Phase::PayingNear);
        o.phase = if env::promise_result_checked(0, 0).is_ok() {
            Phase::PayoutDue
        } else {
            Phase::Matched
        };
    }
}

// A command-registered seller must have a 0:<64 hex> wallet. Only sell_near
// can register a seller under its order UUID, with the depositor as payee.
pub(super) fn check_pair(b: &Registration, s: &Registration, m: &Mirror) {
    if s.id == s.order {
        require!(b.payee == b.payer && b.payee.ends_with(".testnet"));
        require!(b.target.as_ref() == Some(&s.order) && m.payer == s.payer);
    } else {
        require!(address("everscale", &b.payee) && address("everscale", &m.payer));
    }
}

impl Order {
    pub(super) fn pay_near(&mut self, id: &str) {
        require!(self.phase == Phase::Matched);
        self.phase = Phase::PayingNear;
        Promise::new(self.terms.ever_payee.parse().unwrap())
            .transfer(NearToken::from_yoctonear(self.terms.ever.0))
            .then(callback("near_paid", id))
            .detach();
    }
}
