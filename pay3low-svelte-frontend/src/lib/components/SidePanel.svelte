<script lang="ts">
  import { flip } from "svelte/animate";
  import { quintOut } from "svelte/easing";
  import { fly } from "svelte/transition";
  import type { RouteCandidate, ServiceVote } from "$lib/exchange";
  // Futures are paused; retain this type for the resumed result cards.
  // import type { FuturesOpportunity } from "$lib/futures-search";
  import { formatRouteCount, locale, t, type Locale } from "$lib/i18n";
  import { assetIcon, dislikeIcon, likeIcon, venueIcon, warningIcon } from "$lib/icons";
  import WorkflowControl from "$lib/components/WorkflowControl.svelte";
  import LogoLoader from "$lib/components/LogoLoader.svelte";
  import { routeWorkflowSteps } from "$lib/workflow-steps";
  import { routeScrollColor } from "$lib/route-scroll-color";
  import { fiatFlagUrl } from "$lib/currency-flags";
  import { OTC_PROVIDER, routeUsesOtc } from "$lib/otc/route";
  import { hotkey } from "$lib/shortcuts";

  export let routes: RouteCandidate[];
  export let routesFound = 0;
  /*
  Futures integration paused; keep these props for later:
  export let futuresOpportunities: FuturesOpportunity[] = [];
  export let futuresLoading = false;
  export let futuresError = "";
  */
  export let sourceCurrency = "";
  export let targetCurrency = "";
  export let selectedRouteId: string | null;
  export let onSelect: (route: RouteCandidate) => void;
  export let onOpenInstructions: (route: RouteCandidate) => void;
  export let onVote: (route: RouteCandidate, vote: ServiceVote) => void;
  export let searching = false;
  export let renderingRoutes = false;
  export let foundVenues: { id: string; label: string; iconUrl: string }[] = [];
  export let venueNames: Record<string, string> = {};
  export let networkNames: Record<string, string> = {};
  export let searched = false;
  export let searchIncomplete = false;
  export let hasAmount = false;
  export let showBelarusP2pWarning = false;
  export let onOpenBelarusP2pWarning: () => void = () => {};
  export let onOpenSearchActivity: () => void = () => {};
  export let venueListOpen = false;
  export let onOpenVenueList: () => void = () => {};
  export let selectedVenueId: string | null = null;
  export let onSelectVenue: (venueId: string | null) => void = () => {};

  const ASSET_NAMES: Record<string, string> = { BTC: "Bitcoin", ETH: "Ether", USDC: "USD Coin", USDT: "Tether" };

  const venueName = (value?: string) => value ? venueNames[value.toLowerCase()] ?? value : "Searching";
  const readableNetwork = (value?: string) => value ? networkNames[value.toLowerCase()] ?? value.replace(/-/g, " ").replace(/\b\w/g, (letter) => letter.toUpperCase()) : "";
  const compactNetwork = (value?: string) => {
    if (!value) return "";
    const label = readableNetwork(value);
    const standard = label.match(/\(([^)]+)\)/)?.[1];
    if (standard) return standard;
    if (/c-chain/i.test(label)) return "C-Chain";
    if (/polygon/i.test(label)) return "Polygon";
    if (/arbitrum/i.test(label)) return "Arbitrum";
    if (/optimism/i.test(label)) return "Optimism";
    if (/cosmos/i.test(label)) return "Cosmos";
    return label;
  };
  const assetLabel = (currency?: string) => !currency ? "—" : currency.toUpperCase() === "USDT" ? currency : ASSET_NAMES[currency.toUpperCase()] ? `${currency} ${ASSET_NAMES[currency.toUpperCase()]}` : currency;
  const money = (minor?: number, currency?: string, exact?: string) => {
    if (exact && ["BTC", "ETH", "USDC", "USDT", "SOL", "TRX", "GRAM", "XRP", "ADA", "AVAX", "DOT", "LINK", "LTC", "BCH", "BNB", "DOGE", "MATIC", "NEAR", "SUI", "APT", "ATOM", "UNI", "DAI", "FDUSD"].includes(currency?.toUpperCase() ?? "")) {
      return `${Number(exact).toLocaleString("en-US", { maximumFractionDigits: 8, useGrouping: false })} ${currency ?? ""}`;
    }
    return minor == null ? "—" : `${(minor / 100).toLocaleString("en-US", { maximumFractionDigits: 2, useGrouping: false })} ${currency ?? ""}`;
  };
  const spreadLabel = (bps: number, language: Locale) => !Number.isFinite(bps) ? t("Unavailable", {}, language) : Math.abs(bps / 100) < 0.005
    ? t("Same output", {}, language)
    : t("{percent}% less", { percent: Math.abs(bps / 100).toFixed(2) }, language);
  const profitLabel = (route: RouteCandidate) => {
    const profit = route.profitability;
    if (!profit) return "";
    const minor = profit.status === "confirmed" ? profit.net_profit_minor : profit.gross_profit_minor;
    const bps = profit.status === "confirmed" ? profit.profit_bps : profit.gross_profit_bps;
    const sign = minor > 0 ? "+" : "";
    const decimals = route.profitability_decimals ?? 2;
    return `${sign}${(minor / 10 ** decimals).toLocaleString("en-US", { maximumFractionDigits: decimals, useGrouping: false })} ${route.source_currency} (${sign}${(bps / 100).toFixed(2)}%)`;
  };
  const compact = (value: number) => Intl.NumberFormat("en", { notation: "compact", maximumFractionDigits: 1 }).format(value);
  const routeCountLabel = (count: number, language: Locale) => formatRouteCount(count, language);
  const reduceMotion = () => typeof window !== "undefined" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  const routeFlipDuration = (distance: number) => reduceMotion() || routes.length > 40 ? 0 : Math.min(680, 260 + distance * 0.65);
  const routeEnterDuration = () => reduceMotion() ? 0 : 380;
  $: circularSearch = sourceCurrency.toUpperCase() !== "ANY" && sourceCurrency.toUpperCase() === targetCurrency.toUpperCase();
  $: visibleRoutes = selectedVenueId
    ? routes.filter((route) => route.legs.some((leg) => leg.provider.toLowerCase() === selectedVenueId) || route.route_provider?.toLowerCase() === selectedVenueId || route.market_path?.venue.toLowerCase() === selectedVenueId)
    : routes;
  $: selectedVenueName = foundVenues.find((venue) => venue.id.toLowerCase() === selectedVenueId)?.label ?? selectedVenueId;

  const workflowSteps = (route: RouteCandidate) => routeWorkflowSteps(route).map((step) => ({ ...step, networkLabel: compactNetwork(step.network) }));

  const workflowLabel = (route: RouteCandidate) => workflowSteps(route).map((step) => `${assetLabel(step.currency)}${step.paymentMethod ? ` · ${step.paymentMethod}` : ""}${step.network ? ` · ${step.networkLabel ?? compactNetwork(step.network)}` : ""}${step.provider ? ` (${venueName(step.provider)})` : ""}`).join(" → ");

  function cardClick(event: MouseEvent, route: RouteCandidate) {
    onSelect(route);
    const target = event.target as HTMLElement;
    if (target.closest(".routeAmount") || target.closest(".workflow")) onOpenInstructions(route);
  }
