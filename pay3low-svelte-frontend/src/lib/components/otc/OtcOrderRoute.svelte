<script lang="ts">
  import { locale } from "$lib/i18n";
  import OtcOrderValue from "./OtcOrderValue.svelte";

  export let heading = "";
  export let token = "";
  export let price = "";
  export let amount = "";
  export let total = "";
  $: say = (en: string, ru: string) => $locale === "ru" ? ru : en;
</script>

<span class="orderRoute" class:heading={!!heading}>
  <span class="workflowControl">
    <span class="obOwner">{#if heading}{heading}{:else}<slot name="owner" />{/if}</span>
    <span class="price">
      {#if heading}{say("Price", "Цена")}{:else}<OtcOrderValue {token} value={price} price />{/if}
    </span>
  </span>
  <span class="workflowControl values">
    <span class="amount">
      {#if heading}{say("Amount", "Объём")}{:else}<OtcOrderValue token="EVER" value={amount} />{/if}
    </span>
    <span class="total">
      {#if heading}{say("Total", "Всего")}{:else}<OtcOrderValue {token} value={total} />{/if}
    </span>
  </span>
  <span class="action">{#if heading}{say("Action", "Действие")}{:else}<slot />{/if}</span>
</span>

<style>
  /* The order fills the panel. Keep the action separate from the segmented values. */
  .orderRoute {
    --edge:#d7dcd3;
    --surface:#e7ebe2;
    display:grid;
    grid-template-columns:minmax(0,2.35fr) minmax(0,1.9fr) 96px;
    gap:8px;
    width:100%;
    color:var(--color-text);
    font:800 12px/1.5 var(--font-sans);
    font-variant-numeric:tabular-nums;
  }
  :global(html[data-theme="dark"]) .orderRoute { --edge:#3b3b3b; --surface:#2a2a2a; }
  .workflowControl { display:grid; grid-template-columns:minmax(150px,1.45fr) minmax(0,.9fr); }
  .values { grid-template-columns:minmax(0,.9fr) minmax(0,1fr); }
  .workflowControl > span {
    display:flex;
    min-width:0;
    align-items:center;
    justify-content:flex-end;
    padding:5px 10px;
    background:var(--surface);
    border:1px solid var(--edge);
    border-left:0;
  }
  .workflowControl > :first-child { border-left:1px solid var(--edge); border-radius:5px 0 0 5px; }
  .workflowControl > :last-child { border-radius:0 5px 5px 0; }
  .workflowControl > .obOwner { gap:6px; justify-content:flex-start; padding-block:0; }
  .orderRoute:not(.heading) .price { color:var(--order-price,inherit); }
  .action { display:flex; align-items:center; justify-content:flex-end; }
  .action :global(button) {
    width:100%; min-height:32px; padding:4px; border:1px solid var(--color-border); border-radius:7px;
    background:var(--color-panel); color:var(--color-text-soft); font:700 10.5px/1.35 var(--font-sans);
    white-space:nowrap; cursor:pointer; transition:background .12s ease;
  }
  .action :global(button:hover:not(:disabled)) { background:var(--color-border); }
  .action :global(button:disabled) { opacity:.45; cursor:default; }
  .action :global(button:focus-visible) { outline:var(--focus-ring-width) solid var(--color-focus); outline-offset:2px; }
  .heading { color:var(--color-text-soft); font-size:11px; font-weight:500; }
  .heading .workflowControl > span { background:transparent; border-color:transparent; padding-block:0; }
  .heading .action { padding-right:4px; }
  @media (prefers-reduced-motion:reduce) { .action :global(button) { transition:none; } }
  @container (max-width:560px) {
    .orderRoute { grid-template-columns:minmax(0,2.35fr) minmax(0,1.9fr) 86px; gap:5px; }
    .workflowControl > span { padding-inline:5px; }
    .action :global(button) { font-size:10px; }
  }
  @container (max-width:490px) {
    .orderRoute { grid-template-columns:repeat(2,minmax(0,1fr)) minmax(90px,1fr); column-gap:0; }
    .workflowControl { display:contents; }
    .workflowControl > .price { border-left:1px solid var(--edge); border-radius:5px 0 0 5px; }
    .workflowControl > .amount { border-left:0; border-radius:0; }
    .workflowControl > .obOwner { grid-row:2; grid-column:1 / 3; border-radius:5px; }
    .action { grid-row:2; grid-column:3; padding-left:5px; }
    .heading .action, .heading .workflowControl > .obOwner { display:none; }
    :global(thead) .heading .workflowControl > .obOwner { display:flex; grid-row:1; grid-column:1 / -1; }
  }
</style>
