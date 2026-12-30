<script lang="ts">
  import { locale, t } from "$lib/i18n";
  import { networkIcon } from "$lib/icons";
  import { amlBand } from "$lib/otc/aml";
  import { networkLabel } from "$lib/otc/network";
  import { displayWalletAddress } from "$lib/wallet-address";
  import Spinner from "./Spinner.svelte";

  export let network: string;
  export let address: string;
  export let score = 0;

  $: band = amlBand(score);
  $: assessment = band
    ? `AML ${score}/10 · ${t(band, {}, $locale)}. ${t("Higher scores indicate a safer wallet.", {}, $locale)} ${t("AML data is indicative and may be inaccurate.", {}, $locale)}`
    : t("Awaiting AML assessment", {}, $locale);
  $: label = `${networkLabel(network)} · ${displayWalletAddress(network, address)} · ${assessment}`;
</script>

<button type="button" class="aml" data-band={band} aria-label={label}
  data-tooltip={label} data-tooltip-icon={networkIcon(network)} data-tooltip-on-click>
  {#if band}<span>{band[0]}</span>{:else}<Spinner />{/if}
</button>

<style>
  .aml { display: grid; place-items: center; flex: none; min-width: 24px; min-height: 24px; width: 24px; height: 28px; padding: 0; border: 0; border-radius: 50%; background: transparent; cursor: help; --spinner-size: 16px; --spinner-track: color-mix(in srgb, var(--color-good-ink) 45%, transparent); }
  .aml span { display: grid; width: 18px; height: 18px; place-items: center; border-radius: 50%; font: 750 11px/1 var(--font-mono); }
  .aml[data-band="Danger"] span { background: #c52b3b; color: white; }
  .aml[data-band="Mistrust"] span { background: #f6c543; color: #362600; }
  .aml[data-band="Safe"] span { background: var(--color-accent); color: #152016; }
  .aml:focus-visible { outline: var(--focus-ring-width) solid var(--color-focus); outline-offset: 1px; }
</style>
