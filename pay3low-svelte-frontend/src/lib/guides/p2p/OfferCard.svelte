<script lang="ts">
  import { locale, t } from "$lib/i18n";
  import { venueIcon } from "$lib/icons";
  import type { RouteCandidate } from "$lib/exchange";
  import type { TutorialStep } from "$lib/route-tutorial";
  import { ease, portion } from "./profile-motion";

  export let route: RouteCandidate;
  export let step: TutorialStep;
  export let frame = 0;
  export let playing = true;
  export let progress = 1;

  $: offer = step.offer;
  $: buying = step.kind === "buy";
  $: provider = step.provider.toLowerCase();
  $: requested = buying ? route.source_payment_method : route.target_payment_method;
  $: bank = offer?.payment_methods.find(method => method === requested) ?? offer?.payment_methods[0];
  $: copy = (key: string, params: Record<string, string> = {}) => t(key, params, $locale);
  $: order = frame >= 2;
  $: travel = ease(portion(progress, 0, .65));
  // Move with the player clock, including when a scene is scrubbed or paused.
  $: cursor = frame === 0 ? 14 + travel * 20 : frame === 1 ? 34 + travel * 42
    : frame === 2 ? 76 - travel * 19 : 57 + travel * 30;
</script>

{#if offer}
  <div class="listing" data-testid="p2p-offer-card" data-venue={provider} data-side={step.kind}
    data-frame={frame} class:paused={!playing} class:sell={!buying}>
    <header>
      <img src={venueIcon(provider)} alt="" />
      <strong>{step.venue}</strong><span>P2P</span>
      <b>{offer.asset} / {offer.fiat}</b>
    </header>
    <div class="sheet">
      <div class="identity" class:focus={frame === 0}>
        <i>{offer.advertiser.nickname.slice(0, 1).toUpperCase()}</i>
        <div><strong>{offer.advertiser.nickname}</strong><small>ID {offer.ad_id}</small></div>
        <span>{copy(buying ? "Buy {asset}" : "Sell {asset}", { asset: offer.asset })}</span>
      </div>
      {#key order}
        <div class="details" class:focus={frame === 1 || frame === 2}>
          {#if order}
            <small>{copy(buying ? "Payment details in order" : "Verify incoming payment")}</small>
            <strong class="amount">{buying ? step.amount : step.output}</strong>
            <b>{bank ?? copy("Check on the platform")}</b>
          {:else}
            <small>{copy("Price")}</small>
            <strong class="amount">{offer.price} {offer.fiat}</strong>
            <small>{copy("Available / Limits")}</small>
            <b>{offer.available_asset} {offer.asset} · {offer.min_fiat} – {offer.max_fiat} {offer.fiat}</b>
          {/if}
        </div>
      {/key}
      <div class="payment" class:focus={frame === 3}>
        {#if order}
          <strong>{copy(frame === 3 ? "Check your actual balance" : buying ? "Make the payment" : "Check in your bank")}</strong>
        {:else}
          <small>{copy("Payment methods")}</small>
          <strong>{offer.payment_methods.join(" · ") || copy("Check on the platform")}</strong>
        {/if}
      </div>
    </div>
    <svg class="cursor" style:top={cursor + "%"} style:left={(76 - 10 * travel) + "%"} viewBox="0 0 32 38">
      <path d="M3 2L27 22L15 24L9 35L3 2Z" fill="#b5f500" stroke="#132015" stroke-width="2.5" />
    </svg>
  </div>
{/if}

<style>
  .listing {
    --brand: #161a20;
    --side: #087c53;
    position: absolute;
    top: 46%;
    left: 50%;
    transform: translate(-50%, -50%);
    width: min(366px, 85%);
    border-radius: 20px;
    background: white;
    color: #141518;
    overflow: hidden;
    box-shadow: 0 20px 50px #0003;
    font-size: 13px;
  }
  .listing[data-venue="okx"] { --brand: #050505; }
  .listing[data-venue="bitget"] { --brand: #004754; }
  .listing[data-venue="rapira"] { --brand: #312879; }
  .listing.sell { --side: #bc324b; }
  header, .identity { display: flex; align-items: center; gap: 9px; }
  header { padding: 16px 20px; color: white; background: var(--brand); }
  header img { width: 26px; height: 26px; border-radius: 50%; background: white; }
  header strong { font-size: 18px; }
  header span { border-left: 1px solid #fff5; padding-left: 9px; }
  header b { margin-left: auto; font-size: 11px; }
  .sheet { display: grid; padding: 14px; gap: 9px; }
  .sheet > div { background: #f5f6f7; border-radius: 12px; padding: 12px; min-width: 0; }
  .identity div { flex: 1; min-width: 0; }
  strong, b, small { display: block; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  small { font-size: 10px; color: #565f69; }
  .identity i { border-radius: 50%; background: #dce1ea; padding: 9px; font: bold 14px var(--font-mono); }
  .identity span { font-size: 12px; font-weight: 700; color: var(--side); }
  .details { display: grid; gap: 4px; min-height: 115px; align-content: center; animation: enter .4s ease-out both; }
  .details > * { min-width: 0; }
  .amount { font-size: 20px; margin-bottom: 6px; }
  .details b { font-size: 11px; }
  .payment { display: grid; align-content: center; min-height: 55px; }
  .focus { box-shadow: inset 0 0 0 2px var(--side); }
  .cursor { position: absolute; width: 25px; filter: drop-shadow(0 3px 4px #0003); }
  .paused .details { animation-play-state: paused; }
  @keyframes enter { from { transform: translateX(12px); } }
  @media (max-width: 980px) {
    .listing { transform: translate(-50%, -50%) scale(.75); width: min(370px, 112%); top: 44%; }
  }
  @media (prefers-reduced-motion: reduce) {
    .details { animation: none; }
    .cursor { display: none; }
  }
</style>
