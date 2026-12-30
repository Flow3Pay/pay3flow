//! P2P service fee and optional WalletConnect supplement.
use super::{
    amount,
    error::{invalid, Result},
};
use serde_json::{json, Value};

/// One service fee plus a flat connection supplement per peer-to-peer deal,
/// denominated in USDT and accrued for later collection.
pub(crate) const P2P_FEE_VERSION: &str = "p2p-3pct-usdt-v2";
pub(crate) const P2P_FEE_RATE: &str = "0.03";
pub(crate) const P2P_FEE_PRECISION: u32 = 6;

/// Fee basis uses the six-decimal stablecoin amount; the obligation is always USDT.
/// USDC counts at a nominal 1:1 USDT rate, so the service fee is the same three
/// percent of the deal in either token. `connection_fee_units` is the flat
/// per-deal supplement and is part of the collected `fee_units`. Rounding up
/// ensures the service never accrues less than three percent.
pub(crate) fn fee_policy(basis: u128, basis_asset: &str, connection_fee_units: u128) -> Value {
    let service_fee = basis.saturating_mul(3).saturating_add(99) / 100;
    let fee = service_fee.saturating_add(connection_fee_units);
    let mut policy = json!({
        "version": P2P_FEE_VERSION, "rate": P2P_FEE_RATE, "floor": "0",
        "basis_units": basis.to_string(),
        "service_fee_units": service_fee.to_string(),
        "connection_fee_units": connection_fee_units.to_string(),
        "fee_units": fee.to_string(),
        "net_units": basis.to_string(), "gross_units": basis.saturating_add(fee).to_string(),
        "precision": P2P_FEE_PRECISION,
        "asset": "USDT", "basis_asset": basis_asset,
        "conversion": {"from": basis_asset, "to": "USDT", "rate": "1"},
        "payer": "stablecoin_sender", "withheld": true,
    });
    if connection_fee_units > 0 {
        policy["payment_walletconnect"] = json!(true);
    }
    policy
}

/// For a Buy offer the maker pays and already booked the fee at publication.
/// A legacy offer's blanket surcharge gives no evidence of WalletConnect.
/// For a Sell offer only the accepting payer can select WalletConnect.
pub(crate) fn at_acceptance(
    basis: u128,
    asset: &str,
    paying_maker_policy: Option<&Value>,
    taker_walletconnect: bool,
    configured_fee: u128,
) -> Value {
    match paying_maker_policy {
        Some(policy) if policy["payment_walletconnect"] == true => policy.clone(),
        None if taker_walletconnect => fee_policy(basis, asset, configured_fee),
        _ => fee_policy(basis, asset, 0),
    }
}

/// Book the positive cost of an exact-output route in the payer's token.
/// Both assets have six decimals. Only service and connection fees accrue
/// to the platform, so keep the route cost out of `fee_units`.
pub(super) fn book_intents_cost(policy: &mut Value, quoted_input: u128) -> Result<()> {
    let units = |key: &str| {
        amount::integer(
            policy[key]
                .as_str()
                .ok_or_else(|| invalid("deal fee terms are malformed"))?,
        )
    };
    let net = units("net_units")?;
    let gross = quoted_input
        .max(net)
        .checked_add(units("fee_units")?)
        .ok_or_else(|| invalid("deal deposit amount overflow"))?;
    policy["route_cost_units"] = json!(quoted_input.saturating_sub(net).to_string());
    policy["gross_units"] = json!(gross.to_string());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_output_cost_is_separate_from_booked_fees_and_never_reduces_the_net() {
        let maker = fee_policy(1_000_000, "USDC", 500_000);
        let mut policy = at_acceptance(1_000_000, "USDC", Some(&maker), false, 800_000);
        for (input, cost, gross) in [
            (1_116_123, "116123", "1646123"),
            (1_000_001, "1", "1530001"),
            (1_000_000, "0", "1530000"),
            (999_999, "0", "1530000"),
        ] {
            book_intents_cost(&mut policy, input).unwrap();
            assert_eq!(policy["route_cost_units"], cost);
            assert_eq!(policy["gross_units"], gross);
            assert_eq!(policy["net_units"], "1000000");
            assert_eq!(policy["fee_units"], "530000");
        }
        assert!(book_intents_cost(&mut policy, u128::MAX).is_err());
    }

    #[test]
    fn native_payer_never_inherits_a_legacy_or_counterparty_surcharge() {
        let legacy = json!({"connection_fee_units": "500000", "gross_units": "1530000"});
        for policy in [Some(&legacy), Some(&Value::Null), None] {
            let accepted = at_acceptance(1_000_000, "USDT", policy, false, 500_000);
            assert_eq!(accepted["connection_fee_units"], "0");
            assert_eq!(accepted["fee_units"], "30000");
            assert_eq!(accepted["gross_units"], "1030000");
        }
        let accepted = at_acceptance(1_000_000, "USDT", Some(&legacy), true, 500_000);
        assert_eq!(accepted["gross_units"], "1030000");
    }

    #[test]
    fn walletconnect_only_charges_the_payer_at_their_booked_rate() {
        let maker = fee_policy(1_000_000, "USDC", 500_000);
        let accepted = at_acceptance(1_000_000, "USDC", Some(&maker), false, 800_000);
        assert_eq!(accepted, maker);
        assert_eq!(accepted["gross_units"], "1530000");
        assert_eq!(at_acceptance(1_000_000, "USDC", None, true, 500_000), maker);
        assert_eq!(
            at_acceptance(1_000_000, "USDT", None, true, 0)["gross_units"],
            "1030000"
        );
    }

    #[test]
    fn p2p_fee_policy_rounds_up_at_six_decimals_without_a_floor() {
        let policy = fee_policy(1_000_000, "USDT", 0);
        assert_eq!(policy["gross_units"], "1030000");
        let tiny = fee_policy(1, "USDT", 0);
        assert_eq!(tiny["fee_units"], "1");
        assert_eq!(tiny["service_fee_units"], "1");
        assert_eq!(tiny["connection_fee_units"], "0");
        assert_eq!(tiny["net_units"], "1");
        assert_eq!(tiny["gross_units"], "2");
        let usdc = fee_policy(11_889_000, "USDC", 0);
        assert_eq!(usdc["asset"], "USDT");
        assert_eq!(usdc["basis_asset"], "USDC");
        assert_eq!(usdc["fee_units"], "356670");
        assert_eq!(
            usdc["conversion"],
            json!({"from": "USDC", "to": "USDT", "rate": "1"})
        );
        let policy = fee_policy(11_889_000, "USDT", 0);
        assert_eq!(policy["basis_units"], "11889000");
        assert_eq!(policy["fee_units"], "356670");
        assert_eq!(policy["net_units"], "11889000");
        assert_eq!(policy["gross_units"], "12245670");
        assert_eq!(policy["floor"], "0");
    }

    #[test]
    fn connection_fee_is_added_on_top_of_the_service_fee() {
        let policy = fee_policy(11_889_000, "USDT", 500_000);
        assert_eq!(policy["service_fee_units"], "356670");
        assert_eq!(policy["connection_fee_units"], "500000");
        assert_eq!(policy["fee_units"], "856670");
        assert_eq!(policy["net_units"], "11889000");
        assert_eq!(policy["gross_units"], "12745670");
    }
}
