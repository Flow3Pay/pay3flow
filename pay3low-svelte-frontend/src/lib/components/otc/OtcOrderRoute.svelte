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
  <span class="obOwner">{#if heading}{heading}{:else}<slot name="owner" />{/if}</span>
  <span class="price">
    {#if heading}{say("Price", "Цена")}{:else}<OtcOrderValue {token} value={price} price />{/if}
  </span>
  <span class="amount">
    {#if heading}{say("Amount", "Объём")}{:else}<OtcOrderValue token="EVER" value={amount} />{/if}
  </span>
  <span class="total">
    {#if heading}{say("Total", "Всего")}{:else}<OtcOrderValue {token} value={total} />{/if}
  </span>
  <span class="action">{#if heading}{say("Action", "Действие")}{:else}<slot />{/if}</span>
</span>

<style>
  .orderRoute {
    --edge:#d7dcd3;
    --surface:#e7ebe2;
    display:grid;
    grid-template-columns:minmax(154px,1.45fr) repeat(3,minmax(0,1fr)) 109px;
    width:100%;
    border:1px solid var(--edge);
    border-radius:6px;
    background:var(--surface);
    color:var(--color-text);
    font:800 12px/1.5 var(--font-sans);
    font-variant-numeric:tabular-nums;
    text-align:center;
  }
  :global(html[data-theme="dark"]) .orderRoute { --edge:#3b3b3b; --surface:#2a2a2a; }
  .orderRoute > span {
    display:flex;
    min-width:0;
    align-items:center;
    justify-content:center;
    padding:4px 6px;
  }
  .orderRoute > span + span { border-left:1px solid var(--edge); }
  .orderRoute > .obOwner { gap:6px; padding-block:0; }
  .orderRoute:not(.heading) .price { color:var(--order-price,inherit); }
  .action :global(button) {
    width:100%; min-height:32px; padding:4px; border:1px solid var(--color-border); border-radius:7px;
    background:var(--color-panel); color:var(--color-text-soft); font:700 10.5px/1.35 var(--font-sans);
    white-space:nowrap; cursor:pointer; transition:background .12s ease;
  }
  .action :global(button:hover:not(:disabled)) { background:var(--color-border); }
  .action :global(button:disabled) { opacity:.45; cursor:default; }
  .action :global(button:focus-visible) { outline:var(--focus-ring-width) solid var(--color-focus); outline-offset:2px; }
  .heading { background:transparent; border-color:transparent; color:var(--color-text-soft); font-size:11px; font-weight:500; }
  .heading > span, .heading > span + span { border-color:transparent; padding-block:0; }
  @media (prefers-reduced-motion:reduce) { .action :global(button) { transition:none; } }
  @container (max-width:560px) {
    .orderRoute { grid-template-columns:minmax(150px,1.45fr) repeat(3,minmax(0,1fr)) 95px; }
    .orderRoute > span { padding-inline:4px; }
    .action :global(button) { font-size:10px; }
  }
  @container (max-width:490px) {
    .orderRoute { grid-template-columns:repeat(2,minmax(0,1fr)) minmax(95px,1fr); }
    .orderRoute > .price { border-left:0; }
    .orderRoute > .obOwner { grid-row:2; grid-column:1 / 3; }
    .orderRoute > .action { grid-row:2; grid-column:3; }
    .orderRoute:not(.heading) > :is(.obOwner,.action) { border-top:1px solid var(--edge); }
    .heading > .action, .heading > .obOwner { display:none; }
    :global(thead) .heading > .obOwner { display:flex; grid-row:1; grid-column:1 / -1; }
  }
</style>
