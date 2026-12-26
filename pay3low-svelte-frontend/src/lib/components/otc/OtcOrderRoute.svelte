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
  <span class="workflowArrow" aria-hidden="true">
    {#if !heading}
      <svg width="20" height="20" viewBox="0 0 24 24" fill="none"><path d="M3 12h16m-6-6 6 6-6 6" stroke="currentColor" stroke-width="2.8" stroke-linecap="round" stroke-linejoin="round" /></svg>
    {/if}
  </span>
  <span class="workflowControl">
    <span class="amount">
      {#if heading}{say("Amount", "Объём")}{:else}<OtcOrderValue token="EVER" value={amount} />{/if}
    </span>
    <span class="total">
      {#if heading}{say("Total", "Всего")}{:else}<OtcOrderValue {token} value={total} />{/if}
    </span>
    <span class="action">{#if heading}{say("Action", "Действие")}{:else}<slot />{/if}</span>
  </span>
</span>

<style>
  /* Match the two segmented controls in the swap route. */
  .orderRoute {
    --edge:#d7dcd3;
    --surface:#e7ebe2;
    display:grid;
    grid-template-columns:minmax(0,1fr) 34px minmax(0,1fr);
    width:100%;
    max-width:660px;
    margin-inline:auto;
    color:var(--color-text);
    font:800 12px/1.5 var(--font-sans);
    font-variant-numeric:tabular-nums;
  }
  :global(html[data-theme="dark"]) .orderRoute { --edge:#3b3b3b; --surface:#2a2a2a; }
  .workflowControl { display:grid; grid-template-columns:minmax(150px,1.65fr) minmax(0,1fr); }
  .workflowControl:last-child { grid-template-columns:repeat(2,minmax(0,1fr)) 96px; }
  .workflowControl > span {
    display:flex;
    min-width:0;
    align-items:center;
    justify-content:center;
    padding:5px 7px;
    background:var(--surface);
    border:1px solid var(--edge);
    border-left:0;
  }
  .workflowControl > :first-child { border-left:1px solid var(--edge); border-radius:5px 0 0 5px; }
  .workflowControl > :last-child { border-radius:0 5px 5px 0; }
  .workflowControl > .obOwner { gap:6px; justify-content:space-evenly; padding-block:0; }
  .workflowControl > .action { padding:0; }
  .action :global(button) {
    width:100%; height:100%; min-height:30px; padding:3px 4px; border:0;
    background:transparent; color:inherit; font:inherit; line-height:1.2; cursor:pointer;
  }
  .action :global(button:hover:not(:disabled)) { background:var(--color-accent-soft); }
  .action :global(button:disabled) { opacity:.45; cursor:default; }
  .action :global(button:focus-visible) { outline:var(--focus-ring-width) solid var(--color-focus); outline-offset:1px; }
  .workflowArrow { display:grid; place-items:center; }
  .heading { color:var(--color-text-soft); font-size:11px; font-weight:500; }
  .heading .workflowControl > span { background:transparent; border-color:transparent; padding-block:0; }
  .heading .workflowControl > .obOwner { justify-content:flex-start; }
  .orderRoute:not(.heading) .price { color:var(--order-price,inherit); }
  @container (max-width:560px) {
    .orderRoute { grid-template-columns:minmax(0,1fr) 26px minmax(0,1fr); }
    .workflowControl:last-child { grid-template-columns:repeat(2,minmax(0,1fr)) 86px; }
    .action :global(button) { font-size:clamp(10px, 3.7cqi, 11px); }
    .workflowControl > span { padding-inline:4px; }
  }
  @container (max-width:490px) {
    .orderRoute { grid-template-columns:minmax(0,1fr) 24px repeat(2,minmax(0,1fr)); row-gap:5px; }
    .workflowControl { display:contents; }
    .workflowControl > .price { grid-column:1; border-left:1px solid var(--edge); border-radius:5px; }
    .workflowControl > .total { border-radius:0 5px 5px 0; }
    .workflowControl > .obOwner { grid-row:2; grid-column:1 / 4; }
    .workflowControl > .action { grid-row:2; grid-column:4; }
    .heading .workflowControl > .action, .heading .workflowControl > .obOwner { display:none; }
    :global(thead) .heading .workflowControl > .obOwner { display:flex; grid-row:1; grid-column:1 / -1; }
  }
</style>
