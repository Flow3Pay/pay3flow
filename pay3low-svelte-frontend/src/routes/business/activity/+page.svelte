<script lang="ts">
  import { onMount } from "svelte";
  import LatencyChart from "$lib/components/business/LatencyChart.svelte";
  import RequestsChart from "$lib/components/business/RequestsChart.svelte";
  import {
    ACTIVITY_PERIODS,
    ACTIVITY_PERIOD_LABELS,
    errorShare,
    fetchActivity,
    formatCount,
    formatLatency,
    formatShare,
    formatTimestamp,
    freshness,
    latencyLines,
    limitMeter,
    requestColumns,
    type Activity,
    type ActivityPeriod,
    type KeyUsage,
  } from "$lib/business/activity";
  import type { PageData } from "./$types";

  export let data: PageData;

  let period: ActivityPeriod = "7d";
  let activity: Activity | undefined;
  let loading = data.signedIn;
  let message = "";
  let inflight: AbortController | undefined;

  const scopeLabels: Record<string, string> = {
    "orders:write": "Checkouts",
    "orders:read": "Transfers",
  };

  async function load(next: ActivityPeriod) {
    period = next;
    loading = true;
    message = "";
    inflight?.abort();
    const controller = new AbortController();
    inflight = controller;
    try {
      activity = await fetchActivity(next, { signal: controller.signal });
    } catch (error) {
      if (controller.signal.aborted) return;
      message = error instanceof Error ? error.message : "Pay3Flow could not load usage activity.";
    } finally {
      if (!controller.signal.aborted) loading = false;
    }
  }

  onMount(() => {
    if (data.signedIn) void load(period);
    return () => inflight?.abort();
  });

  $: columns = activity ? requestColumns(activity.series) : [];
  $: ceiling = Math.max(1, ...columns.map(column => column.requests));
  $: latency = activity ? latencyLines(activity.series) : undefined;
  $: latencySeries =
    latency && latency.percentiles
      ? [
          { label: "p50", tone: "average" as const, points: latency.p50 },
          { label: "p95", tone: "tail" as const, points: latency.p95 },
        ]
      : [{ label: "Average", tone: "average" as const, points: latency?.average ?? [] }];
  $: lag = activity ? freshness(activity) : { minutes: null, stale: false };
  $: activeKeys = (activity?.keys ?? []).filter(key => key.status === "active");
  $: metered = activeKeys.filter(key => key.daily_request_limit > 0);

  const meterLabel = (key: KeyUsage) => {
    const meter = limitMeter(key);
    return meter.state === "unlimited"
      ? `${formatCount(meter.used)} · no limit`
      : `${formatCount(meter.used)} / ${formatCount(meter.limit)}`;
  };
</script>

<svelte:head>
  <title>B2B Activity | Pay3Flow</title>
  <meta name="robots" content="noindex, nofollow" />
</svelte:head>

<div class="heading">
  <div>
    <h1>Activity</h1>
    <p class="lede">Authenticated API traffic of your project keys, aggregated from hourly usage buckets.</p>
  </div>
  <div class="context">
    <span class="badge">Test environment</span>
    <span class="badge quiet">UTC</span>
  </div>
</div>

