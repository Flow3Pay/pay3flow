use anyhow::{Context, Result};
use tokio_postgres::Transaction;
use uuid::Uuid;

use crate::exchange::{ExchangeOrder, Minor};

use pay3flow_runtime::COMMISSION_BPS;
const BPS_DENOMINATOR: Minor = 10_000;
/// Calculate a direct-referral reward without ever allocating more than the
/// underlying service fee. Fractional minor units are intentionally rounded
/// down because commissions cannot be represented below one minor unit.
pub fn commission_amount(service_fee_minor: Minor) -> Minor {
    let service_fee_minor = service_fee_minor.max(0);
    let commission_bps = Minor::from(COMMISSION_BPS);
    (service_fee_minor / BPS_DENOMINATOR) * commission_bps
        + ((service_fee_minor % BPS_DENOMINATOR) * commission_bps) / BPS_DENOMINATOR
}

/// Credit the direct referrer for a completed exchange within the caller's
/// completion transaction. The unique order constraint makes retries safe.
pub async fn credit_completed_exchange(
    tx: &Transaction<'_>,
    order: &ExchangeOrder,
) -> Result<bool> {
    let amount_minor = commission_amount(order.pay3flow_fee_minor);
    if amount_minor == 0 {
        return Ok(false);
    }

    let referrer_user_id = tx
        .query_opt(
            "SELECT referred_by_user_id FROM users WHERE id = $1",
            &[&order.user_id],
        )
        .await?
        .context("completed exchange user not found")?
        .get::<_, Option<Uuid>>(0);
    let Some(referrer_user_id) = referrer_user_id else {
        return Ok(false);
    };

    let inserted = tx
        .query_opt(
            r#"
INSERT INTO referral_commissions
    (referrer_user_id, referred_user_id, order_id, service_fee_minor,
     commission_bps, amount_minor, currency)
VALUES ($1, $2, $3, $4, $5, $6, $7)
ON CONFLICT (order_id) DO NOTHING
RETURNING id
"#,
            &[
                &referrer_user_id,
                &order.user_id,
                &order.id,
                &order.pay3flow_fee_minor,
                &COMMISSION_BPS,
                &amount_minor,
                &order.pay3flow_fee_currency,
            ],
        )
        .await?;
    Ok(inserted.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commission_is_ten_percent_rounded_down_to_minor_units() {
        let cases = [
            (0, 0),
            (1, 0),
            (9, 0),
            (10, 1),
            (99, 9),
            (100, 10),
            (12_345, 1_234),
        ];
        for (fee, expected) in cases {
            assert_eq!(commission_amount(fee), expected, "fee: {fee}");
        }
    }

    #[test]
    fn negative_fee_cannot_create_a_commission() {
        assert_eq!(commission_amount(-100), 0);
    }

    #[test]
    fn commission_math_does_not_overflow_for_large_fees() {
        assert_eq!(commission_amount(Minor::MAX), Minor::MAX / 10);
    }
}
