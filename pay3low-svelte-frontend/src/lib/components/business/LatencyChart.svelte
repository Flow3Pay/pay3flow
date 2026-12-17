<script lang="ts">
  import { bucketLabel, formatLatency } from "$lib/business/activity";

  type Line = { bucket_start: string; value: number | null }[];

  export let bucket: "hour" | "day";
  export let ceiling: number;
  export let series: { label: string; tone: "average" | "tail"; points: Line }[];

  let active: number | null = null;

  $: length = Math.max(1, series[0]?.points.length ?? 1);

  /** Chart space is 0–100 in both axes; strokes keep their width because the
   * paths are drawn with a non-scaling stroke. */
  function path(points: Line) {
    let drawn = "";
    let open = false;
    points.forEach((point, index) => {
      if (point.value === null) {
        open = false;
        return;
      }
      const x = length === 1 ? 50 : (index / (length - 1)) * 100;
      const y = 100 - Math.min(1, point.value / ceiling) * 100;
      drawn += `${open ? "L" : "M"}${x.toFixed(2)},${y.toFixed(2)}`;
      open = true;
    });
    return drawn;
  }

  function describe(index: number) {
    const at = series[0]?.points[index];
    if (!at) return "";
    const parts = series.map(line => `${line.label} ${formatLatency(line.points[index]?.value ?? null)}`);
    return `${bucketLabel(at.bucket_start, bucket)} · ${parts.join(", ")}`;
  }
</script>

<figure class="chart">
  <figcaption>
    <span>Latency</span>
    <ul class="legend">
      {#each series as line}
        <li><span class="swatch {line.tone}" aria-hidden="true"></span>{line.label}</li>
      {/each}
    </ul>
  </figcaption>

  <div class="frame">
    <div class="scale" aria-hidden="true">
      <span>{formatLatency(ceiling)}</span>
      <span>{formatLatency(Math.round(ceiling / 2))}</span>
      <span>0</span>
    </div>
    <div class="plot" role="group" on:pointerleave={() => (active = null)}>
      {#each [0, 0.5, 1] as fraction}
        <span class="grid" style:top={`${fraction * 100}%`} aria-hidden="true"></span>
      {/each}
      <svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
        {#each series as line}
          <path class={line.tone} d={path(line.points)} vector-effect="non-scaling-stroke" />
        {/each}
      </svg>
      {#if active !== null}
        <span class="crosshair" style:left={`${((active + 0.5) / length) * 100}%`} aria-hidden="true"></span>
      {/if}
      <div class="hits">
        {#each series[0]?.points ?? [] as point, index (point.bucket_start)}
          <button
            type="button"
            aria-label={describe(index)}
            on:pointerenter={() => (active = index)}
            on:focus={() => (active = index)}
            on:blur={() => (active = null)}
          ></button>
        {/each}
      </div>
    </div>
  </div>

  {#if active !== null}
    <p class="readout" role="status">{describe(active)}</p>
  {:else}
    <p class="readout muted">Hover or focus the chart for per-bucket latency.</p>
  {/if}
</figure>

<style>
  .chart { margin: 0; display: grid; gap: 10px; }
  figcaption { display: flex; align-items: baseline; justify-content: space-between; gap: 12px; flex-wrap: wrap; font-weight: 650; }
  .legend { display: flex; gap: 12px; list-style: none; margin: 0; padding: 0; font-size: .8125rem; font-weight: 500; color: var(--color-text-soft); }
  .legend li { display: flex; align-items: center; gap: 6px; }
  .swatch { width: 10px; height: 2px; border-radius: 2px; }
  .swatch.average { background: var(--color-accent-text); }
  .swatch.tail { background: var(--color-violet); }
  .frame { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: 10px; }
  .scale { display: flex; flex-direction: column; justify-content: space-between; height: 160px; font-family: var(--font-mono); font-size: 11px; color: var(--color-text-faint); text-align: right; }
  .plot { position: relative; height: 160px; border-bottom: 1px solid var(--color-border-strong); }
  .grid { position: absolute; left: 0; right: 0; height: 1px; background: var(--color-border); pointer-events: none; }
  svg { position: absolute; inset: 0; width: 100%; height: 100%; overflow: visible; pointer-events: none; }
  path { fill: none; stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; }
  path.average { stroke: var(--color-accent-text); }
  path.tail { stroke: var(--color-violet); }
  .crosshair { position: absolute; top: 0; bottom: 0; width: 1px; background: var(--color-text-faint); pointer-events: none; }
  .hits { position: absolute; inset: 0; display: flex; }
  .hits button { flex: 1 1 0; min-width: 0; border: 0; background: transparent; padding: 0; cursor: crosshair; }
  .hits button:focus-visible { outline: var(--focus-ring-width) solid var(--color-focus); outline-offset: -2px; }
  .readout { margin: 0; min-height: 20px; font-size: .8125rem; color: var(--color-text); }
  .readout.muted { color: var(--color-text-soft); }
</style>
