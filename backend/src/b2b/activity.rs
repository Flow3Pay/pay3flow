//! Usage series and daily-limit meters for the merchant portal (§5.2, §5.3.2).
//!
//! Everything here reads the hourly `b2b_api_key_usage` buckets instead of raw
//! request logs, so the 90-day and all-time ranges stay cheap. Latency
//! percentiles are written by the rollup job; until it has run the series
//! still carries the exact average latency and reports `percentiles_pending`
//! so the portal can say so instead of drawing an empty chart.

use chrono::{DateTime, Duration, Timelike, Utc};
use deadpool_postgres::GenericClient;
use serde::{Deserialize, Serialize};
use tokio_postgres::Row;
use uuid::Uuid;

use super::keys::KeyEnv;
use super::portal::{require_project, MerchantOwner};
use super::{Error, Result, Service};

/// Portal period selector (§5.2). `24h` is bucketed per hour, everything else
/// per UTC day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Period {
    Day,
    Week,
    Month,
    Quarter,
    All,
}

impl Period {
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value.trim() {
            "24h" => Self::Day,
            "7d" => Self::Week,
            "30d" => Self::Month,
            "90d" => Self::Quarter,
            "all" => Self::All,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Day => "24h",
            Self::Week => "7d",
            Self::Month => "30d",
            Self::Quarter => "90d",
            Self::All => "all",
        }
    }

    pub fn bucket(self) -> Bucket {
        match self {
            Self::Day => Bucket::Hour,
            _ => Bucket::Day,
        }
    }

    /// How many buckets the window holds, or `None` for `all` (which starts at
    /// the first recorded bucket).
    fn buckets(self) -> Option<i64> {
        Some(match self {
            Self::Day => 24,
            Self::Week => 7,
            Self::Month => 30,
            Self::Quarter => 90,
            Self::All => return None,
        })
    }
}

/// Bucket granularity of a series.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bucket {
    Hour,
    Day,
}

impl Bucket {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hour => "hour",
            Self::Day => "day",
        }
    }

    pub fn step(self) -> Duration {
        match self {
            Self::Hour => Duration::hours(1),
            Self::Day => Duration::days(1),
        }
    }

    /// Floor a timestamp onto the bucket grid. Both grids are UTC, which is
    /// also the reset timezone of the daily limit (§5.3.2).
    pub fn truncate(self, at: DateTime<Utc>) -> DateTime<Utc> {
        let hour = match self {
            Self::Hour => at.hour(),
            Self::Day => 0,
        };
        at.date_naive()
            .and_hms_opt(hour, 0, 0)
            .expect("hour truncation is valid")
            .and_utc()
    }
}

/// Query string of both activity routes.
#[derive(Debug, Default, Deserialize)]
pub struct ActivityQuery {
    #[serde(default)]
    pub period: Option<String>,
    #[serde(default)]
    pub env: Option<String>,
}

/// One point of the requests/errors/latency series. `ok` is the 2xx/3xx
/// remainder, so the portal can stack the three status classes without
/// recomputing it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Point {
    pub bucket_start: DateTime<Utc>,
    pub requests: i64,
    pub ok: i64,
    pub errors_4xx: i64,
    pub errors_5xx: i64,
    pub latency_avg_ms: Option<i64>,
    pub latency_p50_ms: Option<i64>,
    pub latency_p95_ms: Option<i64>,
    /// The bucket is still being written to; the portal marks it as partial.
    pub partial: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Totals {
    pub requests: i64,
    pub ok: i64,
    pub errors_4xx: i64,
    pub errors_5xx: i64,
    pub latency_avg_ms: Option<i64>,
    pub latency_p95_ms: Option<i64>,
}

/// A key as the portal's keys table shows it: metadata, the daily meter and
/// the traffic it carried in the selected window. Never a secret.
#[derive(Debug, Clone, Serialize)]
pub struct KeyUsage {
    pub id: Uuid,
    pub name: String,
    pub prefix: String,
    pub env: String,
    pub status: String,
    pub scopes: Vec<String>,
    pub project_id: Uuid,
    pub project_name: String,
    pub daily_request_limit: i32,
    pub requests_today: i64,
    pub requests: i64,
    pub errors: i64,
    pub last_used_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ActivityView {
    pub period: &'static str,
    pub bucket: &'static str,
    /// Both the buckets and the daily limit reset in UTC (§5.3.2).
    pub timezone: &'static str,
    pub env: Option<String>,
    pub project_id: Option<Uuid>,
    pub from: DateTime<Utc>,
    pub to: DateTime<Utc>,
    pub generated_at: DateTime<Utc>,
    /// Newest bucket the rollup has written, for the freshness marker.
    pub latest_bucket: Option<DateTime<Utc>>,
    /// Traffic exists but no bucket carries percentiles yet.
    pub percentiles_pending: bool,
    pub totals: Totals,
    pub series: Vec<Point>,
    pub keys: Vec<KeyUsage>,
}

/// Raw aggregate of one bucket as the database returns it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Aggregate {
    bucket_start: DateTime<Utc>,
    requests: i64,
    errors_4xx: i64,
    errors_5xx: i64,
    latency_sum_ms: i64,
    p50_weighted_ms: i64,
    p50_requests: i64,
    latency_p95_ms: Option<i32>,
}

