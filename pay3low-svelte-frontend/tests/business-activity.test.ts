import assert from "node:assert/strict";
import test from "node:test";

import {
  bucketLabel,
  errorShare,
  formatCount,
  formatLatency,
  formatShare,
  formatTimestamp,
  freshness,
  isActivityPeriod,
  latencyLines,
  limitMeter,
  requestColumns,
  type Activity,
  type ActivityPoint,
  type KeyUsage,
} from "../src/lib/business/activity.ts";

const point = (overrides: Partial<ActivityPoint> = {}): ActivityPoint => ({
  bucket_start: "2026-12-10T00:00:00Z",
  requests: 0,
  ok: 0,
  errors_4xx: 0,
  errors_5xx: 0,
  latency_avg_ms: null,
  latency_p50_ms: null,
  latency_p95_ms: null,
  partial: false,
  ...overrides,
});

const key = (overrides: Partial<KeyUsage> = {}): KeyUsage => ({
  id: "6f2a2a3c-0000-4000-8000-000000000001",
  name: "Checkout",
  prefix: "sk_test_abcdefgh",
  env: "test",
  status: "active",
  scopes: ["orders:write"],
  project_id: "6f2a2a3c-0000-4000-8000-000000000002",
  project_name: "Storefront",
  daily_request_limit: 0,
  requests_today: 0,
  requests: 0,
  errors: 0,
  last_used_at: null,
  ...overrides,
});

test("request columns stack status classes against the tallest bucket", () => {
  const columns = requestColumns([
    point({ bucket_start: "2026-12-10T00:00:00Z", requests: 100, ok: 80, errors_4xx: 15, errors_5xx: 5 }),
    point({ bucket_start: "2026-12-10T01:00:00Z", requests: 50, ok: 50, partial: true }),
  ]);
  assert.deepEqual(
    columns[0].segments.map(segment => [segment.key, segment.value, segment.share]),
    [["ok", 80, 0.8], ["errors_4xx", 15, 0.15], ["errors_5xx", 5, 0.05]],
  );
  assert.deepEqual(columns[1].segments.map(segment => segment.share), [0.5, 0, 0]);
  assert.equal(columns[1].partial, true);
});

test("an empty window stacks to zero instead of dividing by zero", () => {
  const [column] = requestColumns([point()]);
  assert.deepEqual(column.segments.map(segment => segment.share), [0, 0, 0]);
  assert.deepEqual(requestColumns([]), []);
});

test("latency falls back to the exact average until the rollup writes percentiles", () => {
  const pending = latencyLines([point({ requests: 4, ok: 4, latency_avg_ms: 120 })]);
  assert.equal(pending.percentiles, false);
  assert.deepEqual(pending.p50, []);
  assert.deepEqual(pending.p95, []);
  assert.deepEqual(pending.average, [{ bucket_start: "2026-12-10T00:00:00Z", value: 120 }]);
  assert.equal(pending.ceiling, 120);

  const rolled = latencyLines([
    point({ requests: 4, latency_avg_ms: 120, latency_p50_ms: 100, latency_p95_ms: 480 }),
  ]);
  assert.equal(rolled.percentiles, true);
  assert.deepEqual(rolled.p95, [{ bucket_start: "2026-12-10T00:00:00Z", value: 480 }]);
  assert.equal(rolled.ceiling, 480);
  assert.equal(latencyLines([]).ceiling, 1);
});

test("error share and totals formatting stay honest about zero traffic", () => {
  const totals = { requests: 200, ok: 180, errors_4xx: 16, errors_5xx: 4, latency_avg_ms: 90, latency_p95_ms: null };
  assert.equal(errorShare(totals), 0.1);
  assert.equal(formatShare(errorShare(totals)), "10.0%");
  assert.equal(errorShare({ ...totals, requests: 0, ok: 0, errors_4xx: 0, errors_5xx: 0 }), 0);
  assert.equal(formatCount(12345), "12,345");
  assert.equal(formatLatency(null), "—");
  assert.equal(formatLatency(90), "90 ms");
  assert.equal(formatLatency(1500), "1.5 s");
  assert.equal(formatLatency(12_000), "12 s");
});

test("limit meters mark unlimited, near and exhausted keys", () => {
  assert.deepEqual(limitMeter(key({ requests_today: 40 })), {
    used: 40, limit: 0, remaining: null, share: 0, state: "unlimited",
  });
  assert.deepEqual(limitMeter(key({ daily_request_limit: 100, requests_today: 40 })), {
    used: 40, limit: 100, remaining: 60, share: 0.4, state: "within",
  });
  assert.equal(limitMeter(key({ daily_request_limit: 100, requests_today: 80 })).state, "near");
  assert.deepEqual(limitMeter(key({ daily_request_limit: 100, requests_today: 140 })), {
    used: 140, limit: 100, remaining: 0, share: 1, state: "exhausted",
  });
});

test("bucket labels and timestamps stay in UTC", () => {
  assert.equal(bucketLabel("2026-12-10T07:00:00Z", "hour"), "07:00");
  assert.equal(bucketLabel("2026-12-10T00:00:00Z", "day"), "10.12");
  assert.equal(bucketLabel("not-a-date", "day"), "not-a-date");
  assert.equal(formatTimestamp("2026-12-10T07:42:11Z"), "2026-12-10 07:42 UTC");
  assert.equal(formatTimestamp(null), "—");
});

test("freshness reports the rollup lag and flags a stale aggregation", () => {
  const activity = (latest: string | null, generated: string): Activity => ({
    period: "7d",
    bucket: "day",
    timezone: "UTC",
    env: null,
    project_id: null,
    from: "2026-12-04T00:00:00Z",
    to: "2026-12-11T00:00:00Z",
    generated_at: generated,
    latest_bucket: latest,
    percentiles_pending: true,
    totals: { requests: 0, ok: 0, errors_4xx: 0, errors_5xx: 0, latency_avg_ms: null, latency_p95_ms: null },
    series: [],
    keys: [],
  });
  assert.deepEqual(freshness(activity("2026-12-10T07:00:00Z", "2026-12-10T07:30:00Z")), {
    minutes: 30, stale: false,
  });
  assert.deepEqual(freshness(activity("2026-12-10T01:00:00Z", "2026-12-10T07:30:00Z")), {
    minutes: 390, stale: true,
  });
  assert.deepEqual(freshness(activity(null, "2026-12-10T07:30:00Z")), { minutes: null, stale: false });
});

test("only the portal's five periods are accepted", () => {
  assert.equal(isActivityPeriod("24h"), true);
  assert.equal(isActivityPeriod("all"), true);
  assert.equal(isActivityPeriod("1y"), false);
  assert.equal(isActivityPeriod(undefined), false);
});
