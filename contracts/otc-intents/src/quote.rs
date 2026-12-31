//! Verify the signed fields of a 1Click quote, following quoteHash in
//! @defuse-protocol/one-click-sdk-typescript 0.1.26. Never trust a deposit
//! address, extra routing parameter or expiry supplied separately by OTC.
use super::*;
use near_sdk::{
    bs58,
    serde_json::{self, Value},
};

const MANAGER: &str = "reYaWhvwu8Jzo3WUM3zhn6VrhuMEF4eADL17qtRVifc";

fn decode<const N: usize>(s: &str) -> [u8; N] {
    bs58::decode(s).into_vec().unwrap().try_into().unwrap()
}

fn seconds(s: &str) -> u64 {
    // 1Click emits UTC with millisecond precision. Ignore subsecond fractions.
    let b = s.as_bytes();
    require!(
        b.len() == 24
            && b[4] == b'-'
            && b[7] == b'-'
            && b[10] == b'T'
            && b[13] == b':'
            && b[16] == b':'
            && b[19] == b'.'
            && b[23] == b'Z'
    );
    let num = |i, n| s[i..i + n].parse::<u64>().unwrap();
    let (year, month, day) = (num(0, 4), num(5, 2), num(8, 2));
    require!((2024..2100).contains(&year) && (1..=12).contains(&month));
    let days = [
        31,
        28 + u64::from(year % 4 == 0),
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let before =
        (year - 1970) * 365 + (year - 1969) / 4 + days[..month as usize - 1].iter().sum::<u64>();
    (before + day - 1) * 86400 + num(11, 2) * 3600 + num(14, 2) * 60 + num(17, 2)
}

#[near(serializers=[json])]
pub struct Proposal {
    fields: Value,
    signature: String,
}

impl Proposal {
    fn verify(&self, escrow: &AccountId, target: &Target) -> Route {
        let f = &self.fields;
        // The SDK sorts fields even when serde_json preserves input order. All accepted
        // keys are ASCII and values are flat strings, integers or booleans.
        let sorted: std::collections::BTreeMap<_, _> = f.as_object().unwrap().iter().collect();
        let data = serde_json::to_vec(&sorted).unwrap();
        let message = bs58::encode(env::sha256(&data)).into_string();
        let signature = decode(self.signature.strip_prefix("ed25519:").unwrap());
        require!(
            env::ed25519_verify(&signature, message.as_bytes(), &decode(MANAGER)),
            "invalid 1Click signature"
        );
        require!(f["dry"] == false && f["depositType"] == "ORIGIN_CHAIN");
        require!(f["originAsset"] == token("near", &target.symbol));
        if target.network == "fuel" {
            require!(
                !target.refund
                    && target.recipient == escrow.as_str()
                    && f["recipientType"] == "INTENTS"
                    && f["refundType"] == "INTENTS"
                    && f["refundFee"] == "0"
                    && f["destinationAsset"] == "nep141:wrap.near"
            );
        } else {
            require!(
                f["recipientType"] == "DESTINATION_CHAIN"
                    && f["refundType"] == "ORIGIN_CHAIN"
                    && f["destinationAsset"] == token(&target.network, &target.symbol)
            );
        }
        require!(
            target.network != "near"
                && f["recipient"] == target.recipient
                && f["refundTo"] == escrow.as_str()
        );
        require!(
            f["slippageTolerance"] == 0
                && [
                    "depositMemo",
                    "customRecipientMsg",
                    "virtualChainRecipient",
                    "virtualChainRefundRecipient",
                    "appFees"
                ]
                .iter()
                .all(|k| f.get(*k).is_none())
        );
        let input: u128 = f["amountIn"].as_str().unwrap().parse().unwrap();
        require!(input > 0 && input <= target.budget.0);
        if target.refund {
            require!(
                f["swapType"] == "EXACT_INPUT"
                    && input == target.budget.0
                    && f["amount"] == input.to_string()
            );
            require!(f["minAmountOut"].as_str().unwrap().parse::<u128>().unwrap() > 0);
        } else {
            require!(
                f["swapType"] == "EXACT_OUTPUT"
                    && f["amount"] == target.net.0.to_string()
                    && f["amountOut"] == f["amount"]
                    && f["minAmountOut"] == f["amount"]
            );
        }
        let expires = seconds(f["deadline"].as_str().unwrap())
            .min(seconds(f["timeWhenInactive"].as_str().unwrap()));
        require!(expires > now() + 900);
        let a = f["depositAddress"].as_str().unwrap();
        require!(
            a.len() == 64
                && a.bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
        Route {
            account: a.parse().unwrap(),
            input: U128(input),
            expires,
        }
    }
}

/// Only this paired contract can book a swap. Its return receipt authorizes
/// precisely one NEP-141 transfer by the escrow, after EVER confirmation.
#[near(contract_state)]
#[derive(PanicOnDefault)]
pub struct Swap {
    escrow: AccountId,
    used: LookupSet<AccountId>,
}

#[near]
impl Swap {
    #[init]
    #[private]
    pub fn new(escrow: AccountId) -> Self {
        require!(escrow != env::current_account_id());
        Self {
            escrow,
            used: LookupSet::new(b"u"),
        }
    }

    pub fn config(&self) -> Value {
        json!({"version":5,"escrow":self.escrow})
    }

    pub fn liquid(&self) -> U128 {
        U128(liquid_near())
    }

    pub fn reserve(
        &mut self,
        target: Target,
        quote: Proposal,
        refill_swap: Option<FuelPolicy>,
    ) -> Route {
        require!(env::predecessor_account_id() == self.escrow);
        if let Some(policy) = refill_swap {
            require!(target.network == "fuel");
            policy.check_balance(target.net.0);
        }
        let route = quote.verify(&self.escrow, &target);
        require!(
            self.used.insert(route.account.clone()),
            "quote already reserved"
        );
        route
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn quote_expiry_is_utc() {
        assert_eq!(super::seconds("2027-01-01T00:00:00.000Z"), 1798761600);
        assert_eq!(super::seconds("2024-03-01T00:00:00.000Z"), 1709251200);
    }
}