fn aggregate(row: &Row) -> Aggregate {
    Aggregate {
        bucket_start: row.get("bucket_start"),
        requests: row.get("requests"),
        errors_4xx: row.get("errors_4xx"),
        errors_5xx: row.get("errors_5xx"),
        latency_sum_ms: row.get("latency_sum_ms"),
        p50_weighted_ms: row.get("p50_weighted_ms"),
        p50_requests: row.get("p50_requests"),
        latency_p95_ms: row.get("latency_p95_ms"),
    }
}

fn mean(sum: i64, count: i64) -> Option<i64> {
    (count > 0).then(|| sum / count)
}

impl Aggregate {
    /// A day bucket folds 24 hourly rows: the average is exact, the median is
    /// request-weighted across the hours and p95 keeps the worst hour, so the
    /// tail is never smoothed away.
    fn point(&self, partial: bool) -> Point {
        Point {
            bucket_start: self.bucket_start,
            requests: self.requests,
            ok: (self.requests - self.errors_4xx - self.errors_5xx).max(0),
            errors_4xx: self.errors_4xx,
            errors_5xx: self.errors_5xx,
            latency_avg_ms: mean(self.latency_sum_ms, self.requests),
            latency_p50_ms: mean(self.p50_weighted_ms, self.p50_requests),
            latency_p95_ms: self.latency_p95_ms.map(i64::from),
            partial,
        }
    }
}

fn empty_point(bucket_start: DateTime<Utc>, partial: bool) -> Point {
    Point {
        bucket_start,
        requests: 0,
        ok: 0,
        errors_4xx: 0,
        errors_5xx: 0,
        latency_avg_ms: None,
        latency_p50_ms: None,
        latency_p95_ms: None,
        partial,
    }
}

/// Expand the aggregates onto a gap-free bucket grid so the chart draws zeros
/// instead of skipping quiet hours. `current` is the bucket still being
/// written to.
fn series(
    aggregates: &[Aggregate],
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    bucket: Bucket,
    current: DateTime<Utc>,
) -> Vec<Point> {
    let mut points = Vec::new();
    let mut at = from;
    let mut next = aggregates.iter().peekable();
    while at < to {
        let partial = at == current;
        match next.peek() {
            Some(aggregate) if aggregate.bucket_start == at => {
                points.push(aggregate.point(partial));
                next.next();
            }
            _ => points.push(empty_point(at, partial)),
        }
        at += bucket.step();
    }
    points
}

fn totals(aggregates: &[Aggregate]) -> Totals {
    let mut totals = Totals {
        requests: 0,
        ok: 0,
        errors_4xx: 0,
        errors_5xx: 0,
        latency_avg_ms: None,
        latency_p95_ms: None,
    };
    let mut latency_sum = 0i64;
    for aggregate in aggregates {
        totals.requests += aggregate.requests;
        totals.errors_4xx += aggregate.errors_4xx;
        totals.errors_5xx += aggregate.errors_5xx;
        latency_sum += aggregate.latency_sum_ms;
        totals.latency_p95_ms = totals
            .latency_p95_ms
            .max(aggregate.latency_p95_ms.map(i64::from));
    }
    totals.ok = (totals.requests - totals.errors_4xx - totals.errors_5xx).max(0);
    totals.latency_avg_ms = mean(latency_sum, totals.requests);
    totals
}

fn key_usage(row: Row) -> KeyUsage {
    KeyUsage {
        id: row.get("id"),
        name: row.get("name"),
        prefix: row.get("prefix"),
        env: row.get("env"),
        status: row.get("status"),
        scopes: row.get("scopes"),
        project_id: row.get("project_id"),
        project_name: row.get("project_name"),
        daily_request_limit: row.get("daily_request_limit"),
        requests_today: row.get("requests_today"),
        requests: row.get("requests"),
        errors: row.get("errors"),
        last_used_at: row.get("last_used_at"),
    }
}

/// Shared filter of every statement below: the merchant's own projects, one
/// project when asked for, and one environment when asked for.
const SCOPE: &str = "FROM b2b_api_key_usage u \
     JOIN b2b_api_keys k ON k.id = u.key_id \
     JOIN b2b_projects p ON p.id = k.project_id \
     WHERE p.merchant_id = $1 AND p.status = 'active' \
       AND ($2::uuid IS NULL OR p.id = $2) \
       AND ($3::text IS NULL OR k.env = $3)";

