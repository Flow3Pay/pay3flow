/**
 * Portal usage model: the shapes `GET /api/b2b/activity` returns and the pure
 * helpers the Activity page and the keys table draw from them. Everything here
 * is deliberately free of Svelte and `fetch` so the maths is unit-tested.
 */

export const ACTIVITY_PERIODS = ["24h", "7d", "30d", "90d", "all"] as const;
export type ActivityPeriod = (typeof ACTIVITY_PERIODS)[number];
export const ACTIVITY_PERIOD_LABELS: Record<ActivityPeriod, string> = {
  "24h": "24 hours",
  "7d": "7 days",
  "30d": "30 days",
  "90d": "90 days",
  all: "All time",
};

export type StatusClass = "ok" | "errors_4xx" | "errors_5xx";
export const STATUS_CLASSES: { key: StatusClass; label: string }[] = [
  { key: "ok", label: "2xx/3xx" },
  { key: "errors_4xx", label: "4xx" },
  { key: "errors_5xx", label: "5xx" },
];

export interface ActivityPoint {
  bucket_start: string;
  requests: number;
  ok: number;
  errors_4xx: number;
  errors_5xx: number;
  latency_avg_ms: number | null;
  latency_p50_ms: number | null;
  latency_p95_ms: number | null;
  partial: boolean;
}

export interface ActivityTotals {
  requests: number;
  ok: number;
  errors_4xx: number;
  errors_5xx: number;
  latency_avg_ms: number | null;
  latency_p95_ms: number | null;
}

export interface KeyUsage {
  id: string;
  name: string;
  prefix: string;
  env: string;
  status: string;
  scopes: string[];
  project_id: string;
  project_name: string;
  daily_request_limit: number;
  requests_today: number;
  requests: number;
  errors: number;
  last_used_at: string | null;
}

export interface Activity {
  period: ActivityPeriod;
  bucket: "hour" | "day";
  timezone: string;
  env: string | null;
  project_id: string | null;
  from: string;
  to: string;
  generated_at: string;
  latest_bucket: string | null;
  percentiles_pending: boolean;
  totals: ActivityTotals;
  series: ActivityPoint[];
  keys: KeyUsage[];
}

export const isActivityPeriod = (value: unknown): value is ActivityPeriod =>
  ACTIVITY_PERIODS.includes(value as ActivityPeriod);

/** One stacked column of the requests chart, in status-class order. */
export interface RequestColumn {
  bucket_start: string;
  requests: number;
  partial: boolean;
  segments: { key: StatusClass; label: string; value: number; share: number }[];
}

/**
 * Stack the three status classes per bucket. Shares are of the chart's tallest
 * column, so the columns stay comparable; an empty window yields zero shares
 * rather than a divide by zero.
 */
export function requestColumns(series: ActivityPoint[]): RequestColumn[] {
  const tallest = Math.max(0, ...series.map(point => point.requests));
  return series.map(point => ({
    bucket_start: point.bucket_start,
    requests: point.requests,
    partial: point.partial,
    segments: STATUS_CLASSES.map(({ key, label }) => ({
      key,
      label,
      value: point[key],
      share: tallest > 0 ? point[key] / tallest : 0,
    })),
  }));
}

/** Latency line in milliseconds: percentiles when the rollup wrote them, the exact mean otherwise. */
export function latencyLines(series: ActivityPoint[]) {
  const line = (pick: (point: ActivityPoint) => number | null) =>
    series.map(point => ({ bucket_start: point.bucket_start, value: pick(point) }));
  const percentiles = series.some(point => point.latency_p95_ms !== null);
  return {
    percentiles,
    average: line(point => point.latency_avg_ms),
    p50: percentiles ? line(point => point.latency_p50_ms) : [],
    p95: percentiles ? line(point => point.latency_p95_ms) : [],
    ceiling: Math.max(
      1,
      ...series.flatMap(point => [point.latency_avg_ms ?? 0, point.latency_p95_ms ?? 0]),
    ),
  };
}

/** Share of failed requests in the window, as a 0–1 ratio. */
export function errorShare(totals: ActivityTotals) {
  return totals.requests > 0 ? (totals.errors_4xx + totals.errors_5xx) / totals.requests : 0;
}

export type MeterState = "unlimited" | "within" | "near" | "exhausted";

/**
 * Today's requests against the key's daily limit (§5.3.2), for the meters.
 * Takes only the two fields it needs, so the keys table on the project page
 * can pass a portal token row straight in.
 */
export function limitMeter(key: Pick<KeyUsage, "daily_request_limit" | "requests_today">): {
  used: number;
  limit: number;
  remaining: number | null;
  share: number;
  state: MeterState;
} {
  if (key.daily_request_limit <= 0) {
    return { used: key.requests_today, limit: 0, remaining: null, share: 0, state: "unlimited" };
  }
  const share = Math.min(1, key.requests_today / key.daily_request_limit);
  return {
    used: key.requests_today,
    limit: key.daily_request_limit,
    remaining: Math.max(0, key.daily_request_limit - key.requests_today),
    share,
    state: share >= 1 ? "exhausted" : share >= 0.8 ? "near" : "within",
  };
}

const counts = new Intl.NumberFormat("en-US");

export const formatCount = (value: number) => counts.format(value);

export const formatShare = (value: number) =>
  `${(value * 100).toFixed(value > 0 && value < 0.001 ? 3 : 1)}%`;

export function formatLatency(value: number | null) {
  if (value === null) return "—";
  return value >= 1000 ? `${(value / 1000).toFixed(value >= 10_000 ? 0 : 1)} s` : `${value} ms`;
}

/** Axis and tooltip label for a bucket, always in the reported timezone (UTC). */
export function bucketLabel(bucketStart: string, bucket: "hour" | "day") {
  const at = new Date(bucketStart);
  if (Number.isNaN(at.getTime())) return bucketStart;
  return bucket === "hour"
    ? `${String(at.getUTCHours()).padStart(2, "0")}:00`
    : `${String(at.getUTCDate()).padStart(2, "0")}.${String(at.getUTCMonth() + 1).padStart(2, "0")}`;
}

export function formatTimestamp(value: string | null) {
  if (!value) return "—";
  const at = new Date(value);
  if (Number.isNaN(at.getTime())) return value;
  const date = at.toISOString();
  return `${date.slice(0, 10)} ${date.slice(11, 16)} UTC`;
}

/** How old the newest written bucket is, and whether that counts as stale. */
export function freshness(activity: Activity): { minutes: number | null; stale: boolean } {
  if (!activity.latest_bucket) return { minutes: null, stale: false };
  const written = new Date(activity.latest_bucket).getTime();
  const generated = new Date(activity.generated_at).getTime();
  if (Number.isNaN(written) || Number.isNaN(generated)) return { minutes: null, stale: false };
  const minutes = Math.max(0, Math.round((generated - written) / 60_000));
  // Buckets are hourly, so the newest one is at most an hour behind; past two
  // hours the rollup has not run and the page says so instead of showing
  // silently old numbers (§5.2).
  return { minutes, stale: minutes > 120 };
}

export async function fetchActivity(
  period: ActivityPeriod,
  options: { projectId?: string; signal?: AbortSignal } = {},
): Promise<Activity> {
  const resource = options.projectId ? `projects/${options.projectId}/activity` : "activity";
  const response = await fetch(`/business/api/${resource}?period=${period}`, { signal: options.signal });
  if (!response.ok) {
    const failure = await response.json().catch(() => null);
    throw new Error(failure?.error ?? "Pay3Flow could not load usage activity. Try again.");
  }
  return response.json() as Promise<Activity>;
}
