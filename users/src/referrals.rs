use crate::db::DbPool;
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use pay3flow_runtime::COMMISSION_BPS;
use serde::Serialize;
use uuid::Uuid;
type Minor = i64;
const RECENT_COMMISSION_LIMIT: i64 = 50;

#[derive(Debug, Clone, Serialize)]
pub struct ReferralBalance {
    pub currency: String,
    pub available_minor: Minor,
    pub paid_minor: Minor,
    pub total_earned_minor: Minor,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReferralCommission {
    pub id: Uuid,
    pub referred_user_id: Uuid,
    pub order_id: Uuid,
    pub service_fee_minor: Minor,
    pub commission_bps: i32,
    pub amount_minor: Minor,
    pub currency: String,
    pub status: String,
    pub created_at: DateTime<Utc>,
    pub paid_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReferralProfile {
    pub referral_code: String,
    pub commission_bps: i32,
    pub direct_referrals: i64,
    pub network_size: i64,
    pub balances: Vec<ReferralBalance>,
    pub recent_commissions: Vec<ReferralCommission>,
}

pub async fn profile(pool: &DbPool, user_id: &Uuid) -> Result<ReferralProfile> {
    let client = pool.get().await?;
    let overview = client
        .query_opt(
            r#"
WITH RECURSIVE network(id) AS (
    SELECT id FROM users WHERE referred_by_user_id = $1
    UNION
    SELECT child.id
    FROM users child
    JOIN network parent ON child.referred_by_user_id = parent.id
)
SELECT u.referral_code,
       (SELECT COUNT(*)::BIGINT FROM users WHERE referred_by_user_id = $1),
       (SELECT COUNT(*)::BIGINT FROM network)
FROM users u
WHERE u.id = $1
"#,
            &[user_id],
        )
        .await?
        .context("referral profile user not found")?;

    let balances = client
        .query(
            r#"
SELECT currency,
       COALESCE(SUM(amount_minor) FILTER (WHERE status = 'available'), 0)::BIGINT,
       COALESCE(SUM(amount_minor) FILTER (WHERE status = 'paid'), 0)::BIGINT,
       COALESCE(SUM(amount_minor) FILTER (WHERE status IN ('available', 'paid')), 0)::BIGINT
FROM referral_commissions
WHERE referrer_user_id = $1
GROUP BY currency
ORDER BY currency
"#,
            &[user_id],
        )
        .await?
        .into_iter()
        .map(|row| ReferralBalance {
            currency: row.get(0),
            available_minor: row.get(1),
            paid_minor: row.get(2),
            total_earned_minor: row.get(3),
        })
        .collect();

    let recent_commissions = client
        .query(
            r#"
SELECT id, referred_user_id, order_id, service_fee_minor, commission_bps,
       amount_minor, currency, status, created_at, paid_at
FROM referral_commissions
WHERE referrer_user_id = $1
ORDER BY created_at DESC
LIMIT $2
"#,
            &[user_id, &RECENT_COMMISSION_LIMIT],
        )
        .await?
        .into_iter()
        .map(|row| ReferralCommission {
            id: row.get(0),
            referred_user_id: row.get(1),
            order_id: row.get(2),
            service_fee_minor: row.get(3),
            commission_bps: row.get(4),
            amount_minor: row.get(5),
            currency: row.get(6),
            status: row.get(7),
            created_at: row.get(8),
            paid_at: row.get(9),
        })
        .collect();

    Ok(ReferralProfile {
        referral_code: overview.get(0),
        commission_bps: COMMISSION_BPS,
        direct_referrals: overview.get(1),
        network_size: overview.get(2),
        balances,
        recent_commissions,
    })
}