{#if !data.signedIn}
  <section class="panel">
    <h2>Sign in to see usage</h2>
    <p>Activity covers the keys of your own projects, so it needs a merchant session.</p>
    <a class="button primary" href="/business/projects">Go to Projects to sign in</a>
  </section>
{:else}
  <div class="periods" role="group" aria-label="Period">
    {#each ACTIVITY_PERIODS as value}
      <button
        type="button"
        class:current={period === value}
        aria-pressed={period === value}
        disabled={loading && period !== value}
        on:click={() => load(value)}
      >{ACTIVITY_PERIOD_LABELS[value]}</button>
    {/each}
  </div>

  {#if message}
    <section class="panel">
      <p class="error" role="alert">{message}</p>
      <button type="button" class="button secondary" on:click={() => load(period)}>Try again</button>
    </section>
  {:else if loading && !activity}
    <section class="panel"><p role="status">Loading usage…</p></section>
  {:else if activity}
    {@const totals = activity.totals}
    <section class="kpis" aria-label="Period totals" aria-busy={loading}>
      <article class="panel kpi">
        <p class="kpiLabel">Requests</p>
        <strong>{formatCount(totals.requests)}</strong>
        <p class="kpiHint">{ACTIVITY_PERIOD_LABELS[period]}</p>
      </article>
      <article class="panel kpi">
        <p class="kpiLabel">Errors</p>
        <strong>{formatShare(errorShare(totals))}</strong>
        <p class="kpiHint">{formatCount(totals.errors_4xx)} · 4xx &nbsp; {formatCount(totals.errors_5xx)} · 5xx</p>
      </article>
      <article class="panel kpi">
        <p class="kpiLabel">Average latency</p>
        <strong>{formatLatency(totals.latency_avg_ms)}</strong>
        <p class="kpiHint">p95 {formatLatency(totals.latency_p95_ms)}</p>
      </article>
      <article class="panel kpi">
        <p class="kpiLabel">Active keys</p>
        <strong>{formatCount(activeKeys.length)}</strong>
        <p class="kpiHint">{metered.length ? `${formatCount(metered.length)} with a daily limit` : "No daily limits set"}</p>
      </article>
    </section>

    <p class="freshness" class:stale={lag.stale}>
      {#if activity.latest_bucket}
        Aggregated through {formatTimestamp(activity.latest_bucket)}
        {#if lag.stale}· the hourly rollup is behind, numbers may be incomplete{:else}· the current bucket is still filling{/if}
      {:else}
        No usage buckets written yet
      {/if}
      · generated {formatTimestamp(activity.generated_at)}
    </p>

    {#if totals.requests === 0}
      <section class="panel empty">
        <h2>No API requests yet</h2>
        <p>Requests appear here once an application calls Pay3Flow with a project key. Anonymous traffic is not attributable and is never shown.</p>
        <a class="button primary" href="/business/projects">Create an API token</a>
      </section>
    {:else}
      <section class="panel">
        <RequestsChart
          {columns}
          {ceiling}
          bucket={activity.bucket}
          label={`Requests by status class · per ${activity.bucket}`}
        />
        <details>
          <summary>Table view</summary>
          <div class="scroller">
            <table>
              <thead>
                <tr><th scope="col">{activity.bucket === "hour" ? "Hour" : "Day"} (UTC)</th><th scope="col">Requests</th><th scope="col">2xx/3xx</th><th scope="col">4xx</th><th scope="col">5xx</th><th scope="col">Avg latency</th></tr>
              </thead>
              <tbody>
                {#each activity.series as point (point.bucket_start)}
                  <tr>
                    <td>{formatTimestamp(point.bucket_start)}{point.partial ? " (partial)" : ""}</td>
                    <td class="number">{formatCount(point.requests)}</td>
                    <td class="number">{formatCount(point.ok)}</td>
                    <td class="number">{formatCount(point.errors_4xx)}</td>
                    <td class="number">{formatCount(point.errors_5xx)}</td>
                    <td class="number">{formatLatency(point.latency_avg_ms)}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        </details>
      </section>

      <section class="panel">
        <LatencyChart bucket={activity.bucket} ceiling={latency?.ceiling ?? 1} series={latencySeries} />
        {#if activity.percentiles_pending}
          <p class="note">Percentiles are written by the hourly rollup; until it runs this chart shows the exact average per bucket.</p>
        {/if}
      </section>

      <section class="panel">
        <h2>Errors</h2>
        <div class="scroller">
          <table>
            <thead><tr><th scope="col">Status class</th><th scope="col">Requests</th><th scope="col">Share</th></tr></thead>
            <tbody>
              <tr><td>4xx · client</td><td class="number">{formatCount(totals.errors_4xx)}</td><td class="number">{formatShare(totals.requests ? totals.errors_4xx / totals.requests : 0)}</td></tr>
              <tr><td>5xx · server</td><td class="number">{formatCount(totals.errors_5xx)}</td><td class="number">{formatShare(totals.requests ? totals.errors_5xx / totals.requests : 0)}</td></tr>
            </tbody>
          </table>
        </div>
        <p class="note">Usage buckets count status classes, not individual codes; per-code breakdown needs the request log and is not part of this view.</p>
      </section>
    {/if}

    <section class="panel">
      <h2>Keys and daily limits</h2>
      {#if activity.keys.length}
        <div class="scroller">
          <table>
            <thead>
              <tr>
                <th scope="col">Key</th><th scope="col">Project</th><th scope="col">Env</th>
                <th scope="col">Requests</th><th scope="col">Errors</th>
                <th scope="col">Today vs limit</th><th scope="col">Last used</th><th scope="col">Status</th>
              </tr>
            </thead>
            <tbody>
              {#each activity.keys as key (key.id)}
                {@const meter = limitMeter(key)}
                <tr class:revoked={key.status === "revoked"}>
                  <td>
                    <strong>{key.name}</strong>
                    <p class="mono">{key.prefix}…</p>
                    <p class="scopes">{key.scopes.map(scope => scopeLabels[scope] ?? scope).join(" · ")}</p>
                  </td>
                  <td>{key.project_name}</td>
                  <td>{key.env === "test" ? "Test" : "Live"}</td>
                  <td class="number">{formatCount(key.requests)}</td>
                  <td class="number">{formatCount(key.errors)}</td>
                  <td>
                    <span class="meterValue">{meterLabel(key)}</span>
                    {#if meter.state !== "unlimited"}
                      <span
                        class="meter {meter.state}"
                        role="meter"
                        aria-valuemin="0"
                        aria-valuemax={meter.limit}
                        aria-valuenow={meter.used}
                        aria-label={`${key.name} requests today`}
                      ><span style:width={`${meter.share * 100}%`}></span></span>
                      {#if meter.state === "exhausted"}
                        <span class="meterNote">Limit reached · requests answer 429 until 00:00 UTC</span>
                      {:else if meter.state === "near"}
                        <span class="meterNote">{formatCount(meter.remaining ?? 0)} left today</span>
                      {/if}
                    {/if}
                  </td>
                  <td>{formatTimestamp(key.last_used_at)}</td>
                  <td>{key.status === "revoked" ? "Revoked" : "Active"}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {:else}
        <p class="muted">No API keys in this workspace yet.</p>
        <a class="button primary" href="/business/projects">Create a project and key</a>
      {/if}
    </section>
  {/if}
{/if}

<style>
  .heading { display: flex; align-items: flex-start; justify-content: space-between; gap: 16px; flex-wrap: wrap; margin-bottom: 20px; }
  h1 { margin: 0; font-size: 2rem; line-height: 2.5rem; letter-spacing: -.04em; }
  h2 { margin: 0; font-size: 1.125rem; line-height: 1.5rem; }
  .lede, p { text-wrap: pretty; }
  .lede { margin: 6px 0 0; max-width: 64ch; color: var(--color-text-soft); }
  .context { display: flex; gap: 8px; flex-wrap: wrap; }
  .badge { border: 1px solid var(--color-border); border-radius: var(--radius-pill); padding: 4px 10px; font-size: .8125rem; color: var(--color-text-soft); }
  .badge.quiet { font-family: var(--font-mono); }
  .periods { display: flex; gap: 6px; flex-wrap: wrap; margin-bottom: 16px; }
  .periods button { min-height: 36px; padding: 0 12px; border: 1px solid var(--color-border); border-radius: 10px; background: var(--color-panel); color: var(--color-text-soft); font-size: .8125rem; font-weight: 700; }
  .periods button.current { border-color: var(--color-accent-strong); background: var(--color-accent-soft); color: var(--color-text); }
  .periods button:disabled { opacity: .65; }
  .panel { background: var(--color-paper); border: 1px solid var(--color-border); border-radius: var(--radius-panel); padding: 20px; margin-bottom: 16px; display: grid; gap: 12px; min-width: 0; }
  .kpis { display: grid; grid-template-columns: repeat(auto-fit, minmax(180px, 1fr)); gap: 12px; margin-bottom: 16px; }
  .kpi { margin: 0; gap: 4px; }
  .kpiLabel { margin: 0; color: var(--color-text-soft); font-size: .8125rem; }
  .kpi strong { font-size: 1.75rem; line-height: 2rem; letter-spacing: -.03em; }
  .kpiHint { margin: 0; color: var(--color-text-soft); font-size: .8125rem; }
  .freshness { margin: 0 0 16px; color: var(--color-text-soft); font-size: .8125rem; }
  .freshness.stale { color: var(--color-warn); }
  .empty { justify-items: start; }
  .note, .muted { margin: 0; color: var(--color-text-soft); font-size: .8125rem; }
  .error { margin: 0; color: var(--color-danger); }
  .button { width: fit-content; min-height: 44px; padding: 10px 14px; border-radius: 8px; border: 1px solid var(--color-border); font-weight: 650; display: inline-flex; align-items: center; }
  .button.primary { background: var(--color-accent); color: var(--color-primary); border-color: transparent; }
  .button.secondary { background: var(--color-panel); color: var(--color-text); }
  summary { cursor: pointer; color: var(--color-text-soft); font-size: .8125rem; }
  .scroller { overflow-x: auto; }
  table { width: 100%; border-collapse: collapse; font-size: .875rem; }
  th, td { text-align: left; padding: 8px 10px; border-top: 1px solid var(--color-border); vertical-align: top; }
  thead th { border-top: 0; border-bottom: 1px solid var(--color-border-strong); color: var(--color-text-soft); font-size: .75rem; font-weight: 700; text-transform: uppercase; letter-spacing: .04em; white-space: nowrap; }
  td.number, .number { font-family: var(--font-mono); font-variant-numeric: tabular-nums; white-space: nowrap; }
  tr.revoked { color: var(--color-text-soft); }
  td p { margin: 2px 0 0; font-size: .8125rem; color: var(--color-text-soft); }
  .mono { font-family: var(--font-mono); }
  .scopes { max-width: 24ch; }
  .meterValue { font-family: var(--font-mono); font-variant-numeric: tabular-nums; white-space: nowrap; }
  .meter { display: block; width: 120px; max-width: 100%; height: 6px; margin-top: 6px; border-radius: 3px; background: var(--color-panel-soft); overflow: hidden; }
  .meter > span { display: block; height: 100%; border-radius: 3px; background: var(--color-accent-strong); }
  .meter.near > span { background: var(--color-warn); }
  .meter.exhausted > span { background: var(--color-danger); }
  .meterNote { display: block; margin-top: 4px; font-size: .75rem; color: var(--color-text-soft); }
  @media (max-width: 680px) { .panel { padding: 16px; } }
</style>
