<script lang="ts">
  import { bucketLabel, formatCount, type RequestColumn } from "$lib/business/activity";

  export let columns: RequestColumn[];
  export let bucket: "hour" | "day";
  export let label: string;
  /** Tallest column, printed on the axis so the stacks have a scale. */
  export let ceiling: number;

  let active: number | null = null;

  // Status classes carry a label in the legend and in every tooltip, so the
  // three colours are never the only thing telling them apart.
  const tone: Record<string, string> = { ok: "ok", errors_4xx: "client", errors_5xx: "server" };

  function describe(column: RequestColumn) {
    const parts = column.segments.map(segment => `${segment.label} ${formatCount(segment.value)}`);
    return `${bucketLabel(column.bucket_start, bucket)}${column.partial ? " (partial)" : ""} · ${formatCount(column.requests)} requests · ${parts.join(", ")}`;
  }

  $: axis = columns.length
    ? [0, Math.floor(columns.length / 2), columns.length - 1].filter(
        (index, position, all) => all.indexOf(index) === position,
      )
    : [];
</script>

<figure class="chart">
  <figcaption>
    <span>{label}</span>
    <ul class="legend">
      {#each columns[0]?.segments ?? [] as segment}
        <li><span class="swatch {tone[segment.key]}" aria-hidden="true"></span>{segment.label}</li>
      {/each}
    </ul>
  </figcaption>

  <div class="frame">
    <div class="scale" aria-hidden="true">
      <span>{formatCount(ceiling)}</span>
      <span>{formatCount(Math.round(ceiling / 2))}</span>
      <span>0</span>
    </div>
    <div class="plot" role="group" on:pointerleave={() => (active = null)}>
      {#each [0, 0.5, 1] as fraction}
        <span class="grid" style:top={`${fraction * 100}%`} aria-hidden="true"></span>
      {/each}
      {#each columns as column, index (column.bucket_start)}
        <button
          type="button"
          class="column"
          class:current={active === index}
          aria-label={describe(column)}
          on:pointerenter={() => (active = index)}
          on:focus={() => (active = index)}
          on:blur={() => (active = null)}
        >
          <span class="stack" class:partial={column.partial}>
            {#each column.segments.filter(segment => segment.share > 0) as segment}
              <span class="segment {tone[segment.key]}" style:height={`${segment.share * 100}%`}></span>
            {/each}
          </span>
        </button>
      {/each}
    </div>
  </div>

  <div class="ticks" aria-hidden="true">
    {#each axis as index}
      <span style:left={`${((index + 0.5) / Math.max(1, columns.length)) * 100}%`}>
        {bucketLabel(columns[index].bucket_start, bucket)}
      </span>
    {/each}
  </div>

  {#if active !== null}
    <p class="readout" role="status">{describe(columns[active])}</p>
  {:else}
    <p class="readout muted">Hover or focus a column for its status breakdown.</p>
  {/if}
</figure>

<style>
  .chart { margin: 0; display: grid; gap: 10px; }
  figcaption { display: flex; align-items: baseline; justify-content: space-between; gap: 12px; flex-wrap: wrap; font-weight: 650; }
  .legend { display: flex; gap: 12px; list-style: none; margin: 0; padding: 0; font-size: .8125rem; font-weight: 500; color: var(--color-text-soft); }
  .legend li { display: flex; align-items: center; gap: 6px; }
  .swatch { width: 10px; height: 10px; border-radius: 3px; }
  .ok { background: var(--color-accent-text); }
  .client { background: var(--color-violet); }
  .server { background: var(--color-danger); }
  .frame { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: 10px; }
  .scale { display: flex; flex-direction: column; justify-content: space-between; height: 180px; font-family: var(--font-mono); font-size: 11px; color: var(--color-text-faint); text-align: right; }
  .plot { position: relative; height: 180px; display: flex; align-items: flex-end; gap: 2px; border-bottom: 1px solid var(--color-border-strong); }
  .grid { position: absolute; left: 0; right: 0; height: 1px; background: var(--color-border); pointer-events: none; }
  .column { flex: 1 1 0; min-width: 0; height: 100%; display: flex; align-items: flex-end; padding: 0; border: 0; background: transparent; }
  .column.current { background: var(--color-panel-soft); }
  .column:focus-visible { outline: var(--focus-ring-width) solid var(--color-focus); outline-offset: 2px; }
  .stack { width: 100%; height: 100%; display: flex; flex-direction: column-reverse; gap: 2px; justify-content: flex-start; }
  /* The bucket is still filling: hatch its own marks instead of drawing a line
     at the top of the plot, which would read as a separate series. */
  .stack.partial .segment { background-image: repeating-linear-gradient(45deg, rgba(0, 0, 0, .3) 0 3px, transparent 3px 6px); }
  .segment { display: block; width: 100%; }
  .segment:last-child { border-radius: 4px 4px 0 0; }
  .ticks { position: relative; height: 14px; }
  .ticks span { position: absolute; transform: translateX(-50%); font-family: var(--font-mono); font-size: 11px; color: var(--color-text-faint); white-space: nowrap; }
  .readout { margin: 0; min-height: 20px; font-size: .8125rem; color: var(--color-text); }
  .readout.muted { color: var(--color-text-soft); }
</style>