</script>

<aside class="side active" aria-label="Found routes" aria-busy={searching} id="routes">
  <div class="panel">
    <div class="panelTop">
      <div class="panelHeading">
        <div class="headingRow">
          {#if hasAmount}
            <strong class="sendDirection"><span>{t("Send", {}, $locale)}</span><span class="sendCurrency"><img src={fiatFlagUrl(sourceCurrency) ?? assetIcon(sourceCurrency)} alt="" width="22" height="22" />{sourceCurrency}</span><span class="sendArrow" aria-hidden="true"><svg width="20" height="20" viewBox="0 0 24 24" fill="none"><path d="M3 12h16m-6-6 6 6-6 6" stroke="currentColor" stroke-width="2.8" stroke-linecap="round" stroke-linejoin="round" /></svg></span><span class="sendCurrency"><img src={fiatFlagUrl(targetCurrency) ?? assetIcon(targetCurrency)} alt="" width="22" height="22" />{targetCurrency}</span></strong>
            <span class="resultSummary">
              <button
                type="button"
                class="routeCountButton"
                data-testid="route-count-button"
                aria-haspopup="dialog"
                aria-expanded={venueListOpen}
                title={t("Venues in these routes", {}, $locale)}
                use:hotkey={{ keys: "shift+?", allowInInputs: true }}
                on:click={onOpenVenueList}
              >
                <small class="routeCountText" role="status" aria-live="polite">{routeCountLabel(routesFound, $locale)}</small>
                {#if searching}<span class="routeCountState">· {t("Searching…", {}, $locale)}</span>{:else if searchIncomplete}<span class="routeCountState">· {t("Partial results", {}, $locale)}</span>{/if}
              </button>
            </span>
          {:else}
            <strong>{t("Awaiting your intent", {}, $locale)}</strong>
          {/if}
        </div>
        {#if hasAmount && renderingRoutes}<small class="resultLimit" data-testid="route-render-progress">Showing {routes.length} now · loading more…</small>{/if}
        {#if selectedVenueId}<button type="button" class="venueFilterClear" on:click={() => onSelectVenue(null)}>Showing {visibleRoutes.length} from {selectedVenueName} · Show all</button>{/if}
      </div>
      <div class="panelActions">
        {#if sourceCurrency && targetCurrency}
          <button type="button" class="activityButton" on:click={onOpenSearchActivity} aria-label={t("Open search activity graph", {}, $locale)} title={t("Open search activity graph", {}, $locale)}>
            <img src="/icons/ui/search-activity.svg" alt="" width="18" height="18" aria-hidden="true" />
          </button>
        {/if}
        {#if showBelarusP2pWarning}
          <button type="button" class="legalWarning" on:click={onOpenBelarusP2pWarning} aria-label={t("Belarus P2P legal warning", {}, $locale)}>
            <img src={warningIcon} alt="" width="18" height="18" aria-hidden="true" />
          </button>
        {/if}
      </div>
    </div>
    {#if routes.length > 0}
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <div class="routeGroups" use:routeScrollColor data-testid="route-groups" role="region" tabindex="0" aria-label="Found routes">
        <ul class="routeList">
          {#each visibleRoutes as route, index (route.route_id)}
            {@const complete = route.status === "complete"}
            <li animate:flip={{ duration: routeFlipDuration, easing: quintOut }} in:fly={{ y: 18, duration: routeEnterDuration(), delay: reduceMotion() ? 0 : (index % 4) * 30, easing: quintOut }}><div class="routeCardShell">
              <div class:routeBest={route.is_current_best} class:selected={route.route_id === selectedRouteId} class="routeCard" data-testid={complete ? "complete-route" : "partial-route"}>
              <button type="button" class="routeCardMain" disabled={!complete} aria-pressed={route.route_id === selectedRouteId} aria-label={`Select route ${index + 1}: ${money(route.target_amount_minor, route.target_currency, route.target_amount)}`} on:click={(event) => cardClick(event, route)}>
                <span class="routeTopline"><span class="routeRank">#{String(index + 1).padStart(2, "0")}</span><span class="routeBadges">{#if route.is_current_best}<span class="bestBadge" data-testid="best-route-badge">{t("Best router", {}, $locale)}</span>{/if}{#if routeUsesOtc(route)}<span class="otcBadge" data-testid="otc-fast-route-badge" title={t("Quoted instantly from the Pay3Flow OTC book", {}, $locale)}><img src={venueIcon(OTC_PROVIDER)} alt="" width="13" height="13" aria-hidden="true" />{t("Pay3Flow OTC", {}, $locale)}</span>{/if}{#if route.profitability}<span class={route.is_current_best ? "bestBadge" : "deltaBadge"}>{profitLabel(route)}</span>{:else if !route.is_current_best}<span class="deltaBadge">{spreadLabel(route.spread_bps, $locale)}</span>{/if}</span></span>
                <span class="routeAmount">{money(route.target_amount_minor, route.target_currency, route.target_amount)}</span>
              </button>
              <div class="routeActionRow">
                <button type="button" class="routeWorkflowButton" disabled={!complete} aria-label={workflowLabel(route)} on:click={(event) => cardClick(event, route)}>
                  <span class="workflow">
                  {#each workflowSteps(route) as step, stepIndex}
                    <span class="workflowPart">
                      {#if stepIndex > 0}<span class="workflowArrow" aria-hidden="true"><svg width="20" height="20" viewBox="0 0 24 24" fill="none"><path d="M3 12h16m-6-6 6 6-6 6" stroke="currentColor" stroke-width="2.8" stroke-linecap="round" stroke-linejoin="round" /></svg></span>{/if}
                      <WorkflowControl asset={step.currency} network={step.network ?? ""} networkLabel={readableNetwork(step.network)} provider={step.provider ?? ""} providerLabel={venueName(step.provider)} iconUrl={step.iconUrl} paymentMethod={step.paymentMethod ?? ""} paymentMethodIcon={step.paymentMethodIcon ?? ""} />
                    </span>
                  {/each}
                  </span>
                </button>
                {#if complete && route.feedback}<div class="routeFeedback" aria-label="Route feedback"><span class="serviceVote routeVote"><button type="button" class:active={route.feedback.viewer_vote === "like"} aria-label="Like this route" aria-pressed={route.feedback.viewer_vote === "like"} title="Like this route" on:click={() => onVote(route, "like")}><img src={likeIcon} alt="" aria-hidden="true" />{#if route.feedback.viewer_vote}<span aria-label={`${compact(route.feedback.likes_total)} likes`}>{compact(route.feedback.likes_total)}</span>{/if}</button><button type="button" class:active={route.feedback.viewer_vote === "dislike"} aria-label="Dislike this route" aria-pressed={route.feedback.viewer_vote === "dislike"} title="Dislike this route" on:click={() => onVote(route, "dislike")}><img src={dislikeIcon} alt="" aria-hidden="true" />{#if route.feedback.viewer_vote}<span aria-label={`${compact(route.feedback.dislikes_total)} dislikes`}>{compact(route.feedback.dislikes_total)}</span>{/if}</button></span></div>{/if}
              </div>
              {#if route.route_fees?.length || route.quote_expires_at}
                <span class="routeQuoteMeta">
                  {#if route.route_fees?.length}Fee {route.route_fees.map((fee) => `${fee.amount} ${fee.asset}`).join(" + ")}{/if}
                  {#if route.quote_expires_at}, Quote expires {new Date(route.quote_expires_at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false })}{/if}
                </span>
              {/if}
              </div>
            </div></li>
          {/each}
          <!-- Futures result cards paused by product decision; retain draft markup for later.
          {#each futuresOpportunities as opportunity, index (`${opportunity.contract}-${opportunity.long_venue}-${opportunity.short_venue}`)}
            <li animate:flip={{ duration: routeFlipDuration, easing: quintOut }} in:fly={{ y: 18, duration: routeEnterDuration(), delay: reduceMotion() ? 0 : (index % 4) * 30, easing: quintOut }}>
              <div class="routeCardShell">
                <article class="routeCard futuresCard" data-testid="futures-opportunity">
                  <div class="routeCardMain">
                    <span class="routeTopline">
                      <span class="routeRank">#{String(routes.length + index + 1).padStart(2, "0")}</span>
                      <span class="routeBadges">
                        <span class="bestBadge">{t("Perpetual futures spread", {}, $locale)}</span>
                        <span class="deltaBadge">+{(opportunity.spread_bps / 100).toFixed(3)}%</span>
                      </span>
                    </span>
                    <span class="routeAmount">{opportunity.contract} · {t("Estimated gross profit", {}, $locale)} +{opportunity.estimated_gross_profit_usdt.toLocaleString($locale === "ru" ? "ru-RU" : $locale === "hy" ? "hy-AM" : "en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 })} USDT</span>
                  </div>
                  <div class="routeActionRow futuresActionRow">
                    <div class="workflow">
                      <span class="workflowPart">
                        {#if opportunity.long_url}
                          <a href={opportunity.long_url} target="_blank" rel="noopener noreferrer"><img src={venueIcon(opportunity.long_venue)} alt="" width="20" height="20" />{t("Long on {venue}", { venue: venueName(opportunity.long_venue) }, $locale)} · Ask {opportunity.long_ask.toLocaleString("en-US", { maximumFractionDigits: 8 })}</a>
                        {:else}
                          <span><img src={venueIcon(opportunity.long_venue)} alt="" width="20" height="20" />{t("Long on {venue}", { venue: venueName(opportunity.long_venue) }, $locale)} · Ask {opportunity.long_ask.toLocaleString("en-US", { maximumFractionDigits: 8 })}</span>
                        {/if}
                      </span>
                      <span class="workflowArrow" aria-hidden="true">→</span>
                      <span class="workflowPart">
                        {#if opportunity.short_url}
                          <a href={opportunity.short_url} target="_blank" rel="noopener noreferrer"><img src={venueIcon(opportunity.short_venue)} alt="" width="20" height="20" />{t("Short on {venue}", { venue: venueName(opportunity.short_venue) }, $locale)} · Bid {opportunity.short_bid.toLocaleString("en-US", { maximumFractionDigits: 8 })}</a>
                        {:else}
                          <span><img src={venueIcon(opportunity.short_venue)} alt="" width="20" height="20" />{t("Short on {venue}", { venue: venueName(opportunity.short_venue) }, $locale)} · Bid {opportunity.short_bid.toLocaleString("en-US", { maximumFractionDigits: 8 })}</span>
                        {/if}
                      </span>
                    </div>
                  </div>
                  <small class="routeQuoteMeta">{t("Gross estimate excludes fees, funding, slippage and liquidation risk.", {}, $locale)}</small>
                </article>
              </div>
            </li>
          {/each}
          {#if futuresLoading}
            <li aria-live="polite"><div class="routeCard futuresCard" data-testid="futures-searching">{t("Comparing perpetual futures quotes…", {}, $locale)}</div></li>
          {/if}
          {#if futuresError}
            <li><div class="routeCard futuresCard futuresError" role="status">{t("Futures quotes are temporarily unavailable.", {}, $locale)}</div></li>
          {/if}
          -->
        </ul>
        {#if selectedVenueId && visibleRoutes.length === 0}<p class="venueFilterEmpty">No ranked routes from {selectedVenueName} for this amount and payment method.</p>{/if}
      </div>
    {:else if searching}
      <div class="routeLoading" role="status" aria-live="polite" aria-label={t("Searching live routes", {}, $locale)}>
        <LogoLoader size={72} label={t("Searching live routes", {}, $locale)} />
        <p>{t("Searching live routes", {}, $locale)}</p>
      </div>
    {:else}
      <div class="emptyState">
        <div class="routePreview" class:idle={!hasAmount} aria-hidden="true">
          <svg viewBox="0 0 360 160" fill="none" stroke-linecap="round" stroke-linejoin="round">
            <g class="alternatives" stroke-width="1.5" stroke-dasharray="3 6">
              <path d="M56 80C112 80 96 24 152 24H208C264 24 248 80 304 80"/>
              <path d="M56 80C112 80 96 136 152 136H208C264 136 248 80 304 80"/>
            </g>
            <circle class="waypoint" cx="180" cy="24" r="6"/>
            <circle class="waypoint" cx="144" cy="136" r="6"/>
            <circle class="waypoint" cx="216" cy="136" r="6"/>
            <path class="track" d="M56 80H304" stroke-width="2"/>
            <path class="signal" d="M56 80H304" stroke-width="4" stroke-dasharray="9 115"/>
            <rect x="156" y="56" width="48" height="48" rx="14" fill="var(--color-accent)" transform="rotate(45 180 80)"/>
            <path d="M168 75H191L185 69M192 85H169L175 91" stroke="#172009" stroke-width="2.5"/>
          </svg>
          {#each [sourceCurrency, targetCurrency] as currency}
            <span class="endpoint">
              <img src={fiatFlagUrl(currency) ?? assetIcon(currency)} alt="" />
              {currency}
            </span>
          {/each}
        </div>
        <div><strong>{t(searched && hasAmount ? searchIncomplete ? "Search incomplete" : "No routes found" : hasAmount ? "Preparing market scan" : "Find your route", {}, $locale)}</strong><p>{t(searched && hasAmount ? searchIncomplete ? "Some sources are still being checked. Refresh routes to continue the search." : circularSearch ? "No profitable quoted cycle was found for this amount and selected providers." : "No compatible live offers were found for this amount and payment method." : hasAmount ? "Pay3Flow is ready to compare entry assets, venues and recipient payout options." : "Choose currencies and enter an amount. We’ll compare available routes for you.", {}, $locale)}</p>
          {#if !hasAmount}
            <button type="button" class="enterAmount" on:click={() => document.getElementById("exchange-amount")?.focus()}>
              {t("Enter an amount", {}, $locale)} <span aria-hidden="true">↗</span>
            </button>
          {/if}
        </div>
      </div>
    {/if}
  </div>
</aside>

<style>
/* Futures result styling paused with the result cards.
.futuresCard .workflowPart :global(a),
.futuresCard .workflowPart > span {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  color: inherit;
}

.futuresCard .workflowPart :global(a:hover) {
  color: var(--color-accent-text);
}

.futuresCard .workflowPart img {
  flex: 0 0 auto;
  border-radius: 50%;
}

.futuresActionRow .workflow {
  align-items: center;
}

.futuresError {
  color: var(--color-danger, #c44);
}
*/

.side {
  position: relative;
  z-index: 20;
  display: flex;
  min-width: 0;
  overflow: visible;
  font-family: var(--font-sans);
  opacity: 0;
  transform: translateX(10px);
  transition: opacity 0.35s ease, transform 0.35s ease;
}

.side.active {
  opacity: 1;
  transform: translateX(0);
}

.panel {
  position: relative;
  display: flex;
  width: 100%;
  height: 720px;
  min-width: 0;
  flex-direction: column;
  padding: 20px;
  overflow: visible;
  border: 1px solid rgba(255, 255, 255, 0.72);
  border-radius: var(--radius-card);
  background: #1b1e1a;
  box-shadow: none;
  color: #fff;
  isolation: isolate;
}

.panelTop,
.routeTopline,
.liveBadge,
.searchBadge,
.readyBadge {
  display: flex;
  align-items: center;
}

.panelTop {
  position: relative;
  z-index: 40;
  min-height: 48px;
  align-items: flex-start;
  justify-content: space-between;
  gap: 18px;
}

.panelHeading {
  display: flex;
  min-width: 0;
  flex: 1 1 auto;
  flex-direction: column;
  gap: 3px;
}

.sendDirection { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; }
.sendCurrency { display: inline-flex; align-items: center; gap: 6px; white-space: nowrap; }
.sendCurrency img { display: block; flex: 0 0 auto; border-radius: 50%; object-fit: contain; }
.sendArrow { display: inline-flex; align-items: center; color: var(--color-text-soft); }

.panelActions {
  display: flex;
  align-items: flex-start;
  justify-content: flex-end;
  gap: 8px;
  flex: 0 0 auto;
}

.activityButton { display: none; width: 32px; height: 32px; flex: 0 0 auto; place-items: center; padding: 0; border: 0; border-radius: 9px; background: transparent; color: var(--color-text-soft); cursor: pointer; transition: color 0.14s ease, background 0.14s ease; }
.activityButton img { display: block; width: 18px; height: 18px; object-fit: contain; filter: brightness(0); }
:global(html[data-theme="dark"]) .activityButton img { filter: brightness(0) invert(1); }
.activityButton:focus-visible { outline: var(--focus-ring-width) solid var(--color-focus); outline-offset: 2px; color: var(--color-text); background: var(--color-panel-soft); }
@media (max-width: 980px) { .activityButton { display: grid; } }

.headingRow {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 10px;
}

.resultSummary {
  display: flex;
  align-items: center;
  min-height: 24px;
  flex-wrap: wrap;
  gap: 7px;
  position: relative;
  margin-left: auto;
}

.routeCountButton {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 3px 8px;
  border: 0;
  border-radius: 7px;
  background: transparent;
  color: rgba(255, 255, 255, 0.66);
  font-family: inherit;
  font-size: 12px;
  font-weight: 600;
  line-height: 1.4;
  cursor: pointer;
  transition: color 0.14s ease, background 0.14s ease;
}

.routeCountButton:hover { color: var(--color-accent); background: var(--color-accent-soft); }

.routeCountButton:focus-visible { outline: var(--focus-ring-width) solid var(--color-accent); outline-offset: 2px; color: var(--color-accent); }

.routeCountText {
  font-variant-numeric: tabular-nums;
  font-size: inherit;
  font-weight: inherit;
  color: inherit;
}

.routeCountState { color: inherit; font-variant-numeric: tabular-nums; }

.legalWarning {
  display: grid;
  width: 30px;
  height: 30px;
  flex: 0 0 auto;
  place-items: center;
  padding: 0;
  border: 1px solid rgba(255, 199, 0, 0.42);
  border-radius: 9px;
  background: rgba(255, 199, 0, 0.12);
  cursor: pointer;
  transition: border-color 0.16s ease, background 0.16s ease, transform 0.16s ease;
}

.legalWarning:hover {
  border-color: #ffc700;
  border-width: var(--border-highlight-width);
  background: rgba(255, 199, 0, 0.2);
  transform: translateY(-1px);
}

.legalWarning img {
  filter: brightness(0) saturate(100%) invert(76%) sepia(91%) saturate(1160%) hue-rotate(355deg) brightness(101%) contrast(99%);
}

.legalWarning:focus-visible {
  outline: var(--focus-ring-width) solid var(--color-focus);
  outline-offset: 2px;
}

.venueFilterClear {
  width: fit-content;
  padding: 2px 0;
  border: 0;
  background: none;
  color: var(--color-accent-text);
  font-size: 12px;
  font-weight: 700;
  cursor: pointer;
}

.venueFilterEmpty {
  padding: 16px;
  color: var(--color-text-soft);
  font-size: 12px;
}

.panelTop strong {
  font-size: 16px;
  font-weight: 700;
  letter-spacing: -0.025em;
}

.panelTop small {
  color: rgba(255, 255, 255, 0.68);
  font-size: 12px;
}

.panelTop .resultLimit {
  color: rgba(255, 255, 255, 0.42);
  font-size: 12px;
}

.liveBadge,
.searchBadge,
.readyBadge {
  min-height: 30px;
  flex: 0 0 auto;
  gap: 7px;
  padding: 0 10px;
  border: 1px solid rgba(255, 255, 255, 0.08);
  border-radius: var(--radius-pill);
  background: rgba(255, 255, 255, 0.06);
  color: rgba(255, 255, 255, 0.62);
  font-size: 12px;
  font-weight: 800;
  letter-spacing: 0.08em;
  text-transform: uppercase;
}

.liveBadge i,
.searchBadge i,
.readyBadge i {
  width: 6px;
  height: 6px;
  border-radius: 50%;
}

.liveBadge i {
  background: var(--color-accent);
  box-shadow: none;
}

.searchBadge i {
  background: #a28dff;
  box-shadow: none;
  animation: pulse 1s ease-in-out infinite;
}

.readyBadge i {
  background: rgba(255, 255, 255, 0.35);
}

.routeGroups {
  scrollbar-color: var(--route-scroll-color, #b5f500) var(--color-panel);
  min-height: 0;
  flex: 1;
  margin-top: 14px;
  padding-right: 6px;
  overflow-y: auto;
  overflow-anchor: none;
  overscroll-behavior: contain;
  scrollbar-gutter: stable;
  contain: layout paint;
  transform: translateZ(0);
}

.routeGroups:focus-visible {
  outline: var(--focus-ring-width) solid var(--color-focus);
  outline-offset: 4px;
  border-radius: 18px;
}

.routeList {
  display: flex;
  flex-direction: column;
  gap: 9px;
  margin: 0;
  padding: 0 0 2px;
  list-style: none;
}

.routeList > li {
  content-visibility: auto;
  contain-intrinsic-size: 0 132px;
  will-change: transform, opacity;
}

.routeCardShell {
  display: flex;
  position: relative;
  width: 100%;
  min-width: 0;
  flex-direction: column;
  gap: 7px;
}

.routeCard {
  position: relative;
  display: flex;
  width: 100%;
  box-sizing: border-box;
  flex-direction: column;
  gap: 8px;
  padding: 15px;
  overflow: hidden;
  border: 1px solid transparent;
  border-radius: 20px;
  background: transparent;
  color: #fff;
  text-align: left;
  transition: border-color 0.16s ease, background 0.16s ease, transform 0.16s ease;
}

.routeCardMain {
  display: flex;
  width: 100%;
  flex-direction: column;
  gap: 8px;
  padding: 0;
  border: 0;
  background: transparent;
  color: inherit;
  text-align: left;
}

.routeActionRow {
  display: flex;
  width: 100%;
  min-width: 0;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}

.routeWorkflowButton {
  display: block;
  min-width: 0;
  flex: 1 1 auto;
  padding: 0;
  border: 0;
  background: transparent;
  color: inherit;
  cursor: pointer;
  font: inherit;
  text-align: left;
}

.routeWorkflowButton:disabled {
  cursor: default;
  opacity: 1;
}

.routeFeedback {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 5px 12px;
  flex: 0 0 auto;
  margin: 0;
  color: rgba(255, 255, 255, 0.58);
  font-family: var(--font-mono);
  font-size: 12px;
}

.serviceVote {
  display: inline-flex;
  align-items: center;
  gap: 8px;
}

.routeVote {
  padding: 2px;
  border: 1px solid rgba(255, 255, 255, 0.1);
  border-radius: 8px;
  background: rgba(255, 255, 255, 0.04);
}

.serviceVoteName {
  overflow: hidden;
  font-weight: 750;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.serviceVote button {
  display: inline-flex;
  min-width: 32px;
  min-height: 32px;
  align-items: center;
  justify-content: center;
  gap: 3px;
  padding: 2px 4px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: inherit;
  font-family: inherit;
  font-size: 12px;
}

.serviceVote button:hover {
  background: rgba(255, 255, 255, 0.07);
}

.serviceVote button.active {
  background: var(--color-accent-soft);
  color: var(--color-accent-text);
}

.serviceVote img {
  width: 14px;
  height: 14px;
  object-fit: contain;
  filter: brightness(0) saturate(100%) invert(34%) sepia(9%) saturate(956%) hue-rotate(72deg) brightness(91%) contrast(88%);
}

.routeBest {
  border-color: color-mix(in srgb, var(--color-accent) 30%, transparent);
  border-width: var(--border-highlight-width);
  background: linear-gradient(135deg, var(--color-accent-soft), rgba(255, 255, 255, 0.04));
}

.selected {
  border-color: var(--color-accent);
  border-width: var(--border-highlight-width);
  box-shadow: none;
}

.routeTopline,
.routeFooter {
  position: relative;
  z-index: 1;
  justify-content: space-between;
  gap: 10px;
}

.routeRank {
  color: rgba(255, 255, 255, 0.32);
  font-family: var(--font-mono);
  font-size: 12px;
}

.routeBadges {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: flex-end;
  gap: 5px;
}

.bestBadge,
.deltaBadge,
.otcBadge {
  padding: 4px 8px;
  border-radius: var(--radius-pill);
  font-size: 12px;
  font-weight: 850;
  letter-spacing: 0.07em;
  text-transform: uppercase;
}

.otcBadge {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 4px 9px 4px 5px;
  background: rgba(181, 245, 0, 0.14);
  box-shadow: inset 0 0 0 1px rgba(181, 245, 0, 0.45);
  color: var(--color-accent-text);
}

.otcBadge img {
  width: 15px;
  height: 15px;
  border-radius: 50%;
}

.bestBadge {
  background: var(--color-accent);
  color: #171717;
}

.deltaBadge {
  background: rgba(255, 255, 255, 0.07);
  color: rgba(255, 255, 255, 0.52);
}

.routeAmount {
  position: relative;
  z-index: 1;
  overflow: hidden;
  padding-bottom: 10px;
  border-bottom: 1px solid rgba(255, 255, 255, 0.1);
  cursor: pointer;
  font-family: var(--font-sans);
  font-size: 22px;
  font-weight: 700;
  letter-spacing: -0.05em;
  text-overflow: ellipsis;
  white-space: nowrap;
  transition: color 0.15s ease;
}

.routeAmount:hover {
  color: var(--color-accent-text);
}

.workflow {
  position: relative;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px 8px;
  padding-top: 1px;
  width: 100%;
  min-width: 0;
  z-index: 1;
  color: rgba(255, 255, 255, 0.55);
  font-size: 12px;
  line-height: 1;
}

.routeQuoteMeta {
  position: relative;
  z-index: 1;
  overflow: hidden;
  color: rgba(255, 255, 255, 0.42);
  font-size: 12px;
  line-height: 1.4;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.workflowPart {
  display: inline-flex;
  min-width: 0;
  align-items: center;
}

.workflowPart {
  max-width: 100%;
  gap: 6px;
}


.routeGroups::-webkit-scrollbar { width: 8px; }
.routeGroups::-webkit-scrollbar-track { background: var(--color-panel); }
.routeGroups::-webkit-scrollbar-thumb { background: var(--route-scroll-color, #b5f500); border-radius: 8px; }

.workflowArrow {
  display: inline-grid;
  width: 20px;
  height: 20px;
  flex: 0 0 auto;
  place-items: center;
  color: var(--color-text);
}


.workflowArrow svg {
  display: block;
  width: 100%;
  height: 100%;
}

.routeLoading {
  display: flex;
  min-height: 0;
  flex: 1;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 16px;
  padding: 32px 8px;
  color: var(--color-text-soft);
  text-align: center;
}

.routeLoading p {
  margin: 0;
  font-family: var(--font-mono);
  font-size: 12px;
  letter-spacing: 0.01em;
}

.emptyState {
  display: flex;
  min-height: 0;
  flex: 1;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 24px;
  padding: 32px 8px;
  text-align: center;
}

.routePreview {
  position: relative;
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex: 0 0 auto;
  width: min(100%, 390px);
  aspect-ratio: 360 / 160;
}
.routePreview::before {
  content: "";
  position: absolute;
  inset: -18% -5%;
  background: radial-gradient(var(--color-border-strong) 1px, transparent 1px) center / 14px 14px,
    radial-gradient(ellipse, var(--color-accent-soft), transparent 62%);
  mask-image: radial-gradient(ellipse, black, transparent 72%);
}
.routePreview svg { position: absolute; width: 100%; }
.alternatives, .waypoint { stroke: var(--color-border-strong); }
.waypoint { fill: var(--color-panel); stroke-width: 2; }
.track { stroke: var(--color-accent-strong); }
.signal { stroke: var(--color-accent-text); }
@media (prefers-reduced-motion: no-preference) {
  .idle .signal { animation: traceRoute 2.2s linear infinite; }
}
@keyframes traceRoute { to { stroke-dashoffset: -124; } }
.endpoint {
  position: relative;
  display: grid;
  justify-items: center;
  gap: 7px;
  min-width: 22%;
  padding: 12px 6px;
  background: var(--color-panel);
  border: 1px solid var(--color-border-strong);
  border-radius: 17px;
  box-shadow: 0 6px 16px #0001;
  font: 600 13px var(--font-mono);
  color: var(--color-text);
}
.endpoint img { width: 30px; height: 30px; object-fit: cover; border-radius: 50%; }
.enterAmount {
  display: inline-flex;
  align-items: center;
  gap: 12px;
  margin-top: 20px;
  padding: 0 18px;
  min-height: 44px;
  border: 1px solid var(--color-border-strong);
  border-radius: 24px;
  background: var(--color-panel);
  color: var(--color-text);
  font-size: 13px;
  font-weight: 600;
  cursor: pointer;
}
.enterAmount span { color: var(--color-accent-text); font-size: 18px; }
.enterAmount:hover, .enterAmount:focus-visible { background: var(--color-accent-soft); border-color: var(--color-accent-strong); }

.emptyState > div:last-child { width: 100%; max-width: 280px; }
.emptyState strong {
  display: block;
  color: var(--color-text);
  font-size: 22px;
  font-weight: 650;
  line-height: 1.5;
  letter-spacing: -.025em;
  overflow-wrap: anywhere;
}

.emptyState p {
  margin: 8px 0 0;
  color: var(--color-text-soft);
  font-size: 13px;
  line-height: 1.65;
  text-wrap: pretty;
  overflow-wrap: anywhere;
}

@keyframes pulse {
  0%, 100% { opacity: 0.5; transform: scale(0.8); }
  50% { opacity: 1; transform: scale(1.15); }
}

@media (max-width: 980px) {
  .panel {
    height: 580px;
  }
}

@media (max-width: 640px) {
  .panel {
    height: 520px;
    padding: 15px;
    border-radius: 25px;
  }

  .workflow {
    white-space: normal;
  }
}

/* The route board follows the same paper-and-lime language as the exchange card. */
.panel {
  height: 690px;
  padding: 24px;
  border-color: var(--color-border-strong);
  border-radius: var(--radius-card);
  background: rgba(255, 255, 255, 0.96);
  box-shadow: none;
  color: var(--color-text);
}

.panelTop strong {
  color: var(--color-text);
}

.panelTop small,
.routeFeedback {
  color: var(--color-text-soft);
}

.routeVote {
  border-color: var(--color-border);
  background: #f4f8f1;
}

.panelTop {
  transform: translateY(-5px);
}

.liveBadge,
.searchBadge,
.readyBadge {
  border-color: var(--color-border);
  background: #f4f8f1;
  color: var(--color-text-soft);
}

.liveBadge i {
  box-shadow: none;
}

.searchBadge i {
  box-shadow: none;
}

.routeList {
  gap: 8px;
}

.routeCard {
  padding: 15px;
  border-color: var(--color-border);
  border-radius: 10px;
  background: #fbfcfa;
  color: var(--color-text);
  transition: border-color 0.16s ease, background 0.16s ease, transform 0.16s ease, box-shadow 0.16s ease;
}

.routeFeedback {
  color: var(--color-text-soft);
}

.serviceVoteName {
  color: var(--color-text-soft);
}

.serviceVote button:hover {
  background: var(--color-panel-soft);
  color: var(--color-text);
}

.serviceVote button.active {
  background: var(--color-accent-soft);
  color: var(--color-accent-text);
}

.routeBest {
  border-color: #b5d27d;
  border-width: var(--border-highlight-width);
  background: #f3f9e8;
}

.selected {
  border-color: var(--color-accent-text);
  box-shadow: none;
  border-width: var(--focus-ring-width);
}

.routeRank,
.workflow {
  color: var(--color-text-faint);
}


.bestBadge {
  background: var(--color-accent);
  color: #171717;
}

.deltaBadge {
  background: #eef4e9;
  color: var(--color-text-soft);
}

.routeAmount {
  color: var(--color-text);
  border-bottom-color: var(--color-border);
}

@media (max-width: 640px) {
  .panel {
    height: 520px;
    padding: 16px;
  }

  .routeActionRow {
    gap: 5px;
  }

  .workflow {
    gap: 3px;
  }

  .workflow:has(> .workflowPart:nth-child(2):last-child) {
    flex-wrap: nowrap;
  }

  .workflow:has(> .workflowPart:nth-child(2):last-child) > .workflowPart:first-child {
    flex-shrink: 0;
  }

  .workflowPart {
    gap: 2px;
  }


  .workflowArrow {
    width: 13px;
    height: 13px;
  }
}

@media (prefers-reduced-motion: reduce) {
  .routeList > li,
  .routeCard {
    animation: none;
    transition: none;
  }
}

:global(html[data-theme="dark"]) .panel {
  border-color: var(--color-border-strong);
  background: rgba(25, 25, 25, 0.96);
  box-shadow: none;
}

:global(html[data-theme="dark"]) .routeCard {
  border-color: #383838;
  background: #202020;
}

:global(html[data-theme="dark"]) .routeFeedback,
:global(html[data-theme="dark"]) .serviceVoteName {
  color: rgba(255, 255, 255, 0.58);
}

:global(html[data-theme="dark"]) .routeVote {
  border-color: #383838;
  background: rgba(255, 255, 255, 0.04);
}

:global(html[data-theme="dark"]) .serviceVote button:hover {
  background: rgba(255, 255, 255, 0.07);
  color: var(--color-text);
}

:global(html[data-theme="dark"]) .serviceVote button.active {
  background: var(--color-accent-soft);
  color: var(--color-accent-text);
}

:global(html[data-theme="dark"]) .serviceVote img {
  filter: brightness(0) invert(1);
}

:global(html[data-theme="dark"]) .routeBest,
:global(html[data-theme="dark"]) .selected {
  border-color: rgba(181, 245, 0, 0.38);
  background: rgba(181, 245, 0, 0.08);
}

:global(html[data-theme="dark"]) .routeRank,
:global(html[data-theme="dark"]) .deltaBadge {
  background: #2b2b2b;
}

:global(html[data-theme="dark"]) .panelTop small,
:global(html[data-theme="dark"]) .routeFeedback {
  color: rgba(255, 255, 255, 0.58);
}

:global(html[data-theme="dark"]) .workflow,
:global(html[data-theme="dark"]) .workflowPart {
  background: transparent;
}


.panelTop { transform: none; padding-bottom: 16px; border-bottom: 1px solid var(--color-border); }
.routeGroups { padding: 12px 6px 12px 0; border-bottom: 1px solid var(--color-border); }
.routeQuoteMeta { overflow-wrap: anywhere; }
:global(html[data-theme="dark"]) .venueFilterClear { color: var(--color-accent-text); }
@media (pointer: coarse) {
  .activityButton, .legalWarning { width: 44px; height: 44px; }
  .panelActions { margin-right: -4px; }
  .serviceVote button { min-width: 44px; min-height: 44px; }
}

@media (max-width: 980px) {
  .routeCard { gap: 12px; padding: 12px; }
  .routeTopline { align-items: start; gap: 8px; }
  .routeBadges { flex: 1; min-width: 0; justify-content: flex-end; }
  .bestBadge, .deltaBadge, .otcBadge { max-width: 100%; white-space: normal; overflow-wrap: anywhere; text-align: right; line-height: 1.45; }
  .routeAmount { max-width: 100%; font-size: clamp(22px, 6vw, 28px); overflow-wrap: anywhere; }
  .routeActionRow { flex-direction: column; align-items: stretch; gap: 10px; }
  .routeWorkflowButton { width: 100%; flex: initial; }
  .routeFeedback { justify-content: flex-end; padding-top: 8px; border-top: 1px solid var(--color-border); }
  .routeVote { gap: 8px; padding: 0; border: 0; background: transparent; }
  .workflowPart { width: 100%; gap: 8px; }
  .workflowPart:first-child { padding-left: 28px; }
  .workflowArrow { width: 20px; flex: 0 0 20px; }
  .workflow { flex-wrap: wrap; gap: 8px; }
  .workflow:has(> .workflowPart:nth-child(2):last-child) { flex-wrap: wrap; }
  .panelTop { gap: 12px; }
  .resultSummary { gap: 8px; }
}
</style>