fn env_filter(env: Option<&str>) -> Result<Option<String>> {
    match env.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok(None),
        Some(value) => Ok(Some(
            KeyEnv::parse(value)
                .ok_or_else(|| Error::Invalid("env must be `test` or `live`".into()))?
                .as_str()
                .to_string(),
        )),
    }
}

impl Service {
    /// `GET /api/b2b/activity` and `GET /api/b2b/projects/:id/activity`.
    pub(crate) async fn activity(
        &self,
        owner: MerchantOwner,
        project_id: Option<Uuid>,
        query: &ActivityQuery,
    ) -> Result<ActivityView> {
        let period = Period::parse(query.period.as_deref().unwrap_or("7d"))
            .ok_or_else(|| Error::Invalid("period must be 24h, 7d, 30d, 90d or all".into()))?;
        let env = env_filter(query.env.as_deref())?;
        let bucket = period.bucket();
        let now = Utc::now();
        let merchant_id = owner.id;
        let client = self.client().await?;
        if let Some(project_id) = project_id {
            require_project(&client, merchant_id, project_id).await?;
        }

        let current = bucket.truncate(now);
        let to = current + bucket.step();
        let from = match period.buckets() {
            Some(buckets) => to - bucket.step() * i32::try_from(buckets).unwrap_or(i32::MAX),
            None => {
                let earliest: Option<DateTime<Utc>> = client
                    .query_one(
                        &format!("SELECT MIN(u.bucket_start) AS earliest {SCOPE}"),
                        &[&merchant_id, &project_id, &env],
                    )
                    .await?
                    .get("earliest");
                earliest.map(|at| bucket.truncate(at)).unwrap_or(current)
            }
        };

        let aggregates: Vec<Aggregate> = client
            .query(
                &format!(
                    "SELECT date_trunc($4::text, u.bucket_start) AS bucket_start, \
                        COALESCE(SUM(u.requests), 0)::bigint AS requests, \
                        COALESCE(SUM(u.errors_4xx), 0)::bigint AS errors_4xx, \
                        COALESCE(SUM(u.errors_5xx), 0)::bigint AS errors_5xx, \
                        COALESCE(SUM(u.latency_sum_ms), 0)::bigint AS latency_sum_ms, \
                        COALESCE(SUM(u.requests * u.latency_p50_ms) \
                            FILTER (WHERE u.latency_p50_ms IS NOT NULL), 0)::bigint \
                            AS p50_weighted_ms, \
                        COALESCE(SUM(u.requests) \
                            FILTER (WHERE u.latency_p50_ms IS NOT NULL), 0)::bigint \
                            AS p50_requests, \
                        MAX(u.latency_p95_ms) AS latency_p95_ms \
                     {SCOPE} AND u.bucket_start >= $5 AND u.bucket_start < $6 \
                     GROUP BY 1 ORDER BY 1"
                ),
                &[
                    &merchant_id,
                    &project_id,
                    &env,
                    &bucket.as_str(),
                    &from,
                    &to,
                ],
            )
            .await?
            .iter()
            .map(aggregate)
            .collect();

        let latest_bucket: Option<DateTime<Utc>> = client
            .query_one(
                &format!("SELECT MAX(u.bucket_start) AS latest {SCOPE}"),
                &[&merchant_id, &project_id, &env],
            )
            .await?
            .get("latest");

        let (day_start, day_end) = super::keys::utc_day_bounds(now);
        let keys = client
            .query(
                "SELECT k.id, k.name, k.prefix, k.env, k.status, k.scopes, \
                    k.daily_request_limit, k.last_used_at, \
                    p.id AS project_id, p.name AS project_name, \
                    COALESCE((SELECT SUM(u.requests) FROM b2b_api_key_usage u \
                        WHERE u.key_id = k.id AND u.bucket_start >= $4 \
                          AND u.bucket_start < $5), 0)::bigint AS requests_today, \
                    COALESCE((SELECT SUM(u.requests) FROM b2b_api_key_usage u \
                        WHERE u.key_id = k.id AND u.bucket_start >= $6 \
                          AND u.bucket_start < $7), 0)::bigint AS requests, \
                    COALESCE((SELECT SUM(u.errors_4xx + u.errors_5xx) FROM b2b_api_key_usage u \
                        WHERE u.key_id = k.id AND u.bucket_start >= $6 \
                          AND u.bucket_start < $7), 0)::bigint AS errors \
                 FROM b2b_api_keys k JOIN b2b_projects p ON p.id = k.project_id \
                 WHERE p.merchant_id = $1 AND p.status = 'active' \
                   AND ($2::uuid IS NULL OR p.id = $2) \
                   AND ($3::text IS NULL OR k.env = $3) \
                 ORDER BY k.status, k.created_at DESC, k.id",
                &[
                    &merchant_id,
                    &project_id,
                    &env,
                    &day_start,
                    &day_end,
                    &from,
                    &to,
                ],
            )
            .await?
            .into_iter()
            .map(key_usage)
            .collect();

        let totals = totals(&aggregates);
        Ok(ActivityView {
            period: period.as_str(),
            bucket: bucket.as_str(),
            timezone: "UTC",
            env,
            project_id,
            from,
            to,
            generated_at: now,
            latest_bucket,
            percentiles_pending: totals.requests > 0 && totals.latency_p95_ms.is_none(),
            series: series(&aggregates, from, to, bucket, current),
            totals,
            keys,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(value: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(value)
            .expect("timestamp")
            .with_timezone(&Utc)
    }

    fn sample(bucket_start: &str, requests: i64, p50: Option<i32>, p95: Option<i32>) -> Aggregate {
        Aggregate {
            bucket_start: at(bucket_start),
            requests,
            errors_4xx: 1,
            errors_5xx: 1,
            latency_sum_ms: requests * 20,
            p50_weighted_ms: p50.map_or(0, |value| requests * i64::from(value)),
            p50_requests: p50.map_or(0, |_| requests),
            latency_p95_ms: p95,
        }
    }

    #[test]
    fn period_parses_the_portal_selector() {
        for period in [
            Period::Day,
            Period::Week,
            Period::Month,
            Period::Quarter,
            Period::All,
        ] {
            assert_eq!(Period::parse(period.as_str()), Some(period));
        }
        assert_eq!(Period::parse("1y"), None);
        assert_eq!(Period::Day.bucket(), Bucket::Hour);
        assert_eq!(Period::All.bucket(), Bucket::Day);
    }

    #[test]
    fn buckets_truncate_onto_their_utc_grid() {
        let now = at("2026-12-10T15:42:07Z");
        assert_eq!(Bucket::Hour.truncate(now), at("2026-12-10T15:00:00Z"));
        assert_eq!(Bucket::Day.truncate(now), at("2026-12-10T00:00:00Z"));
    }

    #[test]
    fn series_fills_quiet_buckets_and_marks_the_current_one() {
        let current = at("2026-12-10T02:00:00Z");
        let points = series(
            &[sample("2026-12-10T00:00:00Z", 10, None, None)],
            at("2026-12-10T00:00:00Z"),
            at("2026-12-10T03:00:00Z"),
            Bucket::Hour,
            current,
        );
        assert_eq!(points.len(), 3);
        assert_eq!(points[0].requests, 10);
        assert_eq!(points[0].ok, 8);
        assert_eq!(points[0].latency_avg_ms, Some(20));
        assert_eq!(points[1], empty_point(at("2026-12-10T01:00:00Z"), false));
        assert!(points[2].partial);
        assert_eq!(points[2].requests, 0);
    }

    #[test]
    fn day_buckets_weight_p50_and_keep_the_worst_p95() {
        let aggregates = [
            sample("2026-12-09T00:00:00Z", 30, Some(100), Some(400)),
            sample("2026-12-10T00:00:00Z", 10, Some(200), Some(900)),
        ];
        let totals = totals(&aggregates);
        assert_eq!(totals.requests, 40);
        assert_eq!(totals.errors_4xx, 2);
        assert_eq!(totals.ok, 36);
        assert_eq!(totals.latency_avg_ms, Some(20));
        assert_eq!(totals.latency_p95_ms, Some(900));
        let merged = Aggregate {
            bucket_start: at("2026-12-07T00:00:00Z"),
            requests: 40,
            errors_4xx: 0,
            errors_5xx: 0,
            latency_sum_ms: 800,
            p50_weighted_ms: 30 * 100 + 10 * 200,
            p50_requests: 40,
            latency_p95_ms: Some(900),
        };
        assert_eq!(merged.point(false).latency_p50_ms, Some(125));
        assert_eq!(merged.point(false).latency_p95_ms, Some(900));
    }

    #[test]
    fn latency_is_absent_rather_than_zero_without_traffic() {
        let point = sample("2026-12-10T00:00:00Z", 0, None, None).point(false);
        assert_eq!(point.latency_avg_ms, None);
        assert_eq!(point.latency_p50_ms, None);
        assert_eq!(totals(&[]).latency_avg_ms, None);
    }

    #[test]
    fn env_filter_accepts_only_the_two_environments() {
        assert_eq!(env_filter(None).unwrap(), None);
        assert_eq!(env_filter(Some("")).unwrap(), None);
        assert_eq!(env_filter(Some("live")).unwrap(), Some("live".into()));
        assert!(env_filter(Some("staging")).is_err());
    }
}
