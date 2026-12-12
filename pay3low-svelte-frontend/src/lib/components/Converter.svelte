<script lang="ts">
  import { mergeDiscoveryRoutes, asExchangeResponse, type DiscoveryQuery, type DiscoveryRoute } from "$lib/discovery";
  import { searchDiscovery } from "$lib/discovery-client";
  import { browser } from "$app/environment";
  import { afterUpdate, onMount, onDestroy, tick } from "svelte";
  import { quintOut } from "svelte/easing";
  import { fly, slide } from "svelte/transition";
  import { fetchCorridors, fetchMarketPrices, fetchP2pRoutes, fetchProviders, recordInstructionOpen, recordServiceOpen, setRouteVote, streamP2pRoutes, type ExchangeCorridor, type P2pRouteSearchResponse, type ProviderDefinition, type ProviderGuidance, type RouteCandidate, type ServiceLink, type ServiceStats, type ServiceVote, type VenueSearchStatus } from "$lib/exchange";
  import { FALLBACK_NETWORK, fetchNetworks, type CryptoNetwork } from "$lib/networks";
  import { assetIcon, networkIcon, venueIcon } from "$lib/icons";
  import { fetchPaymentMethods, paymentMethodFavicon, type PaymentMethod } from "$lib/payment-methods";
  import { getAnonymousUserId, registerAnonymousUser } from "$lib/anonymous-user";
  import { locale, t, setLocale } from "$lib/i18n";
  import { homeContent } from "$lib/home-content";
  import { SearchResponseMetrics } from "$lib/response-metrics";
  import { providerRouteLegs } from "$lib/provider-route-legs";
  import { buildRouteTutorial } from "$lib/route-tutorial";
  import { canOpenSwap } from "$lib/swap-embed";
  import { fetchRouteSearchActivity, SEARCH_ACTIVITY_PERIODS, type RouteSearchActivityHour, type SearchActivityPeriod } from "$lib/route-activity";
  import { recordTrendSearch } from "$lib/trends/activity";
  // Futures are paused by product decision; keep this import for the resumed integration.
  // import { searchFutures, type FuturesOpportunity } from "$lib/futures-search";
  import { fiatFlagUrl } from "$lib/currency-flags";
  import { lockPageScroll } from "$lib/page-scroll-lock";
  import type { ExchangeShareState } from "$lib/exchange-share";
  import { parseExchangeHash, guideHash, guideRoutePath, sharedIdentifiers } from "$lib/guide-link";
  import { refreshCounter } from "$lib/refresh-counter";
  import ExchangeFlowBridge from "./ExchangeFlowBridge.svelte";
  import SidePanel from "./SidePanel.svelte";
  import SearchActivityChart from "./SearchActivityChart.svelte";
  import SearchActivityModal from "./SearchActivityModal.svelte";
  import VenueListModal from "./VenueListModal.svelte";
  import CurrencyPicker from "./CurrencyPicker.svelte";
  import ReferenceRates from "./ReferenceRates.svelte";
  import { formatTokenMarketValue, formatUsdAmount, formatUsdMarketValue, sanitizeDecimalInput, tokenAmountForUsd } from "$lib/usd-amount";
  import NetworkPicker from "./NetworkPicker.svelte";
  import ScrambleHeadline from "./ScrambleHeadline.svelte";
  import { wallets } from "$lib/wallet-session";
  import { readWalletBalance, walletFamily } from "$lib/wallet-execution";
  import { balanceInputValue, resolveWalletToken } from "$lib/token-catalog";
  import { hotkey } from "$lib/shortcuts";

  export let onGuideChange: (active: boolean) => void = () => {};
  export let guideActive = false;
  let guideRequested = browser && Boolean(parseExchangeHash(window.location.hash)?.guide);
  let pendingGuide = browser ? parseExchangeHash(window.location.hash) : null;
  let lastLocationHash = browser ? window.location.hash : "";
  let guideUnavailable = Boolean(pendingGuide?.guide && !pendingGuide.amount);
  $: guideActive = guideRequested;
  $: onGuideChange(guideActive);

  export let onShareStateChange: (state: ExchangeShareState | null) => void = () => {};
  export let onPaymentMethodsLoaded: (items: PaymentMethod[]) => void = () => {};
  export let onProvidersLoaded: (items: ProviderDefinition[]) => void = () => {};
  export let onBelarusP2pWarningChange: (show: boolean) => void = () => {};
  export let onOpenBelarusP2pWarning: () => void = () => {};

  let discoveryRows: DiscoveryRoute[] = [];
  let discoveryCursor: string | null = null;
  let discoverySignature = "";
  let searchIncomplete = false;
  const isAnyMethod = (method: PaymentMethod | null | undefined) => Boolean(method?.id.startsWith("any-"));
  function anyMethod(currency: string): PaymentMethod {
    return {id:`any-${currency}`,name:"Any method",country:"GLOBAL",currency,role:"both",kind:"bank",color:"#272727",initials:"ANY",iconUrl:"/icons/assets/any.svg",p2pQuery:""};
  }
  // Keep previously shared discovery URLs usable inside the existing converter.
  onMount(() => {
    if (!location.hash.startsWith("#/discover")) return;
    const old = new URLSearchParams(location.hash.split("?")[1]);
    const source = old.get("source_fiat") || "ANY", target = old.get("target_fiat") || "ANY";
    const params = new URLSearchParams({amount:old.get("source_amount") || "1000",from:old.get("source_payment_method") || `any-${source}`,to:old.get("target_payment_method") || `any-${target}`});
    if (old.get("source_network")) params.set("fromNetwork",old.get("source_network")!);
    if (old.get("target_network")) params.set("toNetwork",old.get("target_network")!);
    history.replaceState(null,"",`/#/swap/${encodeURIComponent(source)}/${encodeURIComponent(target)}?${params}`);
  });

  type RefreshSeconds = number;
  type PickerSide = "source" | "target" | null;
  type AmountSide = "source" | "target";
  const REFRESH_OPTIONS: RefreshSeconds[] = [0, 5, 15, 30, 60, 300];
  type P2pSource = string;
  type ExchangeMethod = "p2p" | "exchanger" | "swap" | "spot";
  type ProviderSearchMode = "selectable" | "always_on" | "catalog_only";
  type P2pSourceOption = { id: P2pSource; label: string; iconUrl: string; searchable: boolean; searchMode: ProviderSearchMode; feeDescription?: string };
  // Reveal routes a few at a time so live batches glide in instead of jumping.
  const INITIAL_ROUTE_BATCH_SIZE = 5;
  const ROUTE_BATCH_SIZE = 4;
  const ROUTE_BATCH_DELAY_MS = 40;
  // Always search the full action depth; the backend streams results as they
  // land, so a wider search never delays the first routes.
  const MAX_ROUTE_ACTIONS = 8;
  const INTERNAL_DISCOVERY_SOURCES = new Set(["fmatch", "database_cache", "provider_fallback", "provider"]);
  let INTERMEDIARY_ASSETS: string[] = [];
  const EXCHANGE_METHODS: ExchangeMethod[] = ["p2p", "exchanger", "swap", "spot"];
  const EXCHANGE_METHOD_LABELS: Record<ExchangeMethod, string> = { p2p: "P2P", exchanger: "Exchangers", swap: "Swap", spot: "Spot" };
  function exchangeMethodLabel(method: ExchangeMethod): string { return t(EXCHANGE_METHOD_LABELS[method], {}, activeLocale); }
  let paymentMethods: PaymentMethod[] = [];
  let paymentCatalogError = "";
  let paymentCatalogLoading = true;
  const STORAGE = { amount: "pay3flow.exchange.amount", refresh: "pay3flow.exchange.refresh-seconds", activityPeriod: "pay3flow.exchange.activity-period", activityVisible: "pay3flow.exchange.activity-visible", routesVisible: "pay3flow.exchange.routes-visible", sources: "pay3flow.exchange.p2p-sources", knownSources: "pay3flow.exchange.known-p2p-sources", methods: "pay3flow.exchange.methods.v2", corridor: "pay3flow.exchange.corridor", sourceMethod: "pay3flow.exchange.source-method", targetMethod: "pay3flow.exchange.target-method", sourceNetwork: "pay3flow.exchange.source-network", targetNetwork: "pay3flow.exchange.target-network", direction: "pay3flow.exchange.direction-reversed", assets: "pay3flow.exchange.intermediary-assets" };

  let corridors: ExchangeCorridor[] = [];
  let corridorId = "";
  let amount = "0";
  let targetAmount = "0";
  let amountSide: AmountSide = "source";
  let sourceAmountUsd = false;
  let sourceUsdEntry = "";
  let sourceAmountFocused = false;
  let targetAmountFocused = false;
  let targetAmountNeedsRate = false;
  let targetProbeAmount: number | null = null;
  let targetRefinementAttempts = 0;
  let targetQuoteRouteKey: string | null = null;
  let routes: RouteCandidate[] = [];
  let referenceRoutes: RouteCandidate[] = [];
  let routesFound = 0;
  let selected: RouteCandidate | null = null;
  let selectionPinnedByUser = false;
  let instructionsRoute: RouteCandidate | null = null;
  let sourceMethodId = "am-ameriabank-usd-account";
  let targetMethodId = "am-ameriabank";
  let directionReversed = false;
  let methodPicker: PickerSide = null;
  let currencyPicker: PickerSide = null;
  let networkPicker: PickerSide = null;
  let networks: CryptoNetwork[] = [FALLBACK_NETWORK];
  let sourceNetworkId = FALLBACK_NETWORK.id;
  let targetNetworkId = FALLBACK_NETWORK.id;
  let settingsOpen = false;
  let exchangesOpen = false;
  let showBelarusP2pWarning = false;
  let refreshSeconds: RefreshSeconds = 15;
  let customRefreshInput = "";
  let settingsQuery = "";
  let exchangesQuery = "";
  let p2pSources: P2pSourceOption[] = [];
  let venueNames: Record<string, string> = {};
  let venueUrls: Record<string, string> = {};
  let providerGuidance: Record<string, ProviderGuidance> = {};
  let selectedSources: P2pSource[] = [];
  let selectedExchangeMethods: ExchangeMethod[] = [...EXCHANGE_METHODS];
  let selectedIntermediaryAssets: string[] = [];
  let searching = false;
  let awaitingFirstRoute = false;
  let lastUpdatedAt: number | null = null;
  let searchStartedAt: number | null = null;
  let clock = Date.now();
  let error: string | null = null;
  let anonymousId = "";
  let activityHours: RouteSearchActivityHour[] = [];
  let activityPeriod: SearchActivityPeriod = "1w";
  let activityLoading = false;
  let activityError = false;
  let activityKey = "";
  let activityDisplayKey = "";
  let activityController: AbortController | null = null;
  let activityModalOpen = false;
  let venueListOpen = false;
  let selectedVenueId: string | null = null;
  /*
  Futures integration paused; keep the draft state for later:
  let futuresOpportunities: FuturesOpportunity[] = [];
  let futuresLoading = false;
  let futuresError = "";
  let futuresController: AbortController | null = null;
  let futuresRequestId = 0;
  */
  let activityExpanded = false;
  let activityRevealElement: HTMLDivElement | undefined;
  let routesRevealElement: HTMLDivElement | undefined;
  let routesExpanded = true;
  export let introCompleted = true;
  export let onDismissStartup: () => void = () => {};
  let settingsElement: HTMLDivElement;
  let settingsDialog: HTMLDivElement;
  let settingsSearchInput: HTMLInputElement;
  let exchangesSearchInput: HTMLInputElement;
  let settingsDragging = false;
  let settingsDragStartY = 0;
  let settingsDragDistance = 0;
  let settingsWasOpen = false;
  let preferencesLoaded = false;
  let urlReady = false;
  let requestId = 0;
  let controller: AbortController | null = null;
  let debounceTimer: number | undefined;
  let refreshTimer: number | undefined;
  let clockTimer: number | undefined;
  let marketRefreshTimer: number | undefined;
  let marketController: AbortController | null = null;
  let marketPrices: Record<string, number> = {};
  let fiatPrices: Record<string, number> = {};
  let marketPricesUpdatedAt = 0;
  let marketUsd: { source: number | null; target: number | null } = { source: null, target: null };
  let initialSearchTimer: number | undefined;
  let routeRenderTimer: number | undefined;
  let routeRenderFrame: number | undefined;
  let routeRenderVersion = 0;
  let revealedRouteCount = 0;
  let renderingRoutes = false;
  let initialSearchReady = false;
  let converterCard: HTMLDivElement;
  let walkthroughOpen = false;
  let walkthroughComponent: typeof import("./ConverterWalkthrough.svelte").default | null = null;
  async function openWalkthrough() {
    walkthroughComponent ??= (await import("./ConverterWalkthrough.svelte")).default;
    walkthroughOpen = true;
  }
  let paymentPickerComponent: typeof import("./PaymentMethodPicker.svelte").default | null = null;
  let routeInstructionsComponent: typeof import("./RouteInstructions.svelte").default | null = null;
  let instructionsMode: "swap" | "guide" = "swap";
  let instructionsStartAtSwap = false;
  let foundVenues: P2pSourceOption[] = [];
  let venueStats: Record<string, VenueSearchStatus> = {};
  let responseMetrics = new SearchResponseMetrics();
  let foundVenueIds: string[] = [];
  $: activeLocale = $locale;
  $: home = homeContent[activeLocale];
  $: modalOpen = settingsOpen || exchangesOpen;

  async function refreshActivity(source: string, target: string, period: SearchActivityPeriod, refreshedAt: number | null, interval: number) {
    const displayKey = `${source}|${target}|${period}`;
    const key = `${displayKey}|${refreshedAt ?? ""}|${interval}`;
    if (key === activityKey) return;
    activityKey = key;
    activityController?.abort();
    activityController = new AbortController();
    if (activityDisplayKey !== displayKey) activityHours = [];
    activityDisplayKey = displayKey;
    activityLoading = true;
    activityError = false;
    try {
      const response = await fetchRouteSearchActivity(source, target, period, activityController.signal);
      if (activityKey === key) activityHours = response.hours;
    } catch (error) {
      if (activityKey === key && !(error instanceof DOMException && error.name === "AbortError")) activityError = true;
    } finally {
      if (activityKey === key) activityLoading = false;
    }
  }

  $: if (typeof document !== "undefined" && !document.hidden && selectedSourceCurrency && selectedTargetCurrency) void refreshActivity(selectedSourceCurrency, selectedTargetCurrency, activityPeriod, lastUpdatedAt, Math.floor(clock / 30_000));

  function selectActivityPeriod(period: SearchActivityPeriod) {
    activityPeriod = period;
    try { localStorage.setItem(STORAGE.activityPeriod, period); } catch {}
  }

  function setActivityExpanded(expanded: boolean) {
    activityExpanded = expanded;
    try { localStorage.setItem(STORAGE.activityVisible, String(expanded)); } catch {}
  }

  function bringActivityIntoView(behavior: ScrollBehavior = "smooth") {
    void tick().then(() => window.requestAnimationFrame(() => {
      const chart = activityRevealElement;
      if (!chart) return;
      const bottom = chart.getBoundingClientRect().bottom;
      const visibleBottom = window.innerHeight - 16;
      if (bottom > visibleBottom) window.scrollTo({ top: window.scrollY + bottom - visibleBottom, behavior });
    }));
  }

  function toggleActivityGraph() {
    if (window.matchMedia("(max-width: 980px)").matches) { activityExpanded = false; activityModalOpen = true; }
    else { setActivityExpanded(!activityExpanded); if (activityExpanded && !routesExpanded) bringActivityIntoView(); }
  }

  function toggleRoutes() {
    routesExpanded = !routesExpanded;
    if (routesRevealElement) routesRevealElement.inert = !routesExpanded;
    if (routesExpanded && window.matchMedia("(max-width: 980px)").matches) {
      void tick().then(() => window.requestAnimationFrame(() => {
        const panel = routesRevealElement;
        if (!panel) return;
        window.scrollTo({
          top: window.scrollY + panel.getBoundingClientRect().top - 16,
          behavior: window.matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth"
        });
      }));
    }
    if (!routesExpanded && activityExpanded) bringActivityIntoView();
    try { localStorage.setItem(STORAGE.routesVisible, String(routesExpanded)); } catch {}
  }

  function routesRevealTransition(node: HTMLElement) {
    const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const mobile = window.matchMedia("(max-width: 980px)").matches;
    const duration = reducedMotion ? 0 : 420;
    if (!mobile) return fly(node, { x: 56, duration, easing: quintOut });

    const collapse = slide(node, { duration, easing: quintOut });
    return {
      ...collapse,
      css: (t: number, u: number) => `${collapse.css?.(t, u) ?? ""}; transform: translateY(${u * 24}px); opacity: ${t};`
    };
  }

  function closeInlineActivityOnMobile() {
    if (window.matchMedia("(max-width: 980px)").matches) activityExpanded = false;
  }

  function readSharedExchange() {
    return parseExchangeHash(window.location.hash);
  }
  function sharedMethod(methods: PaymentMethod[], currency: string, role: "sender" | "recipient", currentId: string) {
    if (currentId.startsWith("any-") || currency === "ANY") return anyMethod(currency);
    const choices = methods.filter((method) => method.kind !== "currency" && method.currency === currency && (method.role === role || method.role === "both"));
    return choices.find((method) => method.id === currentId)
      ?? choices.find((method) => method.kind === "wallet")
      ?? choices.find((method) => method.popular)
      ?? choices[0];
  }
  function normalizeAmount(value: string) {
    const sanitized = value.normalize("NFKC").replace(/[\u00a0\u200b-\u200d\ufeff]/g, "").replace(/[бБ]/g, ",").replace(/[юЮ٫٬]/g, ".").replace(/[^0-9.,]/g, "");
    const separator = Math.max(sanitized.lastIndexOf("."), sanitized.lastIndexOf(","));
    if (separator < 0) return sanitized.replace(/^0+(?=\d)/, "") || "0";
    const integer = sanitized.slice(0, separator).replace(/[.,]/g, "").replace(/^0+(?=\d)/, "") || "0";
    return `${integer}${sanitized[separator]}${sanitized.slice(separator + 1).replace(/[.,]/g, "")}`;
  }
  const amountNumber = (value: string) => Number(normalizeAmount(value).replace(",", "."));
  let CRYPTO_CURRENCIES = new Set<string>();
  const amountFromMinor = (minor?: number) => minor == null ? "0" : (minor / 100).toLocaleString("en-US", { maximumFractionDigits: 2, useGrouping: false });
  const refreshOptionLabel = (seconds: RefreshSeconds) => seconds === 0 ? "Off" : seconds < 60 ? `${seconds}s` : `${seconds / 60}m`;
  const amountFromRoute = (route?: RouteCandidate | null) => {
    if (!route) return "0";
    if (route.target_amount) {
      return Number(route.target_amount).toLocaleString("en-US", { maximumFractionDigits: 20, useGrouping: false });
    }
    return amountFromMinor(route.target_amount_minor);
  };
  const formatEditableAmount = (value: number, currency: string) => {
    if (!Number.isFinite(value) || value <= 0) return "0";
    return value.toLocaleString("en-US", {
      maximumFractionDigits: CRYPTO_CURRENCIES.has(currency.toUpperCase()) ? 8 : 2,
      useGrouping: false,
    });
  };
  const intermediaryIcon = (asset: string) => paymentMethods.find((method) => method.kind === "wallet" && method.currency === asset)?.iconUrl ?? assetIcon(asset);
  const networkName = (id: string | null | undefined) => !id ? "internal" : networks.find((network) => network.id === id)?.name ?? id;
  const methodNoun = (method: PaymentMethod | null | undefined) => method?.kind === "wallet" ? "asset" : method?.kind === "cash" ? "payment method" : "bank";
  const methodTitle = (method: PaymentMethod | null | undefined) => method?.kind === "wallet" ? method.currency : method?.name ?? "Select payment method";
  const currencyMark = (currency: string) => currency === "GEL" ? "₾" : currency === "EUR" ? "€" : currency === "USD" ? "$" : currency === "RUB" ? "₽" : currency === "AMD" ? "֏" : currency === "BYN" ? "Br" : currency === "UAH" ? "₴" : currency === "KZT" ? "₸" : currency.slice(0, 1);

  function providerLabel(provider: ProviderDefinition) {
    const label = provider.name.replace(/\s+(buy|sell)$/i, "").trim();
    return label || provider.slug;
  }

  function routeFamilyKey(route: RouteCandidate) {
    const entry = route.entry_offer_snapshot;
    const exit = route.exit_offer_snapshot;
    return [
      route.route_kind,
      route.source_currency,
      route.target_currency,
      route.source_network,
      route.target_network,
      route.entry_asset,
      route.entry_network,
      route.bridge_currency,
      route.route_provider,
      route.route_path?.join(","),
      entry ? `${entry.source}:${entry.ad_id}:${entry.payment_methods.join(",")}` : "",
      exit ? `${exit.source}:${exit.ad_id}:${exit.payment_methods.join(",")}` : "",
      route.market_path ? `${route.market_path.venue}:${route.market_path.source_pair}:${route.market_path.target_pair}` : "",
    ].join("|");
  }

  function providerSources(providers: ProviderDefinition[]): P2pSourceOption[] {
    const sources = new Map<string, P2pSourceOption>();
    for (const provider of providers) {
      const existing = sources.get(provider.slug);
      const searchMode = provider.search_mode ?? (provider.searchable ? "selectable" : "catalog_only");
      if (existing) {
        existing.searchable ||= provider.searchable;
        if (searchMode === "always_on" || (searchMode === "selectable" && existing.searchMode === "catalog_only")) existing.searchMode = searchMode;
        existing.feeDescription ||= provider.fee_model?.description;
      } else {
        sources.set(provider.slug, {
          id: provider.slug,
          label: providerLabel(provider),
          iconUrl: venueIcon(provider.slug),
          searchable: provider.searchable,
          searchMode,
          feeDescription: provider.fee_model?.description,
        });
      }
    }
    return [...sources.values()].sort((left, right) => left.label.localeCompare(right.label));
  }

  const sourceTitle = (source: P2pSourceOption) => {
    const action = source.searchMode === "always_on" ? `Always compare ${source.label}` : source.searchable ? `Search ${source.label}` : `Select ${source.label} (catalog-only)`;
    return source.feeDescription ? `${action}. Fee model: ${source.feeDescription}` : action;
  };

  function mapRoutes(response: Awaited<ReturnType<typeof fetchP2pRoutes>>, displayNetworks = true): RouteCandidate[] {
    const bestTarget = Number(response.routes[0]?.target_amount ?? 0);
    const bestValue = (response.routes[0] as DiscoveryRoute | undefined)?.value_received_per_input;
    const routeNetwork = (value?: string | null) => displayNetworks ? networkName(value) : value ?? "";
    return response.routes.map((route, index) => {
    const entryOffer = route.entry_offer, exitOffer = route.exit_offer, targetAmount = Number(route.target_amount);
      const discovered = "source_settlement" in route ? route as DiscoveryRoute : null;
      const fromMethod = discovered ? paymentMethods.find(method => method.id === discovered.source_settlement.method_id || (method.kind === "wallet" && method.currency === route.source_fiat && Boolean(discovered.source_settlement.network))) : sourceMethod;
      const toMethod = discovered ? paymentMethods.find(method => method.id === discovered.target_settlement.method_id || (method.kind === "wallet" && method.currency === route.target_fiat && Boolean(discovered.target_settlement.network))) : targetMethod;
      const legs = route.cycle_legs?.length
        ? route.cycle_legs.map((leg, index) => ({ kind: index === 0 ? "entry" as const : "exit" as const, from: leg.from_asset, to: leg.to_asset, provider: leg.provider, status: "found" as const }))
        : route.route_provider
        ? providerRouteLegs(route)
        : route.market_path
          ? entryOffer
            ? [{ kind: "entry" as const, from: route.source_fiat, to: entryOffer.asset, provider: entryOffer.source, status: "found" as const }, { kind: "exit" as const, from: entryOffer.asset, to: route.target_fiat, provider: route.market_path.venue, status: "found" as const }]
            : [{ kind: "entry" as const, from: route.source_fiat, to: route.bridge_currency ?? route.target_fiat, provider: route.market_path.venue, status: "found" as const }, ...(route.bridge_currency ? [{ kind: "exit" as const, from: route.bridge_currency, to: route.target_fiat, provider: route.market_path.venue, status: "found" as const }] : [])]
          : [...(entryOffer ? [{ kind: "entry" as const, from: route.source_fiat, to: route.bridge_currency ?? route.asset, provider: entryOffer.source, status: "found" as const }] : []), ...(exitOffer ? [{ kind: "exit" as const, from: route.bridge_currency ?? route.asset, to: route.target_fiat, provider: exitOffer.source, status: "found" as const }] : [])];
      const fallbackRouteId = route.market_path
        ? `spot:${route.market_path.venue}:${route.market_path.source_pair}:${route.market_path.target_pair}`
        : `live:${entryOffer?.source ?? "direct"}:${entryOffer?.ad_id ?? "none"}:${exitOffer?.source ?? "direct"}:${exitOffer?.ad_id ?? "none"}:${route.route_path?.join(",") ?? ""}`;
      return {
        route_id: route.route_id?.trim() || fallbackRouteId,
        status: "complete", source_amount_minor: Math.round(Number(route.source_amount) * 100), source_amount: route.source_amount, acquired_asset_amount: route.acquired_asset_amount, source_currency: route.source_fiat,
        source_payment_method: fromMethod?.kind !== "wallet" ? fromMethod?.name ?? discovered?.source_settlement.method ?? undefined : undefined,
        source_payment_method_id: discovered ? discovered.source_settlement.method_id ?? fromMethod?.id ?? `any-${route.source_fiat}` : undefined,
        source_network_id: discovered?.source_settlement.network ?? undefined,
        target_network_id: discovered?.target_settlement.network ?? undefined,
        target_payment_method_id: discovered ? discovered.target_settlement.method_id ?? toMethod?.id ?? `any-${route.target_fiat}` : undefined,
        target_payment_method: toMethod?.kind !== "wallet" ? toMethod?.name ?? discovered?.target_settlement.method ?? undefined : undefined,
        source_bank_fee_percent: fromMethod?.kind === "bank" ? fromMethod.bankFeePercent : undefined,
        target_bank_fee_percent: toMethod?.kind === "bank" ? toMethod.bankFeePercent : undefined,
        source_method_icon_url: fromMethod?.kind !== "wallet" ? paymentMethodFavicon(fromMethod) ?? undefined : undefined,
        entry_asset: route.asset, entry_network: routeNetwork(route.entry_network), source_network: route.source_network ? routeNetwork(route.source_network) : undefined, target_network: route.target_network ? routeNetwork(route.target_network) : undefined,
        target_amount_minor: Math.round(targetAmount * 100), target_amount: route.target_amount, target_currency: route.target_fiat,
        target_method_icon_url: toMethod?.kind !== "wallet" ? paymentMethodFavicon(toMethod) ?? undefined : undefined,
        route_kind: route.route_kind, profitability: route.profitability, cycle_legs: route.cycle_legs, profitability_decimals: route.profitability_decimals, bridge_currency: route.bridge_currency, market_path: route.market_path,
        route_provider: route.route_provider, route_provider_url: route.route_provider_url, route_path: route.route_path, route_fees: route.route_fees, quote_expires_at: route.quote_expires_at, execution: route.execution, executions: route.executions,
        spread_bps: discovered ? bestValue != null && bestValue > 0 && discovered.value_received_per_input != null && !discovered.missing_costs.length
          ? Math.round((discovered.value_received_per_input / bestValue - 1) * 10_000) : NaN : bestTarget > 0 && Number.isFinite(targetAmount) ? Math.round((targetAmount / bestTarget - 1) * 10_000) : 0,
        is_current_best: index === 0, is_live_market: true, payment_methods_verified: route.payment_methods_verified,
        entry_offer_url: entryOffer?.source_url, entry_offer_is_exact: entryOffer?.source_url_is_exact, entry_offer_ad_id: entryOffer?.ad_id,
        exit_offer_url: exitOffer?.source_url, exit_offer_is_exact: exitOffer?.source_url_is_exact, exit_offer_ad_id: exitOffer?.ad_id,
        entry_offer_snapshot: entryOffer, exit_offer_snapshot: exitOffer, warnings: [...route.warnings, ...(discovered?.missing_costs.map(cost => `Missing cost: ${cost.replaceAll("_", " ")}`) ?? [])],
        services: route.services, reputation: route.reputation, feedback: route.feedback ?? { likes_total: 0, dislikes_total: 0 }, service_links: route.service_links,
        legs,
      };
    });
  }

  function foundVenueOptions(): P2pSourceOption[] {
    return foundVenueIds.map((id) =>
      p2pSources.find((item) => item.id.toLowerCase() === id)
        ?? { id, label: id.split("-").map((part) => part.charAt(0).toUpperCase() + part.slice(1)).join(" "), iconUrl: venueIcon(id), searchable: true, searchMode: "selectable" as const },
    );
  }

  function cancelRouteRendering() {
    routeRenderVersion += 1;
    renderingRoutes = false;
    if (routeRenderTimer !== undefined) window.clearTimeout(routeRenderTimer);
    if (routeRenderFrame !== undefined) window.cancelAnimationFrame(routeRenderFrame);
    routeRenderTimer = undefined;
    routeRenderFrame = undefined;
  }

  function displayRoutes(nextRoutes: RouteCandidate[]) {
    routes = nextRoutes;
  }

  function renderRoutesProgressively(nextRoutes: RouteCandidate[]) {
    cancelRouteRendering();
    const version = routeRenderVersion;
    const initialCount = Math.min(Math.max(INITIAL_ROUTE_BATCH_SIZE, revealedRouteCount), nextRoutes.length);
    displayRoutes(nextRoutes.slice(0, initialCount));
    revealedRouteCount = initialCount;
    renderingRoutes = initialCount < nextRoutes.length;
    if (!renderingRoutes) return;

    const scheduleNextBatch = (callback: () => void) => {
      routeRenderFrame = window.requestAnimationFrame(() => {
        routeRenderFrame = undefined;
        if (version !== routeRenderVersion) return;
        routeRenderTimer = window.setTimeout(callback, ROUTE_BATCH_DELAY_MS);
      });
    };
    const revealNextBatch = () => {
      if (version !== routeRenderVersion) return;
      routeRenderTimer = undefined;
      const nextCount = Math.min(revealedRouteCount + ROUTE_BATCH_SIZE, nextRoutes.length);
      displayRoutes(nextRoutes.slice(0, nextCount));
      revealedRouteCount = nextCount;
      renderingRoutes = nextCount < nextRoutes.length;
      if (renderingRoutes) scheduleNextBatch(revealNextBatch);
    };
    scheduleNextBatch(revealNextBatch);
  }

  function applySearchResponse(response: P2pRouteSearchResponse) {
    const nextRoutes = mapRoutes(response);
    referenceRoutes = nextRoutes;
    const routeCounts = new Map<string, number>();
    for (const route of nextRoutes) {
      const providers = new Set([...route.legs.map((leg) => leg.provider), ...(route.route_provider ? [route.route_provider] : [])].map((provider) => provider.toLowerCase()));
      for (const provider of providers) routeCounts.set(provider, (routeCounts.get(provider) ?? 0) + 1);
    }
    const timings = responseMetrics.observe(response);
    const observedVenueStats = new Map<string, VenueSearchStatus>();
    for (const status of [...(response.asset_statuses ?? []).flatMap((asset) => [...asset.entry_sources, ...asset.exit_sources]), ...(response.provider_statuses ?? [])]) {
      const id = status.source.toLowerCase();
      if (INTERNAL_DISCOVERY_SOURCES.has(id)) continue;
      const previous = observedVenueStats.get(id);
      const timing = timings.get(id);
      observedVenueStats.set(id, {
        ...status,
        ok: (previous?.ok ?? true) && status.ok,
        latency_ms: timing?.average_response_ms ?? 0,
        last_response_ms: timing?.last_response_ms ?? null,
        average_response_ms: timing?.average_response_ms ?? null,
        response_samples: timing?.sample_count ?? 0,
        cache_hits: timing?.cache_hits ?? 0,
        offers_found: (previous?.offers_found ?? 0) + status.offers_found,
        routes_found: routeCounts.get(id) ?? 0,
      });
    }
    const nextVenueStats = Object.fromEntries(
      Object.entries(venueStats).map(([id, status]) => [id, { ...status, routes_found: 0 }]),
    ) as Record<string, VenueSearchStatus>;
    for (const [id, status] of observedVenueStats) {
      nextVenueStats[id] = status;
    }
    for (const [id, count] of routeCounts) {
      const previous = nextVenueStats[id];
      nextVenueStats[id] = previous ? { ...previous, routes_found: count } : { source: id, ok: true, cached: false, latency_ms: 0, last_response_ms: null, average_response_ms: null, response_samples: 0, cache_hits: 0, offers_found: 0, routes_found: count };
    }
    venueStats = nextVenueStats;
    const newlyFoundVenueIds = [
      ...nextRoutes.flatMap((route) => [
        ...route.legs.map((leg) => leg.provider),
        ...(route.route_provider ? [route.route_provider] : []),
      ]),
      ...(response.asset_statuses ?? [])
        .flatMap((status) => [...status.entry_sources, ...status.exit_sources])
        .filter((source) => !INTERNAL_DISCOVERY_SOURCES.has(source.source.toLowerCase()))
        .map((source) => source.source),
      ...(response.provider_statuses ?? []).map((source) => source.source),
    ]
      .map((source) => source.toLowerCase())
      .filter((source, index, sources) => source && sources.indexOf(source) === index);
    foundVenueIds = [...new Set([...foundVenueIds, ...newlyFoundVenueIds])];
    foundVenues = foundVenueOptions();
    routesFound = Math.max(routesFound, response.routes_found ?? nextRoutes.length);
    renderRoutesProgressively(nextRoutes);
    const bestRoute = nextRoutes.find((route) => route.is_current_best) ?? nextRoutes[0] ?? null;
    const targetQuoteRoute = amountSide === "target" && targetQuoteRouteKey
      ? nextRoutes.find((route) => routeFamilyKey(route) === targetQuoteRouteKey) ?? null
      : null;
    if (targetQuoteRoute) {
      selected = targetQuoteRoute;
    } else if (selectionPinnedByUser) {
      const pinnedRoute = nextRoutes.find((route) => route.route_id === selected?.route_id);
      if (pinnedRoute) selected = pinnedRoute;
      else { selectionPinnedByUser = false; selected = bestRoute; }
    } else selected = bestRoute;

  }

  function selectRoute(route: RouteCandidate) {
    selected = route;
    selectionPinnedByUser = true;
    if (amountSide === "target") {
      const desiredTarget = amountNumber(targetAmount);
      const quotedSource = Number(route.source_amount);
      const quotedTarget = Number(route.target_amount);
      if (desiredTarget > 0 && quotedSource > 0 && quotedTarget > 0) {
        amount = formatEditableAmount(desiredTarget * quotedSource / quotedTarget, selectedSourceCurrency);
        targetQuoteRouteKey = routeFamilyKey(route);
        targetRefinementAttempts = 0;
        resetResults();
      }
    }
  }

  function replaceServiceStats(service: ServiceStats) {
    routes = routes.map((route) => {
      if (!route.services?.some((item) => item.id === service.id)) return route;
      const services = route.services.map((item) => item.id === service.id ? service : item);
      const count = services.length || 1;
      return {
        ...route,
        services,
        reputation: {
          executions_average: Math.round(services.reduce((sum, item) => sum + item.executions_total, 0) / count),
          likes_average: Math.round(services.reduce((sum, item) => sum + item.likes_total, 0) / count),
          dislikes_average: Math.round(services.reduce((sum, item) => sum + item.dislikes_total, 0) / count),
        },
      };
    });
    selected = routes.find((route) => route.route_id === selected?.route_id) ?? selected;
    instructionsRoute = routes.find((route) => route.route_id === instructionsRoute?.route_id) ?? instructionsRoute;
  }

  function replaceRouteFeedback(routeId: string, feedback: RouteCandidate["feedback"]) {
    routes = routes.map((route) => route.route_id === routeId ? { ...route, feedback } : route);
    selected = routes.find((route) => route.route_id === selected?.route_id) ?? selected;
    instructionsRoute = routes.find((route) => route.route_id === instructionsRoute?.route_id) ?? instructionsRoute;
  }

  // Hold the corridor fallback until the payment-method catalog is in: it would
  // otherwise flash the first corridor (AMD→RUB) before the saved methods apply.
  $: corridor = paymentCatalogLoading ? undefined : (corridors.find((item) => item.id === corridorId) ?? corridors[0]);
  $: sourceCountry = corridor ? (directionReversed ? corridor.target_country : corridor.source_country) : "";
  $: sourceCurrency = corridor ? (directionReversed ? corridor.target_currency : corridor.source_currency) : "";
  $: targetCountry = corridor ? (directionReversed ? corridor.source_country : corridor.target_country) : "";
  $: targetCurrency = corridor ? (directionReversed ? corridor.source_currency : corridor.target_currency) : "";
  $: INTERMEDIARY_ASSETS = [...new Set(paymentMethods.filter((method) => method.kind === "wallet").map((method) => method.currency))];
  $: CRYPTO_CURRENCIES = new Set(INTERMEDIARY_ASSETS);
  $: currencyCards = paymentMethods.filter((method) => method.kind === "currency");
  $: sourceMethods = paymentMethods.filter((method) => method.kind !== "currency" && (method.role === "sender" || method.role === "both"));
  $: targetMethods = paymentMethods.filter((method) => method.kind !== "currency" && (method.role === "recipient" || method.role === "both"));
  $: sourceMethod = resolveMethod(sourceMethods, sourceMethodId, sourceCountry, sourceCurrency);
  $: targetMethod = resolveMethod(targetMethods, targetMethodId, targetCountry, targetCurrency);
  $: useDiscovery = isAnyMethod(sourceMethod) || isAnyMethod(targetMethod);
  $: discoveryQuery = {
    mode:"exchange", source_fiat:selectedSourceCurrency, target_fiat:selectedTargetCurrency, source_amount:normalizeAmount(amount).replace(",","."),
    source_payment_method:sourceMethod && !isAnyMethod(sourceMethod) && sourceMethod.kind !== "wallet" ? sourceMethod.id : undefined,
    target_payment_method:targetMethod && !isAnyMethod(targetMethod) && targetMethod.kind !== "wallet" ? targetMethod.id : undefined,
    source_network:sourceMethod?.kind === "wallet" ? sourceNetwork?.id : undefined,
    target_network:targetMethod?.kind === "wallet" ? targetNetwork?.id : undefined,
    intermediary_assets:selectedIntermediaryAssets.join(",") || undefined, sources:selectedSources.join(",") || undefined,
    methods:selectedExchangeMethods.join(","), max_actions:MAX_ROUTE_ACTIONS, allow_cross_venue:true,
  } satisfies DiscoveryQuery;
  $: sourceCurrencyChoice = sourceMethod?.currency || sourceCurrency;
  $: targetCurrencyChoice = targetMethod?.currency || targetCurrency;
  $: sourceCurrencyFlag = sourceMethod?.kind === "wallet" ? null : sourceCurrencyChoice === "ANY" ? assetIcon("ANY") : fiatFlagUrl(sourceCurrencyChoice);
  $: targetCurrencyFlag = targetMethod?.kind === "wallet" ? null : targetCurrencyChoice === "ANY" ? assetIcon("ANY") : fiatFlagUrl(targetCurrencyChoice);
  $: selectedSourceCurrency = sourceMethod?.currency || sourceCurrency;
  $: selectedTargetCurrency = targetMethod?.currency || targetCurrency;
  $: sourceNetworks = sourceMethod?.kind === "wallet" ? networks.filter((network) => network.currencies.includes(sourceMethod!.currency)) : [];
  $: targetNetworks = targetMethod?.kind === "wallet" ? networks.filter((network) => network.currencies.includes(targetMethod!.currency)) : [];
  $: sourceNetwork = sourceNetworks.find((network) => network.id === sourceNetworkId) ?? (sourceMethod?.kind === "wallet" ? preferredNetwork(sourceMethod.currency) : undefined);
  $: targetNetwork = targetNetworks.find((network) => network.id === targetNetworkId) ?? (targetMethod?.kind === "wallet" ? preferredNetwork(targetMethod.currency) : undefined);
  $: primaryDisabled = !hasAmount || (!previewRoute && (searching || (!useDiscovery && !corridor)));
  $: availableCurrencies = [...new Set([...paymentMethods.filter((method) => method.kind !== "wallet").map((method) => method.currency), ...corridors.flatMap((corridor) => [corridor.source_currency, corridor.target_currency])])].sort();
  $: sourceCurrencyChoices = currencyChoicesFor(availableCurrencies);
  $: targetCurrencyChoices = currencyChoicesFor(availableCurrencies);
  $: showBelarusP2pWarning = selectedExchangeMethods.includes("p2p") && [sourceMethod, targetMethod].some((method) => method?.kind === "bank" && method.country === "BY" && method.currency === "BYN");
  $: onBelarusP2pWarningChange(showBelarusP2pWarning);
  $: hasAmount = amountSide === "target"
    ? Number.isFinite(amountNumber(targetAmount)) && amountNumber(targetAmount) > 0
    : Number.isFinite(amountNumber(amount)) && amountNumber(amount) > 0;
  $: previewRoute = selected ?? routes.find((route) => route.status === "complete" && route.is_current_best) ?? routes.find((route) => route.status === "complete") ?? null;
  // Routes that first require a bank payment or exchange deposit keep their guide action.
  $: previewCanSwap = Boolean(previewRoute?.status === "complete" && canOpenSwap(buildRouteTutorial(previewRoute, {}, {}, {}, key => key)[0], previewRoute));
  $: displayedSourceAmount = amountSide === "target" && targetAmountNeedsRate && amountNumber(amount) <= 0 ? "" : amount;
  $: displayedTargetAmount = amountSide === "target" && !previewRoute ? targetAmount : amountFromRoute(previewRoute);
  $: sourceMarketUsdPrice = sourceMethod?.kind === "wallet" ? marketPrices[selectedSourceCurrency] : fiatPrices[selectedSourceCurrency];
  $: targetMarketUsdPrice = targetMethod?.kind === "wallet" ? marketPrices[selectedTargetCurrency] : fiatPrices[selectedTargetCurrency];
  $: sourceUsdPrice = sourceMethod?.kind === "wallet" ? marketPrices[selectedSourceCurrency] : undefined;
  $: sourceUsdAvailable = typeof sourceUsdPrice === "number" && Number.isFinite(sourceUsdPrice) && sourceUsdPrice > 0;
  $: if (!sourceUsdAvailable && sourceAmountUsd) { sourceAmountUsd = false; sourceUsdEntry = ""; }

  // Wallet balance for the Max button — read whenever the source wallet or network changes.
  // The token catalog supplies the contract and decimals, so the balance belongs
  // to the selected asset instead of the network's native coin.
  let sourceWalletBalance: string | null = null;
  let sourceWalletBalanceKey = "";
  let sourceMaxActive = false;
  let sourcePreMaxValue = "";
  $: {
    const family = sourceNetwork ? walletFamily(sourceNetwork.id) : null;
    const wallet = family ? $wallets[family] : undefined;
    const key = wallet && sourceMethod?.kind === "wallet" && sourceNetwork
      ? `${wallet.address}:${sourceNetwork.id}:${selectedSourceCurrency}`
      : "";
    if (key !== sourceWalletBalanceKey) {
      sourceWalletBalanceKey = key;
      sourceWalletBalance = null;
      sourceMaxActive = false;
      sourcePreMaxValue = "";
      if (key && wallet && sourceNetwork) {
        const networkId = sourceNetwork.id;
        const ticker = selectedSourceCurrency;
        void (async () => {
          const token = await resolveWalletToken(networkId, ticker);
          if (!token || sourceWalletBalanceKey !== key) return;
          const balance = await readWalletBalance(wallet, networkId, token.contract_address, token.decimals);
          if (sourceWalletBalanceKey === key) sourceWalletBalance = balanceInputValue(balance, token.decimals);
        })();
      }
    }
  }

  function applySourceMax() {
    if (!sourceWalletBalance) return;
    if (sourceMaxActive) {
      sourceMaxActive = false;
      updateSourceAmount(sourcePreMaxValue);
    } else {
      sourcePreMaxValue = displayedSourceAmount;
      sourceMaxActive = true;
      updateSourceAmount(sourceWalletBalance);
    }
  }
  $: displayedSourceUsdValue = sourceUsdAvailable ? calculateMarketUsd(displayedSourceAmount, sourceUsdPrice) : null;
  $: displayedSourceInput = sourceAmountUsd && sourceUsdAvailable
    ? (sourceAmountFocused && sourceUsdEntry ? sourceUsdEntry : formatUsdAmount(displayedSourceUsdValue))
    : (sourceAmountFocused ? displayedSourceAmount : compactInputAmount(displayedSourceAmount));
  $: displayedTargetInput = targetAmountFocused ? displayedTargetAmount : compactInputAmount(displayedTargetAmount);
  $: onShareStateChange(urlReady && sourceMethod && targetMethod ? {
    source: selectedSourceCurrency, target: selectedTargetCurrency,
    amount: displayedSourceAmount, receive: displayedTargetAmount,
    from: sourceMethod.id, to: targetMethod.id,
    fromName: t(methodTitle(sourceMethod), {}, activeLocale), toName: t(methodTitle(targetMethod), {}, activeLocale),
    fromIcon: sourceMethod.iconUrl, toIcon: targetMethod.iconUrl,
    fromNetworkName: sourceMethod.kind === "wallet" ? sourceNetwork?.name : undefined,
    toNetworkName: targetMethod.kind === "wallet" ? targetNetwork?.name : undefined,
    fromNetwork: sourceNetwork?.id ?? "", toNetwork: targetNetwork?.id ?? "",
    sources: [...selectedSources], methods: [...selectedExchangeMethods], assets: [...selectedIntermediaryAssets],
  } : null);
  $: marketUsd = {
    source: calculateMarketUsd(displayedSourceAmount, sourceMarketUsdPrice),
    target: calculateMarketUsd(displayedTargetAmount, targetMarketUsdPrice),
  };
  $: converterAmountDigits = Math.min(14, Math.max(10, displayedSourceAmount.replace(/\D/g, "").length, displayedTargetAmount.replace(/\D/g, "").length));
  $: refreshCounterState = refreshCounter(clock, lastUpdatedAt, refreshSeconds, searchStartedAt, searching);
  $: refreshElapsedSeconds = refreshCounterState.elapsedSeconds;
  $: secondsUntilRefresh = refreshCounterState.secondsUntilRefresh;
  $: refreshProgress = secondsUntilRefresh !== null && refreshSeconds ? ((refreshSeconds - secondsUntilRefresh) / refreshSeconds) * 100 : 0;
  $: exchangeChoices = p2pSources.filter((source) => source.searchMode !== "always_on");
  $: alwaysOnProviders = p2pSources.filter((source) => source.searchMode === "always_on");
  $: filteredExchangeChoices = exchangeChoices.filter((source) => `${source.label} ${source.id}`.toLowerCase().includes(exchangesQuery.trim().toLowerCase()));
  $: filteredAlwaysOnProviders = alwaysOnProviders.filter((source) => `${source.label} ${source.id}`.toLowerCase().includes(exchangesQuery.trim().toLowerCase()));
  $: filteredIntermediaryAssets = INTERMEDIARY_ASSETS.filter((asset) => asset.toLowerCase().includes(exchangesQuery.trim().toLowerCase()));
  $: showRefreshSettings = !settingsQuery || "auto-refresh refresh interval time обновление время custom seconds sec off".includes(settingsQuery.trim().toLowerCase()) || REFRESH_OPTIONS.some((seconds) => refreshOptionLabel(seconds).toLowerCase().includes(settingsQuery.trim().toLowerCase()));
  $: showExchangeMethods = !settingsQuery || "exchange methods p2p exchangers swap spot".includes(settingsQuery.trim().toLowerCase()) || "обмен методы".includes(settingsQuery.trim().toLowerCase());
  $: searchSignature = `${corridor?.id ?? ""}:${sourceMethod?.id ?? ""}:${sourceNetwork?.id ?? ""}:${targetMethod?.id ?? ""}:${targetNetwork?.id ?? ""}:${amountSide}:${amount}:${targetAmount}:${selectedSources.join(",")}:${selectedExchangeMethods.join(",")}:${selectedIntermediaryAssets.join(",")}:${directionReversed}`;
  $: scheduleAutomaticSearch(searchSignature, preferencesLoaded, urlReady, hasAmount, initialSearchReady);
  $: manageRefresh(guideRequested || walkthroughOpen ? 0 : refreshSeconds, lastUpdatedAt, hasAmount);
  $: if (preferencesLoaded) persistPreferences(amount, refreshSeconds, selectedSources, selectedExchangeMethods, selectedIntermediaryAssets, corridorId, sourceMethodId, targetMethodId, sourceNetwork?.id ?? sourceNetworkId, targetNetwork?.id ?? targetNetworkId, directionReversed);
  $: if (urlReady && corridor && selectedSourceCurrency && selectedTargetCurrency) updateHash(selectedSourceCurrency, selectedTargetCurrency, amount);

  function persistPreferences(value: string, refresh: RefreshSeconds, sources: P2pSource[], methods: ExchangeMethod[], assets: string[], corridorValue: string, sourceMethodValue: string, targetMethodValue: string, sourceNetworkValue: string, targetNetworkValue: string, reversed: boolean) {
    try {
      localStorage.setItem(STORAGE.amount, value); localStorage.setItem(STORAGE.refresh, String(refresh)); localStorage.setItem(STORAGE.sources, sources.join(",")); localStorage.setItem(STORAGE.methods, methods.join(",")); localStorage.setItem(STORAGE.assets, assets.join(",")); localStorage.setItem(STORAGE.corridor, corridorValue); localStorage.setItem(STORAGE.sourceMethod, sourceMethodValue); localStorage.setItem(STORAGE.targetMethod, targetMethodValue); localStorage.setItem(STORAGE.sourceNetwork, sourceNetworkValue); localStorage.setItem(STORAGE.targetNetwork, targetNetworkValue); localStorage.setItem(STORAGE.direction, String(reversed));
    } catch {}
  }
  async function refreshMarketPrices() {
    if (marketPricesUpdatedAt && Date.now() / 1000 - marketPricesUpdatedAt < 60 * 60) return;
    marketController?.abort();
    const controller = new AbortController();
    marketController = controller;
    try {
      const response = await fetchMarketPrices(controller.signal);
      if (controller.signal.aborted) return;
      if (Object.keys(response.prices).length || Object.keys(response.fiat ?? {}).length) {
        marketPrices = response.prices;
        fiatPrices = response.fiat ?? {};
        marketPricesUpdatedAt = response.updated_at ?? Math.floor(Date.now() / 1000);
      } else if (marketPricesUpdatedAt && Date.now() / 1000 - marketPricesUpdatedAt >= 6 * 60 * 60) {
        marketPrices = {};
        fiatPrices = {};
      }
    } catch (error) {
      if (!controller.signal.aborted) {
        if (marketPricesUpdatedAt && Date.now() / 1000 - marketPricesUpdatedAt >= 6 * 60 * 60) {
          marketPrices = {};
          fiatPrices = {};
        }
        console.warn("Market prices unavailable", error);
      }
    }
  }
  function calculateMarketUsd(value: string, price: number | undefined): number | null {
    const quantity = amountNumber(value);
    if (!Number.isFinite(quantity) || quantity <= 0 || !price || !Number.isFinite(price)) return null;
    const total = quantity * price;
    return Number.isFinite(total) ? total : null;
  }
  function formatMarketUsd(value: number) {
    return formatUsdMarketValue(value);
  }
  function updateHash(source: string, target: string, value: string) {
    if (guideRequested || parseExchangeHash(location.hash)?.guide) return;
    const params = new URLSearchParams(); if (value !== "0") params.set("amount", value);
    if (isAnyMethod(sourceMethod) || isAnyMethod(targetMethod)) {
      params.set("from",sourceMethod?.id ?? `any-${source}`); params.set("to",targetMethod?.id ?? `any-${target}`);
      if (sourceMethod?.kind === "wallet" && sourceNetwork) params.set("fromNetwork",sourceNetwork.id);
      if (targetMethod?.kind === "wallet" && targetNetwork) params.set("toNetwork",targetNetwork.id);
    }
    const query = params.toString();
    history.replaceState(null, "", `${location.pathname}${location.search}#/swap/${encodeURIComponent(source)}/${encodeURIComponent(target)}${query ? `?${query}` : ""}`);
  }
  function scheduleAutomaticSearch(_signature: string, loaded: boolean, ready: boolean, validAmount: boolean, initialReady: boolean) {
    if (debounceTimer) window.clearTimeout(debounceTimer);
    debounceTimer = undefined;
    if ((!guideRequested || (!instructionsRoute && !guideUnavailable)) && loaded && ready && initialReady && (corridor || useDiscovery) && sourceMethod && targetMethod && validAmount) debounceTimer = window.setTimeout(startSearch, 650);
  }
  function manageRefresh(seconds: RefreshSeconds, updatedAt: number | null, validAmount: boolean) {
    if (refreshTimer) window.clearInterval(refreshTimer);
    if (!guideRequested && seconds && updatedAt && validAmount) refreshTimer = window.setInterval(() => { if (!searching) void startSearch(false); }, seconds * 1000);
  }
  function resetResults() {
    referenceRoutes = [];
    discoveryRows = []; discoveryCursor = null; discoverySignature = ""; searchIncomplete = false;
    controller?.abort(); cancelRouteRendering(); revealedRouteCount = 0; displayRoutes([]); routesFound = 0; selected = null; selectionPinnedByUser = false; instructionsRoute = null; lastUpdatedAt = null; searchStartedAt = null; searching = false; awaitingFirstRoute = false; foundVenueIds = []; foundVenues = []; venueStats = {}; selectedVenueId = null; venueListOpen = false; error = null;
    if (refreshTimer) window.clearInterval(refreshTimer);
  }
  function updateAmount(value: string) {
    initialSearchReady = true;
    amountSide = "source";
    targetAmount = "0";
    targetAmountNeedsRate = false;
    targetProbeAmount = null;
    targetRefinementAttempts = 0;
    targetQuoteRouteKey = null;
    amount = normalizeAmount(value);
    resetResults();
  }
  function updateSourceAmount(value: string) {
    if (sourceAmountUsd && sourceUsdAvailable) {
      const nextUsd = sanitizeDecimalInput(value);
      sourceUsdEntry = nextUsd;
      updateAmount(tokenAmountForUsd(nextUsd, sourceUsdPrice ?? 0, 8) || "0");
      return;
    }
    updateAmount(value);
  }
  function toggleSourceUsd() {
    if (!sourceUsdAvailable) return;
    sourceAmountUsd = !sourceAmountUsd;
    sourceUsdEntry = "";
    void tick().then(() => document.getElementById("exchange-amount")?.focus());
  }
  const compactInputAmount = (value: string) => value.length > 10 ? `${value.slice(0, 7)}…` : value;
  function focusAmountInput(event: FocusEvent, side: AmountSide) {
    sourceAmountFocused = side === "source";
    targetAmountFocused = side === "target";
    const input = event.currentTarget as HTMLInputElement;
    void tick().then(() => input.select());
  }
  function blurAmountInput(side: AmountSide) {
    if (side === "source") { sourceAmountFocused = false; sourceUsdEntry = ""; }
    else targetAmountFocused = false;
  }
  function updateTargetAmount(value: string) {
    initialSearchReady = true;
    if (useDiscovery && previewRoute) {
      if (selectedSourceCurrency === "ANY") sourceMethodId = previewRoute.source_payment_method_id ?? `any-${previewRoute.source_currency}`;
      if (selectedTargetCurrency === "ANY") targetMethodId = previewRoute.target_payment_method_id ?? `any-${previewRoute.target_currency}`;
    }
    const nextTargetAmount = normalizeAmount(value);
    const desiredTarget = amountNumber(nextTargetAmount);
    const quotedTarget = previewRoute?.target_amount ? Number(previewRoute.target_amount) : NaN;
    const quotedSource = amountNumber(amount);

    targetAmount = nextTargetAmount;
    amountSide = "target";
    targetRefinementAttempts = 0;
    targetQuoteRouteKey = previewRoute ? routeFamilyKey(previewRoute) : null;
    if (Number.isFinite(desiredTarget) && desiredTarget > 0 && Number.isFinite(quotedTarget) && quotedTarget > 0 && Number.isFinite(quotedSource) && quotedSource > 0) {
      amount = formatEditableAmount(desiredTarget * quotedSource / quotedTarget, previewRoute?.source_currency ?? selectedSourceCurrency);
      targetAmountNeedsRate = false;
      targetProbeAmount = null;
    } else {
      // The probe is sent to the live API without presenting it as the source
      // amount. The actual source value is shown only after a quote arrives.
      const currentSource = amountNumber(amount);
      targetProbeAmount = currentSource > 0
        ? currentSource
        : CRYPTO_CURRENCIES.has(selectedSourceCurrency.toUpperCase()) ? 1 : desiredTarget;
      targetAmountNeedsRate = Number.isFinite(desiredTarget) && desiredTarget > 0;
    }
    resetResults();
  }
  function swapDirection() {
    if (!corridor && !useDiscovery) return;
    initialSearchReady = true;
    const nextSource = targetMethod?.id ?? "", nextTarget = sourceMethod?.id ?? "";
    const nextAmount = amountSide === "target" ? targetAmount : amountFromRoute(previewRoute);
    if (amountNumber(nextAmount) > 0) amount = nextAmount;
    amountSide = "source"; targetAmount = "0"; targetAmountNeedsRate = false; targetProbeAmount = null; targetRefinementAttempts = 0; targetQuoteRouteKey = null;
    directionReversed = !directionReversed; sourceMethodId = nextSource; targetMethodId = nextTarget;
    sourceNetworkId = targetNetwork?.id ?? FALLBACK_NETWORK.id; targetNetworkId = sourceNetwork?.id ?? FALLBACK_NETWORK.id; resetResults();
  }
  function sameCurrencyGroup(left: PaymentMethod, right: PaymentMethod) {
    return (left.currencyGroup ?? left.id) === (right.currencyGroup ?? right.id);
  }
  function resolveMethod(methods: PaymentMethod[], selectedId: string, country: string, currency: string) {
    if (selectedId.startsWith("any-")) return anyMethod(selectedId.slice(4));
    const selected = methods.find((method) => method.id === selectedId);
    if (selected) return selected;
    const matchesCorridor = (method: PaymentMethod) => method.kind === "wallet"
      ? method.currency === currency
      : method.country === country && method.currency === currency;
    // Cash is an explicit choice; default corridors to a bank transfer when one exists.
    const preferred = [...methods.filter((method) => method.kind !== "cash"), ...methods.filter((method) => method.kind === "cash")];
    return preferred.find(matchesCorridor)
      ?? (country ? preferred.find((method) => method.country === country) : undefined)
      ?? methods[0]
      ?? null;
  }
  function currencyChoicesFor(currencies: string[]) {
    return [{id:"ANY",name:t("Any currency",{},activeLocale),mark:"ANY",color:"#272727"},...currencies.filter(currency => currency !== "ANY").map(currency => ({id:currency,name:currencyCards.find(card=>card.currency===currency)?.name ?? currency,mark:currencyMark(currency),color:"#272727"}))];
  }
  function chooseCurrency(side: Exclude<PickerSide, null>, choice: string) {
    const role = side === "source" ? "sender" : "recipient";
    const current = side === "source" ? sourceMethod : targetMethod;
    const next = current && !isAnyMethod(current) && current.kind !== "wallet" && choice !== "ANY"
      ? paymentMethods.find(method => (method.kind === "bank" || method.kind === "cash") && sameCurrencyGroup(method,current) && method.currency === choice && (method.role === role || method.role === "both"))
      : undefined;
    if (side === "source") chooseSource(next ?? anyMethod(choice)); else chooseTarget(next ?? anyMethod(choice));
    currencyPicker = null;
  }
  function preferredNetwork(currency: string) {
    const compatible = networks.filter((network) => network.currencies.includes(currency));
    return compatible.find((network) => network.id.toLowerCase() === currency.toLowerCase()) ?? compatible[0];
  }
  function chooseSource(method: PaymentMethod, network?: CryptoNetwork) { if (isAnyMethod(method) || isAnyMethod(targetMethod)) { amountSide = "source"; targetAmount = "0"; targetAmountNeedsRate = false; } initialSearchReady = true; sourceMethodId = method.id; if (method.kind === "wallet") sourceNetworkId = network?.id ?? preferredNetwork(method.currency)?.id ?? FALLBACK_NETWORK.id; methodPicker = null; resetResults(); }
  function chooseTarget(method: PaymentMethod, network?: CryptoNetwork) { if (isAnyMethod(method) || isAnyMethod(sourceMethod)) { amountSide = "source"; targetAmount = "0"; targetAmountNeedsRate = false; } initialSearchReady = true; targetMethodId = method.id; if (method.kind === "wallet") targetNetworkId = network?.id ?? preferredNetwork(method.currency)?.id ?? FALLBACK_NETWORK.id; methodPicker = null; resetResults(); }
  function selectNetwork(network: CryptoNetwork) { initialSearchReady = true; if (networkPicker === "source") sourceNetworkId = network.id; else targetNetworkId = network.id; networkPicker = null; resetResults(); }
  function openCurrencyPicker(side: Exclude<PickerSide, null>) { currencyPicker = side; }
  async function openMethodPicker(side: Exclude<PickerSide, null>) {
    if (!browser) return;
    methodPicker = side;
    paymentPickerComponent ??= (await import("./PaymentMethodPicker.svelte")).default;
  }
  function openNetworkPicker(side: Exclude<PickerSide, null>) {
    networkPicker = side;
  }
  function closeGuide() {
    guideRequested = false; pendingGuide = null; guideUnavailable = false; instructionsRoute = null;
    history.replaceState(history.state, "", `${location.pathname}${location.search}`);
    updateHash(selectedSourceCurrency, selectedTargetCurrency, amount);
    lastLocationHash = location.hash;
    window.scrollTo({ top: 0 });
  }
  function restoreShared(shared: NonNullable<ReturnType<typeof readSharedExchange>>) {
    const from = sharedMethod(paymentMethods, shared.sourceCurrency, "sender", shared.params.get("from") ?? "");
    const to = sharedMethod(paymentMethods, shared.targetCurrency, "recipient", shared.params.get("to") ?? "");
    guideUnavailable = !shared.amount || !from || !to || Boolean(shared.params.get("from") && shared.params.get("from") !== from?.id) || Boolean(shared.params.get("to") && shared.params.get("to") !== to?.id);
    for (const [method, key] of [[from, "fromNetwork"], [to, "toNetwork"]] as const) {
      const networkId = shared.params.get(key);
      if (method?.kind === "wallet" && networkId && !networks.some(network => network.id === networkId && network.currencies.includes(method.currency))) guideUnavailable = true;
    }
    amountSide = "source"; targetAmount = "0"; targetAmountNeedsRate = false; targetProbeAmount = null; targetRefinementAttempts = 0; targetQuoteRouteKey = null;
    amount = shared.amount ?? "0";
    sourceMethodId = sharedMethod(paymentMethods, shared.sourceCurrency, "sender", shared.params.get("from") ?? "")?.id ?? sourceMethodId;
    targetMethodId = sharedMethod(paymentMethods, shared.targetCurrency, "recipient", shared.params.get("to") ?? "")?.id ?? targetMethodId;
    // A plain swap hash omits networks; retain the saved selections on reload.
    sourceNetworkId = shared.params.get("fromNetwork") ?? sourceNetworkId;
    targetNetworkId = shared.params.get("toNetwork") ?? targetNetworkId;
    const sources = sharedIdentifiers(shared.params, "sources");
    if (sources.length) selectedSources = sources;
    const methods = sharedIdentifiers(shared.params, "methods").filter((item): item is ExchangeMethod => EXCHANGE_METHODS.includes(item as ExchangeMethod));
    if (methods.length) selectedExchangeMethods = methods;
    selectedIntermediaryAssets = sharedIdentifiers(shared.params, "assets");
  }
  function locationChanged(eventOrForce: Event | boolean = false) {
    if (/^#\/(?:otc|discover)(?:[/?]|$)/.test(location.hash)) return;
    if (eventOrForce !== true && lastLocationHash === location.hash) return;
    lastLocationHash = location.hash;
    const shared = readSharedExchange();
    if (!shared?.guide) { closeGuide(); return; }
    controller?.abort(); instructionsRoute = null; guideRequested = true; guideUnavailable = false; pendingGuide = shared;
    onDismissStartup(); restoreShared(shared); initialSearchReady = true;
    if (!guideUnavailable) void tick().then(() => startSearch(false));
  }
  async function openInstructions(route: RouteCandidate, replace = false, mode: "swap" | "guide" = "swap", startAtSwap = false) {
    if (!browser) return;
    instructionsMode = mode;
    instructionsStartAtSwap = startAtSwap;
    const params = new URLSearchParams({ amount: route.source_amount ?? String(route.source_amount_minor / 100), from: route.source_payment_method_id ?? sourceMethodId, to: route.target_payment_method_id ?? targetMethodId, fromNetwork: route.source_network_id ?? sourceNetwork?.id ?? sourceNetworkId, toNetwork: route.target_network_id ?? targetNetwork?.id ?? targetNetworkId, sources: selectedSources.join(","), methods: selectedExchangeMethods.join(","), assets: selectedIntermediaryAssets.join(","), path: guideRoutePath(route), venues: [...new Set([route.route_provider, ...route.legs.map(leg => leg.provider), ...(route.cycle_legs ?? []).map(leg => leg.provider)].filter(Boolean))].join(","), lang: activeLocale });
    params.set("view", mode);
    const hash = guideHash(route.source_currency, route.target_currency ?? route.entry_asset, params);
    if (replace) history.replaceState(history.state, "", hash); else history.pushState(history.state, "", hash);
    lastLocationHash = location.hash;
    guideRequested = true; pendingGuide = null; guideUnavailable = false; instructionsRoute = route;
    onDismissStartup();
    routeInstructionsComponent ??= (await import("./RouteInstructions.svelte")).default;
    window.scrollTo({ top: 0 });
    void recordInstructionOpen(anonymousId, (route.service_links ?? []).map((link) => link.tracking_token)).catch(() => {});
  }

  function runPrimaryAction() {
    if (previewRoute) {
      void openInstructions(previewRoute, false, previewCanSwap ? "swap" : "guide", previewCanSwap);
      return;
    }
    if (!searching) void startSearch();
  }

  async function openService(link: ServiceLink) {
    const popup = window.open("about:blank", "_blank");
    if (popup) popup.opener = null;
    try {
      const execution = await recordServiceOpen(anonymousId, link.tracking_token);
      replaceServiceStats(execution.service);
      if (popup) popup.location.replace(execution.redirect_url); else window.open(execution.redirect_url, "_blank", "noopener,noreferrer");
    } catch (cause) {
      popup?.close();
      error = cause instanceof Error ? cause.message : "Could not open the service";
    }
  }

  async function voteForRoute(route: RouteCandidate, vote: ServiceVote) {
    try {
      replaceRouteFeedback(route.route_id, await setRouteVote(route.route_id, anonymousId, vote));
    } catch (cause) {
      error = cause instanceof Error ? cause.message : "Could not save your route feedback";
    }
  }

  /*
  Futures integration paused; resume this after product approval.
  async function searchFuturesForSwap(response: P2pRouteSearchResponse) {
    futuresController?.abort();
    const request = ++futuresRequestId;
    futuresOpportunities = [];
    futuresError = "";
    const responseTargetAmount = mapRoutes(response).find(
      (route) => route.status === "complete" && route.target_currency === selectedTargetCurrency,
    )?.target_amount;

    const side = [
      sourceMethod?.kind === "wallet"
        ? { currency: selectedSourceCurrency, amount: amountNumber(amount) }
        : null,
      targetMethod?.kind === "wallet"
        ? {
            currency: selectedTargetCurrency,
            amount: amountSide === "target"
              ? amountNumber(targetAmount)
              : Number(responseTargetAmount ?? 0),
          }
        : null,
    ].find((candidate) =>
      candidate
      && CRYPTO_CURRENCIES.has(candidate.currency.toUpperCase())
      && candidate.currency.toUpperCase() !== "USDT",
    );
    if (!side) return;

    const price = marketPrices[side.currency.toUpperCase()]
      ?? (["USDC", "DAI", "FDUSD"].includes(side.currency.toUpperCase()) ? 1 : undefined);
    const notionalUsdt = side.amount * (price ?? 0);
    if (!Number.isFinite(notionalUsdt) || notionalUsdt < 0.01 || notionalUsdt > 100_000_000) return;

    const activeController = new AbortController();
    futuresController = activeController;
    futuresLoading = true;
    try {
      const response = await searchFutures(side.currency, notionalUsdt, [], activeController.signal);
      if (activeController.signal.aborted || request !== futuresRequestId) return;
      futuresOpportunities = response.opportunities;
    } catch (cause) {
      if (!activeController.signal.aborted && request === futuresRequestId) {
        futuresError = cause instanceof Error ? cause.message : "Could not load futures quotes";
      }
    } finally {
      if (request === futuresRequestId) futuresLoading = false;
    }
  }
  */

  async function startSearch(countActivity = true) {
    if (debounceTimer) window.clearTimeout(debounceTimer);
    debounceTimer = undefined;
    if ((!corridor && !useDiscovery) || !sourceMethod || !targetMethod) return;
    const desiredTarget = amountNumber(targetAmount);
    const targetDriven = amountSide === "target" && Number.isFinite(desiredTarget) && desiredTarget > 0;
    const value = targetDriven && targetAmountNeedsRate && targetProbeAmount != null ? targetProbeAmount : amountNumber(amount);
    if (!Number.isFinite(value) || value <= 0) return resetResults();
    const sourceWallet = sourceMethod.kind === "wallet", targetWallet = targetMethod.kind === "wallet";
    if ((sourceWallet && !sourceNetwork) || (targetWallet && !targetNetwork)) {
      resetResults();
      error = "No compatible network is available for the selected cryptocurrency";
      return;
    }
    controller?.abort(); cancelRouteRendering(); revealedRouteCount = 0; controller = new AbortController(); const signal = controller.signal; const currentRequest = ++requestId; searchStartedAt = Date.now(); searching = true; awaitingFirstRoute = true; routesFound = 0; foundVenueIds = []; foundVenues = []; venueStats = {}; venueListOpen = false; responseMetrics = new SearchResponseMetrics(); error = null;
    let rerunForTargetAmount = false;
    try {
      const liveQuery = { sourceFiat: selectedSourceCurrency, targetFiat: selectedTargetCurrency, sourceAmount: value, intermediaryAssets: !sourceWallet && !targetWallet && selectedIntermediaryAssets.length ? selectedIntermediaryAssets : undefined, sourceNetwork: sourceWallet ? sourceNetwork?.id : undefined, targetNetwork: targetWallet ? targetNetwork?.id : undefined, sourcePaymentMethod: sourceWallet || sourceMethod.kind === "currency" ? undefined : sourceMethod.p2pQuery, targetPaymentMethod: targetWallet || targetMethod.kind === "currency" ? undefined : targetMethod.p2pQuery, sourcePaymentFeePercent: sourceWallet ? 0 : sourceMethod.bankFeePercent, targetPaymentFeePercent: targetWallet ? 0 : targetMethod.bankFeePercent, sources: selectedSources, methods: selectedExchangeMethods.join(","), allowCrossVenue: true, maxActions: MAX_ROUTE_ACTIONS, limit: 40, countActivity };
      let response: P2pRouteSearchResponse;
      if (useDiscovery) {
        routesExpanded = true;
        const query = { ...discoveryQuery, source_amount: targetDriven && targetAmountNeedsRate ? value.toLocaleString("en-US", { maximumFractionDigits: 20, useGrouping: false }) : normalizeAmount(amount).replace(",", ".") };
        const signature = JSON.stringify(query);
        const previous = signature === discoverySignature ? discoveryRows : [];
        const cursor = signature === discoverySignature ? discoveryCursor : null;
        discoverySignature = signature;
        const payload = { ...query, ...(cursor ? { cursor } : {}) };
        const applyDiscovery = (next: Awaited<ReturnType<typeof searchDiscovery>>) => {
          if (currentRequest !== requestId || signal.aborted) return;
          discoveryRows = mergeDiscoveryRoutes(previous, next.routes, "exchange");
          discoveryCursor = next.next_cursor;
          searchIncomplete = !next.complete || next.coverage.combinations_failed > 0 || next.coverage.combinations_timed_out > 0 || (next.coverage.combinations_partial ?? 0) > 0;
          const adapted = asExchangeResponse(query, next, discoveryRows);
          if (!(amountSide === "target" && targetAmountNeedsRate)) applySearchResponse(adapted);
          if (discoveryRows.length) awaitingFirstRoute = false;
        };
        const result = await searchDiscovery(payload, signal, applyDiscovery);
        response = asExchangeResponse(query, result, discoveryRows);
        if (result.errors.length) error = result.errors.join("; ");
      } else try {
        if (!anonymousId) throw new Error("Anonymous ID unavailable");
        response = await streamP2pRoutes(liveQuery, anonymousId, signal, (event) => {
          if (currentRequest !== requestId) return;
          if (event.type === "search_started") routesFound = Math.max(routesFound, event.routes_found);
          if (event.type === "routes_updated" && !(amountSide === "target" && targetAmountNeedsRate)) {
            applySearchResponse(event);
            if (event.routes.length > 0) awaitingFirstRoute = false;
          }
        });
      } catch (streamError) {
        if (signal.aborted || currentRequest !== requestId) return;
        response = await fetchP2pRoutes({ ...liveQuery, signal, anonymousId });
      }
      if (currentRequest !== requestId) return;
      if (countActivity) recordTrendSearch(mapRoutes(response, false));
      if (targetDriven) {
        const responseRoutes = mapRoutes(response);
        const quotedRoute = responseRoutes.find((route) => routeFamilyKey(route) === targetQuoteRouteKey) ?? responseRoutes[0];
        const quotedSource = Number(quotedRoute?.source_amount);
        const quotedTarget = Number(quotedRoute?.target_amount);
        if (desiredTarget > 0 && quotedSource > 0 && quotedTarget > 0) {
          targetQuoteRouteKey = routeFamilyKey(quotedRoute);
          // An inverse amount belongs to the quoted currencies, even when the
          // first probe searched ANY. Subsequent quotes use that concrete pair.
          if (useDiscovery && selectedSourceCurrency === "ANY") sourceMethodId = quotedRoute.source_payment_method_id ?? `any-${quotedRoute.source_currency}`;
          if (useDiscovery && selectedTargetCurrency === "ANY") targetMethodId = quotedRoute.target_payment_method_id ?? `any-${quotedRoute.target_currency}`;
          const calculatedSource = formatEditableAmount(desiredTarget * quotedSource / quotedTarget, quotedRoute.source_currency);
          const targetPrecision = CRYPTO_CURRENCIES.has(selectedTargetCurrency.toUpperCase()) ? 8 : 2;
          const closeEnough = Math.abs(quotedTarget - desiredTarget) < 0.5 * 10 ** -targetPrecision;
          targetAmountNeedsRate = false;
          targetProbeAmount = null;
          if (!closeEnough && calculatedSource !== amount && targetRefinementAttempts < 6) {
            amount = calculatedSource;
            targetRefinementAttempts += 1;
            rerunForTargetAmount = true;
            resetResults();
          }
        }
      }
      if (!rerunForTargetAmount) {
        applySearchResponse(response); awaitingFirstRoute = false; lastUpdatedAt = Date.now(); clock = Date.now(); searchStartedAt = null;
        // void searchFuturesForSwap(response); // Paused until futures are approved for SWAP.
        if (guideRequested && pendingGuide) {
          const path = pendingGuide.params.get("path");
          const fresh = mapRoutes(response).find(item => item.status === "complete" && item.source_currency === pendingGuide!.sourceCurrency && item.target_currency === pendingGuide!.targetCurrency && (!path || guideRoutePath(item) === path));
          if (fresh) {
            const mode = new URLSearchParams(location.hash.split("?")[1] ?? "").get("view") === "guide" ? "guide" : "swap";
            await openInstructions(fresh, true, mode, mode === "swap");
          } else guideUnavailable = true;
        }
      }
    } catch (cause) {
      if (signal.aborted || currentRequest !== requestId) return;
      if (useDiscovery) discoveryCursor = null;
      error = cause instanceof Error ? cause.message : "Could not search live P2P markets";
    } finally {
      if (currentRequest === requestId) { searching = false; awaitingFirstRoute = false; searchStartedAt = null; }
      if (rerunForTargetAmount) window.setTimeout(() => void startSearch(false), 0);
    }
  }
  function toggleSource(source: P2pSource) { initialSearchReady = true; selectedSources = selectedSources.includes(source) ? (selectedSources.length === 1 ? selectedSources : selectedSources.filter((item) => item !== source)) : [...selectedSources, source]; resetResults(); }
  function toggleExchangeMethod(method: ExchangeMethod) { initialSearchReady = true; selectedExchangeMethods = selectedExchangeMethods.includes(method) ? (selectedExchangeMethods.length === 1 ? selectedExchangeMethods : selectedExchangeMethods.filter((item) => item !== method)) : EXCHANGE_METHODS.filter((item) => item === method || selectedExchangeMethods.includes(item)); resetResults(); }
  function toggleAsset(asset: string) { initialSearchReady = true; selectedIntermediaryAssets = selectedIntermediaryAssets.includes(asset) ? selectedIntermediaryAssets.filter((item) => item !== asset) : [...selectedIntermediaryAssets, asset]; resetResults(); }
  function onDocumentMouseDown(event: MouseEvent) { if (modalOpen && settingsElement && !settingsElement.contains(event.target as Node)) closeSettings(); }
  function closeSettings() { settingsOpen = false; exchangesOpen = false; settingsQuery = ""; exchangesQuery = ""; }
  function openSettings() { closeSettings(); settingsOpen = true; }
  function openExchanges() { closeSettings(); exchangesOpen = true; }
  function setRefreshSeconds(seconds: RefreshSeconds) {
    refreshSeconds = seconds;
    customRefreshInput = REFRESH_OPTIONS.includes(seconds) ? "" : String(seconds);
  }
  function updateCustomRefresh(value: string) {
    customRefreshInput = value.replace(/\D/g, "").slice(0, 5);
    const seconds = Number(customRefreshInput);
    if (seconds >= 1 && seconds <= 86400) refreshSeconds = seconds;
  }
  function onSettingsKeyDown(event: KeyboardEvent) { if (event.key === "Escape") closeSettings(); }
  function portalSettingsBackdrop(node: HTMLDivElement) {
    const anchor = document.createComment("settings backdrop");
    node.before(anchor);
    let unlockPage: (() => void) | undefined;
    document.body.appendChild(node);
    unlockPage = lockPageScroll();
    return {
      destroy() {
        unlockPage?.();
        node.remove();
        anchor.remove();
      }
    };
  }
  function startSettingsDrag(event: PointerEvent) {
    if (!window.matchMedia("(max-width: 640px)").matches) return;
    settingsDragging = true;
    settingsDragStartY = event.clientY;
    settingsDragDistance = 0;
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
  }
  function moveSettingsDrag(event: PointerEvent) {
    if (!settingsDragging) return;
    settingsDragDistance = Math.max(0, event.clientY - settingsDragStartY);
    settingsDialog?.style.setProperty("--sheet-drag", `${settingsDragDistance}px`);
  }
  function endSettingsDrag() {
    if (!settingsDragging) return;
    const shouldClose = settingsDragDistance > 72 || (settingsDialog && settingsDragDistance > settingsDialog.clientHeight * 0.18);
    settingsDragging = false;
    if (shouldClose) {
      closeSettings();
    } else {
      settingsDialog?.style.removeProperty("--sheet-drag");
    }
  }
  function hideBrokenImage(event: Event) {
    const image = event.currentTarget as HTMLImageElement;
    image.style.display = "none";
    const fallback = image.parentElement?.querySelector<HTMLElement>("[data-icon-fallback]");
    if (fallback) fallback.style.display = "inline";
  }
  function fallbackSourceIcon(event: Event, source: P2pSource) {
    const image = event.currentTarget as HTMLImageElement;
    image.onerror = null;
    image.src = venueIcon(source);
  }
  function fallbackAssetIcon(event: Event) {
    const image = event.currentTarget as HTMLImageElement;
    image.onerror = null;
    image.src = assetIcon("generic");
  }

  onMount(() => {
    void refreshMarketPrices();
    marketRefreshTimer = window.setInterval(() => void refreshMarketPrices(), 60 * 1000);
    const shared = readSharedExchange();
    const sharedLanguage = shared?.params.get("lang");
    if (shared && (sharedLanguage === "en" || sharedLanguage === "ru" || sharedLanguage === "hy")) setLocale(sharedLanguage);
    let methodsReady = false;
    let corridorsReady = false;
    let providersReady = false, networksReady = false;
    const markUrlReady = () => { if (methodsReady && corridorsReady && providersReady && networksReady) { if (shared) { restoreShared(shared); initialSearchReady = true; } urlReady = true; } };
    let savedSourceIds: string[] = [];
    let savedKnownSourceIds: string[] = [];
    try {
      anonymousId = getAnonymousUserId() ?? "";
      amount = shared?.amount ?? localStorage.getItem(STORAGE.amount) ?? "0";
      corridorId = localStorage.getItem(STORAGE.corridor) ?? ""; sourceMethodId = localStorage.getItem(STORAGE.sourceMethod) ?? sourceMethodId; targetMethodId = localStorage.getItem(STORAGE.targetMethod) ?? targetMethodId; sourceNetworkId = localStorage.getItem(STORAGE.sourceNetwork) ?? sourceNetworkId; targetNetworkId = localStorage.getItem(STORAGE.targetNetwork) ?? targetNetworkId;
      const savedDirection = localStorage.getItem(STORAGE.direction); if (savedDirection != null) directionReversed = savedDirection === "true";
      savedSourceIds = localStorage.getItem(STORAGE.sources)?.split(",").map((value) => value.trim()).filter(Boolean) ?? [];
      savedKnownSourceIds = localStorage.getItem(STORAGE.knownSources)?.split(",").map((value) => value.trim()).filter(Boolean) ?? [];
      const savedMethods = localStorage.getItem(STORAGE.methods)?.split(",").filter((method): method is ExchangeMethod => EXCHANGE_METHODS.includes(method as ExchangeMethod)) ?? [];
      if (savedMethods.length) selectedExchangeMethods = EXCHANGE_METHODS.filter((method) => savedMethods.includes(method));
      const savedAssets = localStorage.getItem(STORAGE.assets); if (savedAssets != null) selectedIntermediaryAssets = [...new Set(savedAssets.split(",").map((asset) => asset.trim().toUpperCase()).filter(Boolean))];
      const savedRefresh = Number(localStorage.getItem(STORAGE.refresh)); if (Number.isInteger(savedRefresh) && savedRefresh >= 0 && savedRefresh <= 86400) setRefreshSeconds(savedRefresh);
      const savedActivityPeriod = localStorage.getItem(STORAGE.activityPeriod); if (SEARCH_ACTIVITY_PERIODS.includes(savedActivityPeriod as SearchActivityPeriod)) activityPeriod = savedActivityPeriod as SearchActivityPeriod;
      routesExpanded = localStorage.getItem(STORAGE.routesVisible) !== "false";
      const savedActivityVisible = localStorage.getItem(STORAGE.activityVisible);
      activityExpanded = !window.matchMedia("(max-width: 980px)").matches && savedActivityVisible === "true";
      if (activityExpanded && !routesExpanded) bringActivityIntoView("auto");
    } catch {}
    void registerAnonymousUser(anonymousId).catch(() => {});
    preferencesLoaded = true;
    // Keep a saved route search off the initial critical path. User changes
    // still enable the normal debounced search immediately.
    initialSearchTimer = window.setTimeout(() => initialSearchReady = true, 1500);
    fetchNetworks().then((items) => { if (items.length) networks = items; }).catch(() => {}).finally(() => { networksReady = true; markUrlReady(); });
    fetchPaymentMethods().then((items) => {
      paymentMethods = items;
      // Resolve the corridor and the saved methods in the same render so the
      // first corridor (AMD→RUB) never appears before the restored selection.
      paymentCatalogLoading = false;
      onPaymentMethodsLoaded(items);
      if (shared) {
        sourceMethodId = sharedMethod(items, shared.sourceCurrency, "sender", shared.params.get("from") ?? sourceMethodId)?.id ?? sourceMethodId;
        targetMethodId = sharedMethod(items, shared.targetCurrency, "recipient", shared.params.get("to") ?? targetMethodId)?.id ?? targetMethodId;
      }
    }).catch((cause: Error) => { paymentCatalogError = cause.message; error ??= cause.message; }).finally(() => { paymentCatalogLoading = false; methodsReady = true; markUrlReady(); });
    fetchProviders().then((providers) => {
      p2pSources = providerSources(providers);
      onProvidersLoaded(providers);
      foundVenues = foundVenueOptions();
      venueNames = Object.fromEntries(p2pSources.map((provider) => [provider.id.toLowerCase(), provider.label]));
      venueUrls = Object.fromEntries(providers.map((provider) => [provider.slug.toLowerCase(), provider.source_url]));
      providerGuidance = Object.fromEntries(
        providers
          .filter((provider) => provider.guidance)
          .map((provider) => [provider.slug.toLowerCase(), provider.guidance as ProviderGuidance]),
      );
      const catalog = new Set(p2pSources.map((source) => source.id));
      const live = p2pSources.filter((source) => source.searchMode === "selectable").map((source) => source.id);
      const restored = [...new Set(savedSourceIds.filter((source) => catalog.has(source) && p2pSources.find((item) => item.id === source)?.searchMode === "selectable"))];
      const known = new Set(savedKnownSourceIds.length ? savedKnownSourceIds : savedSourceIds);
      const newlyAdded = live.filter((source) => !known.has(source));
      selectedSources = savedSourceIds.length ? [...new Set([...restored, ...newlyAdded])] : live;
      try { localStorage.setItem(STORAGE.knownSources, live.join(",")); } catch {}
    }).catch((cause: Error) => error ??= cause.message).finally(() => { providersReady = true; markUrlReady(); });
    fetchCorridors().then((response) => {
      const savedDirection = localStorage.getItem(STORAGE.direction);
      const sharedCorridor = shared ? response.items.find((item) => (item.source_currency === shared.sourceCurrency && item.target_currency === shared.targetCurrency) || (item.source_currency === shared.targetCurrency && item.target_currency === shared.sourceCurrency)) : null;
      corridors = response.items; corridorId = sharedCorridor?.id || corridorId || response.items[0]?.id || "";
      if (shared && sharedCorridor?.source_currency === shared.targetCurrency && sharedCorridor.target_currency === shared.sourceCurrency) directionReversed = true; else if (shared) directionReversed = false; else if (savedDirection != null) directionReversed = savedDirection === "true";
    }).catch((cause: Error) => error = cause.message).finally(() => { corridorsReady = true; markUrlReady(); });
    window.addEventListener("hashchange", locationChanged);
    window.addEventListener("popstate", locationChanged);
    document.addEventListener("mousedown", onDocumentMouseDown);
    clockTimer = window.setInterval(() => clock = Date.now(), 1000);
  });
  afterUpdate(() => {
    if (modalOpen === settingsWasOpen) return;
    settingsWasOpen = modalOpen;
    if (modalOpen) {
      window.addEventListener("keydown", onSettingsKeyDown);
      void tick().then(() => (settingsOpen ? settingsSearchInput : exchangesSearchInput)?.focus());
    } else {
      window.removeEventListener("keydown", onSettingsKeyDown);
    }
  });
  onDestroy(() => {
    controller?.abort();
    // futuresController?.abort(); // Paused until futures are approved for SWAP.
    activityController?.abort();
    marketController?.abort();
    cancelRouteRendering();
    if (debounceTimer) clearTimeout(debounceTimer);
    if (refreshTimer) clearInterval(refreshTimer);
    if (clockTimer) clearInterval(clockTimer);
    if (marketRefreshTimer) clearInterval(marketRefreshTimer);
    if (initialSearchTimer) clearTimeout(initialSearchTimer);
    if (typeof document !== "undefined") document.removeEventListener("mousedown", onDocumentMouseDown);
    if (typeof window !== "undefined") { window.removeEventListener("keydown", onSettingsKeyDown); window.removeEventListener("hashchange", locationChanged); window.removeEventListener("popstate", locationChanged); }
  });
</script>

<svelte:window on:resize={closeInlineActivityOnMobile} />

<section hidden={guideRequested} class="shell" class:localeLong={activeLocale !== "en"} class:introReady={introCompleted} id="transfer">
  <div class="hero">
    <ScrambleHeadline phrases={home.heroPhrases} active={introCompleted} />
    <p>{home.swapSubtitle}</p>
  </div>
  <noscript><p class="nojsNotice">{home.nojs}</p></noscript>
  <div class="workspace" class:activityExpanded class:routesCollapsed={!routesExpanded} style:--amount-digits={converterAmountDigits}>
    <div class="converterStack">
    <div class="card" class:modalOpen bind:this={converterCard}>
      <md-elevation></md-elevation>
      <div class="cardTop">
        <h2 class="cardTitle">{t("Bridge", {}, activeLocale)}</h2>
        <div class="cardActions" bind:this={settingsElement}>
          <button type="button" class="helpButton" disabled={!paymentMethods.some(method => method.kind === "bank" && (method.role === "sender" || method.role === "both")) || !paymentMethods.some(method => method.kind === "bank" && (method.role === "recipient" || method.role === "both"))} on:click={() => void openWalkthrough()} aria-label={t("How to find a route", {}, activeLocale)} title={t("How to find a route", {}, activeLocale)} data-testid="start-converter-walkthrough">?<md-ripple></md-ripple></button>
          <button type="button" class="refreshButton" on:click={() => void startSearch()} disabled={!hasAmount || searching} aria-label={t("Refresh routes now", {}, activeLocale)} use:hotkey={{ keys: ["alt+f7", "alt+r"], allowInInputs: true }}><img class:refreshSpin={awaitingFirstRoute} src="/icons/ui/route-refresh.svg" alt="" width="18" height="18" aria-hidden="true" /><md-ripple></md-ripple></button>
          <div class="settingsWrap">
            <button type="button" class="exchangesButton" on:click={() => exchangesOpen ? closeSettings() : openExchanges()} aria-haspopup="dialog" aria-expanded={exchangesOpen} aria-label={t("Choose exchanges", {}, activeLocale)}><img src="/icons/ui/exchanges.svg" alt="" width="18" height="18" aria-hidden="true" /><md-ripple></md-ripple></button>
          </div>
          <div class="settingsWrap">
            <button type="button" class="settingsButton" on:click={() => settingsOpen ? closeSettings() : openSettings()} aria-haspopup="dialog" aria-expanded={settingsOpen} aria-label={t("Route refresh settings", {}, activeLocale)} use:hotkey={{ keys: "alt+s", allowInInputs: true }}><img src="/icons/ui/route-settings.svg" alt="" width="18" height="18" aria-hidden="true" /><md-ripple></md-ripple></button>
          </div>
          {#if settingsOpen}
            <div class="settingsBackdrop" use:portalSettingsBackdrop on:mousedown={closeSettings} role="presentation">
              <div class:settingsDragging class="settingsMenu settingsModal" bind:this={settingsDialog} role="dialog" aria-modal="true" aria-label="Settings" tabindex="-1" on:mousedown|stopPropagation>
                <div class="settingsModalHeader"><span class="settingsSheetHandle" aria-hidden="true" on:pointerdown={startSettingsDrag} on:pointermove={moveSettingsDrag} on:pointerup={endSettingsDrag} on:pointercancel={endSettingsDrag}></span></div>
                <div class="searchRow"><label class="searchBox"><svg width="18" height="18" viewBox="0 0 24 24" fill="none" aria-hidden="true"><circle cx="11" cy="11" r="7" stroke="currentColor" stroke-width="1.7"/><path d="m20 20-4-4" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/></svg><input bind:this={settingsSearchInput} type="search" bind:value={settingsQuery} placeholder="Search settings" aria-label="Search settings" /></label><button type="button" class="closeButton" title="Close settings (Esc)" aria-label="Close settings" on:click={closeSettings}><kbd>esc</kbd></button></div>
                <div class="titleBar"><h2 class="title">Settings</h2></div>
                <div class="settingsModalContent">
                  {#if showRefreshSettings}
                    <section class="settingsSection"><div class="settingsSectionHeading"><strong>Auto-refresh</strong><span>Refresh routes automatically</span></div>
                      <div class="refreshChoice" style={`--refresh-shift: ${(!REFRESH_OPTIONS.includes(refreshSeconds) ? REFRESH_OPTIONS.length : REFRESH_OPTIONS.indexOf(refreshSeconds)) * 100}%`}>
                        <span class="refreshChoiceSlider" aria-hidden="true"></span>
                        {#each REFRESH_OPTIONS as seconds}<button type="button" aria-pressed={refreshSeconds === seconds} on:click={() => setRefreshSeconds(seconds)}>{refreshOptionLabel(seconds)}</button>{/each}
                        <input type="text" inputmode="numeric" pattern="[0-9]*" maxlength="5" placeholder="sec" title="1–86400 seconds" aria-label="Custom refresh interval in seconds" value={customRefreshInput} on:input={(event) => updateCustomRefresh(event.currentTarget.value)} />
                      </div>
                    </section>
                  {/if}
                  {#if showExchangeMethods}
                    <section class="settingsSection"><div class="settingsSectionHeading"><strong>{t("Exchange methods", {}, activeLocale)}</strong><span>Choose any categories</span></div>
                      <div class="settingsToggleGrid" aria-label={t("Exchange methods", {}, activeLocale)}>{#each EXCHANGE_METHODS as method}{@const enabled = selectedExchangeMethods.includes(method)}<button type="button" class="settingsToggleOption" aria-pressed={enabled} on:click={() => toggleExchangeMethod(method)}><span>{exchangeMethodLabel(method)}</span><span class="iosSwitch" class:iosSwitchOn={enabled} aria-hidden="true"><i></i></span></button>{/each}</div>
                    </section>
                  {/if}
                  {#if settingsQuery && !showRefreshSettings && !showExchangeMethods}<p class="settingsNoResults">No matching settings</p>{/if}
                </div>
              </div>
            </div>
          {/if}
          {#if exchangesOpen}
            <div class="settingsBackdrop" use:portalSettingsBackdrop on:mousedown={closeSettings} role="presentation">
              <div class:settingsDragging class="settingsMenu settingsModal" bind:this={settingsDialog} role="dialog" aria-modal="true" aria-label="Exchange selection" tabindex="-1" on:mousedown|stopPropagation>
                <div class="settingsModalHeader"><span class="settingsSheetHandle" aria-hidden="true" on:pointerdown={startSettingsDrag} on:pointermove={moveSettingsDrag} on:pointerup={endSettingsDrag} on:pointercancel={endSettingsDrag}></span></div>
                <div class="searchRow"><label class="searchBox"><svg width="18" height="18" viewBox="0 0 24 24" fill="none" aria-hidden="true"><circle cx="11" cy="11" r="7" stroke="currentColor" stroke-width="1.7"/><path d="m20 20-4-4" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/></svg><input bind:this={exchangesSearchInput} type="search" bind:value={exchangesQuery} placeholder="Search exchanges and crypto" aria-label="Search exchanges and crypto" /></label><button type="button" class="closeButton" title="Close exchanges (Esc)" aria-label="Close exchanges" on:click={closeSettings}><kbd>esc</kbd></button></div>
                <div class="titleBar"><h2 class="title">Choose exchanges</h2></div>
                <div class="settingsModalContent">
                  <section class="settingsSection"><div class="settingsSectionHeading"><strong>Exchanges</strong><span>Switch providers on or off</span></div>
                    <div class="settingsToggleGrid exchangeChoiceList" aria-label="Exchanges to search">{#each filteredExchangeChoices as source}{@const enabled = selectedSources.includes(source.id)}<button type="button" class="settingsToggleOption" aria-pressed={enabled} title={sourceTitle(source)} on:click={() => toggleSource(source.id)}><span class="settingsToggleLabel"><span class="sourceOptionIcon" aria-hidden="true"><img src={source.iconUrl} alt="" width="18" height="18" loading="lazy" decoding="async" on:error={(event) => fallbackSourceIcon(event, source.id)} /></span>{source.label}</span><span class="iosSwitch" class:iosSwitchOn={enabled} aria-hidden="true"><i></i></span></button>{/each}</div>
                    {#if filteredAlwaysOnProviders.length}<div class="alwaysOnProviders"><div class="alwaysOnHeading"><strong>Direct quote providers</strong><span>Compared automatically</span></div><div class="settingsToggleGrid exchangeChoiceList">{#each filteredAlwaysOnProviders as provider}<div class="settingsToggleOption alwaysOnProvider" title={sourceTitle(provider)}><span class="settingsToggleLabel"><span class="sourceOptionIcon" aria-hidden="true"><img src={provider.iconUrl} alt="" width="18" height="18" loading="lazy" decoding="async" on:error={(event) => fallbackSourceIcon(event, provider.id)} /></span>{provider.label}</span><small>Always on</small></div>{/each}</div></div>{/if}
                    {#if !exchangesQuery || "cryptocurrency intermediary crypto currency all available".includes(exchangesQuery.trim().toLowerCase()) || filteredIntermediaryAssets.length}
                      <div class="settingsSection"><div class="settingsSectionHeading"><strong>Cryptocurrency intermediary</strong><span>Select assets used between currencies</span></div>
                        <div class="settingsToggleGrid exchangeChoiceList" aria-label="Cryptocurrency intermediaries">
                          {#if !exchangesQuery || "all available".includes(exchangesQuery.trim().toLowerCase())}<button type="button" class="settingsToggleOption" aria-pressed={selectedIntermediaryAssets.length === 0} on:click={() => { selectedIntermediaryAssets = []; resetResults(); }}><span>All available</span><span class="iosSwitch" class:iosSwitchOn={selectedIntermediaryAssets.length === 0} aria-hidden="true"><i></i></span></button>{/if}
                          {#each filteredIntermediaryAssets as asset}{@const enabled = selectedIntermediaryAssets.length === 0 || selectedIntermediaryAssets.includes(asset)}<button type="button" class="settingsToggleOption" aria-pressed={enabled} on:click={() => toggleAsset(asset)}><span class="settingsToggleLabel"><span class="intermediaryAssetIcon" aria-hidden="true"><img src={intermediaryIcon(asset)} alt="" width="18" height="18" loading="lazy" decoding="async" on:error={fallbackAssetIcon} /></span>{asset}</span><span class="iosSwitch" class:iosSwitchOn={enabled} aria-hidden="true"><i></i></span></button>{/each}
                        </div>
                      </div>
                    {/if}
                    {#if exchangesQuery && !filteredExchangeChoices.length && !filteredAlwaysOnProviders.length && !filteredIntermediaryAssets.length && !"cryptocurrency intermediary crypto currency all available".includes(exchangesQuery.trim().toLowerCase())}<p class="settingsNoResults">No matching exchanges or crypto</p>{/if}
                  </section>
                </div>
              </div>
            </div>
          {/if}
        </div>
      </div>

      <div class="moneyStack">
      <div class="moneyPanel moneyPanelSource exchangeMoneyPanel">
        <div class="panelCopy"><label for="exchange-amount">{t("You send", {}, activeLocale)}</label><input id="exchange-amount" class="amountInput" type="text" inputmode="decimal" autocomplete="off" spellcheck="false" value={displayedSourceInput} on:focus={(event) => focusAmountInput(event, "source")} on:blur={() => blurAmountInput("source")} on:input={(event) => { sourceMaxActive = false; updateSourceAmount(event.currentTarget.value); }} aria-label={sourceAmountUsd && sourceUsdAvailable ? t("Amount to send in USD", {}, activeLocale) : t("Amount to send", {}, activeLocale)} /></div>
        <div class="marketMeta">
          <span class="marketValue" aria-label={sourceAmountUsd && sourceUsdAvailable ? t("Approximate token amount", {}, activeLocale) : marketUsd.source === null ? undefined : t("Approximate USD market value", {}, activeLocale)}>{#if sourceAmountUsd && sourceUsdAvailable}{formatTokenMarketValue(Number(displayedSourceAmount.replace(",", ".")), selectedSourceCurrency)}{:else}{marketUsd.source === null ? "" : formatMarketUsd(marketUsd.source)}{/if}</span>
          {#if sourceMethod?.kind === "wallet"}
            <button type="button" class="usdToggle" class:usdToggleActive={sourceAmountUsd} aria-pressed={sourceAmountUsd} disabled={!sourceUsdAvailable} title={t("Toggle USD amount input", {}, activeLocale)} aria-label={t("Toggle USD amount input", {}, activeLocale)} use:hotkey={{ keys: "shift+$", allowInInputs: true }} on:click={toggleSourceUsd}>USD<md-ripple disabled={!sourceUsdAvailable}></md-ripple></button>
          {/if}
          {#if sourceMethod?.kind === "wallet" && sourceWalletBalance}
            <button type="button" class="usdToggle" class:usdToggleActive={sourceMaxActive} aria-pressed={sourceMaxActive} title={sourceMaxActive ? t("Clear max amount", {}, activeLocale) : t("Use full wallet balance", {}, activeLocale)} aria-label={sourceMaxActive ? t("Clear max amount", {}, activeLocale) : t("Use full wallet balance", {}, activeLocale)} use:hotkey={{ keys: "shift+*", allowInInputs: true }} on:click={applySourceMax}>Max<md-ripple></md-ripple></button>
          {/if}
        </div>
        <div class="methodControls">
          <button type="button" class="methodTrigger" data-tooltip={sourceMethod?.kind === "wallet" ? `${sourceCurrencyChoice} · ${t(sourceMethod.name, {}, activeLocale)}` : t(methodTitle(sourceMethod), {}, activeLocale)} on:click={() => void openMethodPicker("source")} use:hotkey={{ keys: "shift+t", allowInInputs: true }} aria-label={`Select sending ${methodNoun(sourceMethod)}: ${sourceMethod ? methodTitle(sourceMethod) : "none"}`}>
            <span class="methodAvatar" style:background-color={paymentMethodFavicon(sourceMethod) ? "transparent" : sourceMethod?.color ?? "#171a17"} aria-hidden="true">{#if paymentMethodFavicon(sourceMethod)}<img src={paymentMethodFavicon(sourceMethod) ?? ""} alt="" width="48" height="48" loading="lazy" decoding="async" on:error={hideBrokenImage} /><span data-icon-fallback style="display:none">{sourceMethod?.initials ?? corridor?.source_country ?? "—"}</span>{:else}<span>{sourceMethod?.initials ?? corridor?.source_country ?? "—"}</span>{/if}</span>
            <span class="methodText" class:methodTextAsset={sourceMethod?.kind === "wallet"}><strong>{t(methodTitle(sourceMethod), {}, activeLocale)}</strong></span><svg width="15" height="15" viewBox="0 0 16 16" fill="none" aria-hidden="true"><path d="m4 6 4 4 4-4" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" /></svg>
          </button>
          <div class="networkControl"><button type="button" class="networkButton" use:hotkey={{ keys: "shift+c", allowInInputs: true }} on:click={() => sourceMethod?.kind === "wallet" ? openNetworkPicker("source") : openCurrencyPicker("source")} aria-haspopup="dialog" aria-label={sourceMethod?.kind === "wallet" ? `Select sending network: ${sourceNetwork?.name ?? "none"}` : `Select sending currency: ${sourceCurrencyChoice}`} title={sourceMethod?.kind === "wallet" ? sourceNetwork?.name ?? "Select network" : sourceCurrencyChoice === "ANY" ? t("The same amount is compared separately in each starting currency.", {}, activeLocale) : sourceCurrencyChoice}><span class:currencyDot={sourceMethod?.kind !== "wallet"} class:flagDot={Boolean(sourceCurrencyFlag)} class="networkDot" aria-hidden="true">{#if sourceMethod?.kind === "wallet" && sourceNetwork}<img src={networkIcon(sourceNetwork.name)} alt="" width="18" height="18" loading="lazy" decoding="async" />{:else if sourceCurrencyFlag}<img src={sourceCurrencyFlag} alt="" width="18" height="18" decoding="async" />{:else}{currencyMark(sourceCurrencyChoice)}{/if}</span><span class="networkCopy">{#if sourceMethod?.kind === "wallet" && sourceNetwork}<span class="networkName">{sourceNetwork.name}</span>{:else}<strong>{sourceCurrencyChoice}</strong>{/if}</span><svg class="networkChevron" width="14" height="14" viewBox="0 0 16 16" fill="none" aria-hidden="true"><path d="m4 6 4 4 4-4" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" /></svg></button></div>
        </div>
      </div>
      <ExchangeFlowBridge reversed={directionReversed} overlay onSwap={swapDirection} label={t("Swap sender and recipient", {}, activeLocale)}><button type="button" class="routesToggle" class:routesToggleOpen={routesExpanded} on:click={toggleRoutes} aria-label={t(routesExpanded ? "Hide routes" : "Show routes", {}, activeLocale)} aria-expanded={routesExpanded} title={t(routesExpanded ? "Hide routes" : "Show routes", {}, activeLocale)}><span aria-hidden="true">❯</span></button></ExchangeFlowBridge>
      <div class="moneyPanel moneyPanelTarget exchangeMoneyPanel">
        <div class="panelCopy"><label for="exchange-output">{t("Recipient gets", {}, activeLocale)}</label><input id="exchange-output" class:amountOutputEmpty={!previewRoute && amountSide !== "target"} class="amountInput amountOutput" type="text" inputmode="decimal" autocomplete="off" spellcheck="false" value={displayedTargetInput} on:focus={(event) => focusAmountInput(event, "target")} on:blur={() => blurAmountInput("target")} on:input={(event) => updateTargetAmount(event.currentTarget.value)} aria-label={t("Amount to receive", {}, activeLocale)} /><span class="marketValue" aria-label={marketUsd.target === null ? undefined : t("Approximate USD market value", {}, activeLocale)}>{marketUsd.target === null ? "" : formatMarketUsd(marketUsd.target)}</span></div>
        <div class="methodControls">
          <button type="button" class="methodTrigger" data-tooltip={targetMethod?.kind === "wallet" ? `${targetCurrencyChoice} · ${t(targetMethod.name, {}, activeLocale)}` : t(methodTitle(targetMethod), {}, activeLocale)} on:click={() => void openMethodPicker("target")} use:hotkey={{ keys: "shift+alt+t", allowInInputs: true }} aria-label={`Select recipient ${methodNoun(targetMethod)}: ${targetMethod ? methodTitle(targetMethod) : "none"}`}>
            <span class="methodAvatar" style:background-color={paymentMethodFavicon(targetMethod) ? "transparent" : targetMethod?.color ?? "#171a17"} aria-hidden="true">{#if paymentMethodFavicon(targetMethod)}<img src={paymentMethodFavicon(targetMethod) ?? ""} alt="" width="48" height="48" loading="lazy" decoding="async" on:error={hideBrokenImage} /><span data-icon-fallback style="display:none">{targetMethod?.initials ?? corridor?.target_country ?? "—"}</span>{:else}<span>{targetMethod?.initials ?? corridor?.target_country ?? "—"}</span>{/if}</span>
            <span class="methodText" class:methodTextAsset={targetMethod?.kind === "wallet"}><strong>{t(methodTitle(targetMethod), {}, activeLocale)}</strong></span><svg width="15" height="15" viewBox="0 0 16 16" fill="none" aria-hidden="true"><path d="m4 6 4 4 4-4" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" /></svg>
          </button>
          <div class="networkControl"><button type="button" class="networkButton" use:hotkey={{ keys: "shift+alt+c", allowInInputs: true }} on:click={() => targetMethod?.kind === "wallet" ? openNetworkPicker("target") : openCurrencyPicker("target")} aria-haspopup="dialog" aria-label={targetMethod?.kind === "wallet" ? `Select recipient network: ${targetNetwork?.name ?? "none"}` : `Select recipient currency: ${targetCurrencyChoice}`} title={targetMethod?.kind === "wallet" ? targetNetwork?.name ?? "Select network" : targetCurrencyChoice}><span class:currencyDot={targetMethod?.kind !== "wallet"} class:flagDot={Boolean(targetCurrencyFlag)} class="networkDot" aria-hidden="true">{#if targetMethod?.kind === "wallet" && targetNetwork}<img src={networkIcon(targetNetwork.name)} alt="" width="18" height="18" loading="lazy" decoding="async" />{:else if targetCurrencyFlag}<img src={targetCurrencyFlag} alt="" width="18" height="18" decoding="async" />{:else}{currencyMark(targetCurrencyChoice)}{/if}</span><span class="networkCopy">{#if targetMethod?.kind === "wallet" && targetNetwork}<span class="networkName">{targetNetwork.name}</span>{:else}<strong>{targetCurrencyChoice}</strong>{/if}</span><svg class="networkChevron" width="14" height="14" viewBox="0 0 16 16" fill="none" aria-hidden="true"><path d="m4 6 4 4 4-4" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" /></svg></button></div>
        </div>
      </div>
      </div>
      {#if refreshSeconds > 0}<div class="marketBar"><div class="marketState"><span class="refreshProgress" role="img" aria-label={secondsUntilRefresh === null ? "Auto-refresh is off" : `Refresh in ${secondsUntilRefresh} seconds`}><svg width="18" height="18" viewBox="0 0 18 18" aria-hidden="true"><circle class="refreshTrack" cx="9" cy="9" r="7" pathLength="100" /><circle class="refreshFill" cx="9" cy="9" r="7" pathLength="100" style:stroke-dashoffset={`${100 - refreshProgress}`} /></svg></span><div><span>{lastUpdatedAt ? `Updated ${refreshElapsedSeconds ?? 0}s ago` : t("Public P2P sources only · no order placement", {}, activeLocale)}</span></div></div>{#if secondsUntilRefresh !== null}<span class="nextRefresh">{secondsUntilRefresh}s</span>{/if}</div>{/if}
      <div class:swapActions={previewCanSwap}>
        <button type="button" class="cta" disabled={primaryDisabled} use:hotkey={{ keys: "shift+enter", allowInInputs: true }} on:click={runPrimaryAction} data-testid="start-search" aria-label={previewRoute ? previewCanSwap ? "SWAP" : t("Open route instructions", {}, activeLocale) : t("Find routes", {}, activeLocale)}><span class="ctaContent">{#if previewRoute}{previewCanSwap ? "SWAP" : t("Go", {}, activeLocale)}{:else if searching}<span class="spinner"></span>{t("Finding routes", {}, activeLocale)}{:else if hasAmount}{t("Find routes", {}, activeLocale)}{:else}{t("Enter an amount to begin", {}, activeLocale)}{/if}</span>{#if !searching}<span class="ctaArrow" aria-hidden="true">{" ↗"}</span>{/if}<md-ripple disabled={primaryDisabled}></md-ripple></button>
        {#if previewCanSwap}<button type="button" class="cta guideCta" data-testid="open-swap-guide" use:hotkey={{ keys: "ctrl+shift+enter", allowInInputs: true }} on:click={() => openInstructions(previewRoute!, false, "guide")}>SWAP guide</button>{/if}
      </div>
      <ReferenceRates from={selectedSourceCurrency} to={selectedTargetCurrency} market={sourceMethod?.kind === "cash" || targetMethod?.kind === "cash" ? "cash" : "noncash"} crypto={CRYPTO_CURRENCIES.has(selectedSourceCurrency) || CRYPTO_CURRENCIES.has(selectedTargetCurrency)} ready={urlReady && selectedSourceCurrency !== "ANY" && selectedTargetCurrency !== "ANY"} routes={referenceRoutes} now={clock} locale={activeLocale} />
      {#if error}<div class="errorBox" role="alert">{error}</div>{/if}
    </div>
    <div class="panelToggles">
      <button type="button" class="chartToggle" class:chartToggleOpen={activityExpanded} on:click={toggleActivityGraph} aria-label={t(activityExpanded ? "Hide search activity" : "Show search activity", {}, activeLocale)} aria-expanded={activityExpanded || activityModalOpen} title={t(activityExpanded ? "Hide search activity" : "Show search activity", {}, activeLocale)}><span aria-hidden="true">❯</span></button>
      <button type="button" class="mobileRoutesToggle" class:mobileRoutesToggleOpen={routesExpanded} on:click={toggleRoutes} aria-label={t(routesExpanded ? "Hide routes" : "Show routes", {}, activeLocale)} aria-expanded={routesExpanded} title={t(routesExpanded ? "Hide routes" : "Show routes", {}, activeLocale)}><span aria-hidden="true">❯</span></button>
    </div>
    {#if activityExpanded && !guideRequested}
      <div class="activityReveal" bind:this={activityRevealElement} in:fly={{ y: 18, duration: 380, easing: quintOut }}>
        <SearchActivityChart sourceCurrency={selectedSourceCurrency} targetCurrency={selectedTargetCurrency} hours={activityHours} period={activityPeriod} onPeriodChange={selectActivityPeriod} loading={activityLoading} error={activityError} />
      </div>
    {/if}
    </div>
    {#if routesExpanded}
      <div class="routesReveal" bind:this={routesRevealElement} transition:routesRevealTransition inert={!routesExpanded} aria-hidden={!routesExpanded}>
        <SidePanel {routes} {routesFound} {searchIncomplete} sourceCurrency={selectedSourceCurrency} targetCurrency={selectedTargetCurrency} selectedRouteId={selected?.route_id ?? null} onSelect={selectRoute} onOpenInstructions={openInstructions} onVote={voteForRoute} {searching} {renderingRoutes} {foundVenues} {venueNames} networkNames={Object.fromEntries(networks.map((network) => [network.id, network.name]))} searched={lastUpdatedAt !== null} {hasAmount} {showBelarusP2pWarning} {onOpenBelarusP2pWarning} onOpenSearchActivity={() => activityModalOpen = true} {venueListOpen} onOpenVenueList={() => venueListOpen = true} {selectedVenueId} onSelectVenue={(venueId) => selectedVenueId = venueId} />
      </div>
    {/if}
  </div>
  {#if venueListOpen}<VenueListModal venues={foundVenues} stats={venueStats} {selectedVenueId} onSelectVenue={(venueId) => selectedVenueId = venueId} onClose={() => venueListOpen = false} />{/if}
  {#if activityModalOpen && !guideRequested}<SearchActivityModal sourceCurrency={selectedSourceCurrency} targetCurrency={selectedTargetCurrency} hours={activityHours} period={activityPeriod} onPeriodChange={selectActivityPeriod} loading={activityLoading} error={activityError} onClose={() => activityModalOpen = false} />{/if}
  {#if walkthroughOpen && walkthroughComponent}<svelte:component this={walkthroughComponent} card={converterCard} {paymentMethods} {networks} onClose={() => walkthroughOpen = false} />{/if}
  {#if currencyPicker === "source" || currencyPicker === "target"}<CurrencyPicker open={currencyPicker !== null} selected={currencyPicker === "source" ? sourceCurrencyChoice : targetCurrencyChoice} choices={currencyPicker === "source" ? sourceCurrencyChoices : targetCurrencyChoices} onClose={() => currencyPicker = null} onSelect={(choice) => chooseCurrency(currencyPicker ?? "source", choice)} />{/if}
  {#if paymentPickerComponent}<svelte:component this={paymentPickerComponent} open={methodPicker === "source"} title="Choose where you pay from" role="sender" allowAny onSelectAny={(currency: string) => chooseSource(anyMethod(currency))} {networks} {paymentMethods} selected={sourceMethod} selectedNetwork={sourceNetwork} onClose={() => methodPicker = null} onSelect={chooseSource} /><svelte:component this={paymentPickerComponent} open={methodPicker === "target"} title="Choose where the recipient gets paid" role="recipient" allowAny onSelectAny={(currency: string) => chooseTarget(anyMethod(currency))} {networks} {paymentMethods} selected={targetMethod} selectedNetwork={targetNetwork} onClose={() => methodPicker = null} onSelect={chooseTarget} />{/if}
  {#if networkPicker === "source" || networkPicker === "target"}<NetworkPicker open={networkPicker !== null} networks={networkPicker === "source" ? sourceNetworks : targetNetworks} selected={networkPicker === "source" ? sourceNetwork : targetNetwork} onClose={() => networkPicker = null} onSelect={selectNetwork} />{/if}

</section>
{#if guideRequested}
  {#if routeInstructionsComponent && instructionsRoute}
    {#key instructionsRoute.route_id}
      <svelte:component this={routeInstructionsComponent} route={instructionsRoute} initialMode={instructionsMode} startAtSwap={instructionsStartAtSwap} {venueNames} {venueUrls} {providerGuidance} networkNames={Object.fromEntries(networks.map((network) => [network.id, network.name]))} onOpenService={openService} onClose={closeGuide} />
    {/key}
  {:else}
    <section class="guideLoading" aria-live="polite"><span class="loadingMark">↗</span><h1>{t(guideUnavailable ? "This route is no longer available" : error ? "Could not load this guide" : "Preparing your guide", {}, activeLocale)}</h1><p>{t(guideUnavailable ? "Quotes have changed. Choose a current route to continue." : error ? "Try again or choose a current route." : "Checking the selected banks, networks and platforms for a fresh quote.", {}, activeLocale)}</p><button type="button" on:click={() => locationChanged(true)}>{t("Try again", {}, activeLocale)}</button><button type="button" on:click={closeGuide}>← {t("Back to routes", {}, activeLocale)}</button></section>
  {/if}
{/if}

<style>
.shell[hidden] { display: none; }
.guideLoading { min-height: 70vh; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 24px; padding: 32px; text-align: center; }.loadingMark { font-size: 50px; color: var(--color-accent-text); }.guideLoading h1 { font-size: 32px; }.guideLoading p { color: var(--color-text-soft); }.guideLoading button { min-height: 44px; padding: 10px 20px; border: 1px solid var(--color-border); border-radius: 12px; }

.shell {
  position: relative;
  width: 100%;
  padding: 62px var(--page-gutter) 0;
  font-family: var(--font-sans);
}

.hero {
  width: min(var(--layout-width), 100%);
  margin: 0 auto 42px;
  text-align: center;
}

.shell.introReady .workspace { animation: workspaceIn .72s cubic-bezier(.22, 1, .36, 1) both; }
.shell.introReady .hero > p { animation: heroIn .5s .1s cubic-bezier(.22, 1, .36, 1) both; }

.nojsNotice { max-width: 900px; margin: 0 auto 24px; color: var(--color-text-soft); font-size: 16px; line-height: 1.6; }

.modeTabs,
.cardActions,
.intentLabel,
.marketBar,
.marketState,
.nextRefresh,
.selectionBox,
.authBrand,
.demoNote {
  display: flex;
  align-items: center;
}

.hero h1 {
  max-width: 900px;
  margin: 0 auto;
  color: var(--color-text);
  font-size: clamp(44px, 5.5vw, 72px);
  font-weight: 650;
  letter-spacing: -0.065em;
  line-height: 0.96;
}

.hero h1 span {
  position: relative;
  z-index: 0;
  white-space: normal;
}

.hero h1 span::after {
  position: absolute;
  right: -0.05em;
  bottom: 0.02em;
  left: -0.04em;
  z-index: -1;
  height: 0.2em;
  border-radius: 3px;
  background: var(--color-accent);
  content: "";
  transform: rotate(-1deg);
}

@media (min-width: 981px) {
  .hero h1 { white-space: nowrap; }
}




.hero > p {
  max-width: 650px;
  margin: 24px auto 0;
  color: var(--color-text-soft);
  font-size: 16px;
  font-weight: 520;
  line-height: 1.7;
}

.workspace {
  display: grid;
  width: min(1130px, 100%);
  grid-template-columns: minmax(0, 560px) minmax(0, 1fr);
  align-items: start;
  gap: 18px;
  margin: 0 auto;
}

.card {
  position: relative;
  z-index: 2;
  display: flex;
  min-width: 0;
  flex-direction: column;
  gap: 10px;
  padding: 18px;
  overflow: visible;
  border: 1px solid rgba(255, 255, 255, 0.78);
  border-radius: var(--radius-card);
  background: rgba(255, 255, 252, 0.96);
  box-shadow: none;
  backdrop-filter: blur(28px) saturate(145%);
  -webkit-backdrop-filter: blur(28px) saturate(145%);
  isolation: isolate;
}

.card::before {
  position: absolute;
  inset: 0;
  z-index: -1;
  border-radius: inherit;
  background: linear-gradient(145deg, rgba(255,255,255,0.8), transparent 34%);
  content: "";
}

.cardTop {
  display: flex;
  align-items: center;
  justify-content: space-between;
  min-height: 42px;
  padding: 0 2px 5px;
}

.modeTabs {
  gap: 3px;
  padding: 3px;
  border-radius: var(--radius-pill);
  background: var(--color-panel);
}

.modeTabs button {
  min-height: 34px;
  padding: 0 15px;
  border-radius: var(--radius-pill);
  color: var(--color-text-faint);
  font-size: 12px;
  font-weight: 750;
}

.modeTabs button:disabled {
  cursor: not-allowed;
  opacity: 0.48;
}

.modeTabs .modeActive {
  background: #fff;
  color: var(--color-text);
  box-shadow: none;
}

.helpButton { display: grid; width: 39px; height: 39px; place-items: center; border-radius: 8px; color: var(--color-text-faint); font: 750 19px/1 var(--font-sans); transition: color .16s, background .16s; }
.helpButton:hover, .helpButton:focus-visible { color: #132015; background: var(--color-accent); }

.cardActions {
  gap: 5px;
}

.refreshButton,
.exchangesButton,
.settingsButton {
  display: grid;
  width: 39px;
  height: 39px;
  place-items: center;
  border: 1px solid transparent;
  border-radius: 13px;
  color: var(--color-text-soft);
  transition: background 0.15s ease, border-color 0.15s ease, transform 0.15s ease;
}

.refreshButton:hover:not(:disabled),
.exchangesButton:hover,
.settingsButton:hover {
  border-color: var(--color-border);
  border-width: var(--border-highlight-width);
  background: var(--color-panel);
}

.refreshButton:disabled {
  cursor: not-allowed;
  opacity: 0.36;
}

.refreshButton img,
.exchangesButton img,
.settingsButton img {
  display: block;
  width: 18px;
  height: 18px;
  object-fit: contain;
  filter: brightness(0);
}

:global(html[data-theme="dark"]) .refreshButton img,
:global(html[data-theme="dark"]) .exchangesButton img,
:global(html[data-theme="dark"]) .settingsButton img {
  filter: brightness(0) invert(1);
}

.refreshSpin {
  animation: spin 0.75s linear infinite;
}

.settingsWrap {
  position: relative;
}

.settingsBackdrop {
  position: fixed;
  inset: 0;
  z-index: 1100;
  display: grid;
  place-items: center;
  padding: 24px;
  background: #11172255;
  backdrop-filter: blur(5px);
  touch-action: none;
}

.settingsMenu {
  display: flex;
  width: min(100%, 480px);
  max-height: min(620px, 88dvh);
  flex-direction: column;
  overflow: hidden;
  border: 1px solid var(--color-border);
  border-radius: 12px;
  background: var(--color-paper);
  box-shadow: 0 24px 90px #11172224, 0 3px 12px #11172212;
  touch-action: auto;
}

.settingsModalHeader {
  display: none;
}

.settingsClose {
  display: none;
}

.settingsSheetHandle {
  display: none;
}

.searchRow {
  display: flex;
  min-height: 58px;
  flex: 0 0 auto;
  align-items: center;
  gap: 6px;
  padding: 6px 10px 6px 16px;
  border-bottom: 1px solid var(--color-border);
}

.searchBox {
  display: flex;
  min-width: 0;
  min-height: 44px;
  flex: 1;
  align-items: center;
  gap: 10px;
  color: var(--color-text-faint);
}

.searchBox svg { flex: 0 0 auto; }
.searchBox input {
  width: 100%;
  min-width: 0;
  padding: 0;
  border: 0;
  outline: 0;
  background: transparent;
  color: var(--color-text);
  font: inherit;
  font-size: 14px;
  font-weight: 450;
}

.searchBox input::placeholder { color: var(--color-text-faint); opacity: 1; }
.searchRow kbd {
  border: 1px solid var(--color-border);
  border-radius: 4px;
  padding: 3px 5px;
  color: var(--color-text-faint);
  font: 10px var(--font-mono);
}

.closeButton {
  display: grid;
  min-width: 44px;
  min-height: 44px;
  flex: 0 0 44px;
  place-items: center;
  padding: 0;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--color-text-faint);
  cursor: pointer;
}

.closeButton:hover,
.closeButton:focus-visible { background: var(--color-panel-soft); }

.titleBar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 10px 16px 2px;
}

.titleBar h2 { margin: 0; color: var(--color-text-soft); font-size: 11px; font-weight: 500; }

.settingsModalContent {
  min-height: 0;
  flex: 1;
  overflow-y: auto;
  overscroll-behavior: contain;
  padding: 4px 8px 12px;
  scrollbar-gutter: stable;
}

.settingsSection {
  padding: 0 0 8px;
}

.settingsSection + .settingsSection { margin-top: 4px; padding-top: 7px; border-top: 1px solid var(--color-border); }

.settingsSectionHeading {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 8px;
  padding: 7px 8px;
  margin: 0;
}

.settingsSectionHeading strong { color: var(--color-text-faint); font-size: 10px; font-weight: 500; }
.settingsSectionHeading span { color: var(--color-text-faint); font-size: 9px; text-align: right; }

.refreshChoice {
  position: relative;
  display: grid;
  grid-template-columns: repeat(7, minmax(0, 1fr));
  gap: 0;
  padding: 4px;
  border-radius: 14px;
  background: var(--color-panel);
}

.refreshChoiceSlider {
  position: absolute;
  top: 4px;
  bottom: 4px;
  left: 4px;
  width: calc((100% - 8px) / 7);
  border-radius: 10px;
  background: var(--color-accent);
  transition: transform 300ms ease-in-out;
  transform: translateX(var(--refresh-shift));
}

.refreshChoice button,
.refreshChoice input {
  position: relative;
  z-index: 1;
  min-width: 0;
  height: 36px;
  padding: 0 5px;
  border: 0;
  border-radius: 10px;
  background: transparent;
  color: var(--color-text-soft);
  font: inherit;
  font-size: 12px;
  font-weight: 750;
  text-align: center;
}

.refreshChoice button[aria-pressed="true"] { color: #171717; }
.refreshChoice input { outline: 0; }
.refreshChoice input::placeholder { color: var(--color-text-faint); }
.refreshChoice input:focus { box-shadow: inset 0 0 0 1px var(--color-accent); }

.settingsToggleGrid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 8px;
}

.settingsToggleGrid.exchangeChoiceList { grid-template-columns: minmax(0, 1fr); gap: 2px; }
.exchangeChoiceList .settingsToggleOption {
  min-height: 48px;
  padding: 7px 8px;
  border-color: transparent;
  border-radius: 7px;
  background: transparent;
  font-size: 13px;
  font-weight: 600;
}
.exchangeChoiceList .settingsToggleOption:hover,
.exchangeChoiceList .settingsToggleOption:focus-visible { background: var(--color-panel-soft); }
.exchangeChoiceList .sourceOptionIcon,
.exchangeChoiceList .intermediaryAssetIcon {
  width: 32px;
  height: 32px;
  flex-basis: 32px;
  border: 1px solid var(--color-border);
  border-radius: 8px;
}
.exchangeChoiceList .sourceOptionIcon img,
.exchangeChoiceList .intermediaryAssetIcon img { width: 24px; height: 24px; }

.settingsToggleOption {
  display: flex;
  min-width: 0;
  min-height: 48px;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 8px 10px;
  border: 1px solid var(--color-border);
  border-radius: 13px;
  background: var(--color-panel);
  color: var(--color-text-soft);
  font-size: 12px;
  font-weight: 750;
  text-align: left;
  transition: border-color 160ms ease, background 160ms ease;
}

.settingsToggleOption:hover { border-color: var(--color-border-strong); }
.settingsToggleLabel { display: flex; min-width: 0; align-items: center; gap: 8px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

.iosSwitch {
  display: inline-flex;
  width: 34px;
  height: 20px;
  flex: 0 0 34px;
  align-items: center;
  padding: 2px;
  border-radius: 999px;
  background: #a5a5a5;
  transition: background 180ms ease;
}

.iosSwitch i {
  width: 16px;
  height: 16px;
  border-radius: 50%;
  background: white;
  box-shadow: 0 1px 3px rgba(0, 0, 0, 0.22);
  transition: transform 180ms ease;
}

.iosSwitchOn { background: var(--color-accent); }
.iosSwitchOn i { transform: translateX(14px); }
.alwaysOnProvider { color: var(--color-text-faint); }
.alwaysOnProvider small { color: var(--color-good-ink); font-size: 10px; font-weight: 800; white-space: nowrap; }
.settingsNoResults { padding: 22px 0; color: var(--color-text-faint); font-size: 13px; text-align: center; }

.refreshOptions {
  display: grid;
  grid-template-columns: repeat(6, 1fr);
  gap: 5px;
  margin: 17px 0 13px;
}

.refreshOptions button {
  height: 35px;
  border-radius: 10px;
  background: var(--color-panel);
  color: var(--color-text-soft);
  font-size: 12px;
  font-weight: 750;
}

.refreshOptions button[aria-pressed="true"] {
  background: var(--color-accent);
  color: #171717;
}

.sourceSettings {
  margin-top: 15px;
  padding-top: 14px;
  border-top: 1px solid var(--color-border);
}

.sourceSettingsLabel {
  display: block;
  margin-bottom: 8px;
  color: var(--color-text);
  font-size: 13px;
  font-weight: 800;
}

.intermediarySettingsHead {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 8px;
}

.intermediarySettingsHead .sourceSettingsLabel {
  margin-bottom: 8px;
}

.intermediarySettingsHead small {
  color: var(--color-text-faint);
  font-family: var(--font-mono);
  font-size: 12px;
  white-space: nowrap;
}

.sourceOptions {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 6px;
}

.exchangeMethodOptions .sourceOption {
  display: flex;
  align-items: center;
  justify-content: center;
}

.exchangeModalOptions {
  grid-template-rows: repeat(9, minmax(32px, auto));
  grid-auto-flow: column;
  grid-auto-columns: minmax(130px, 1fr);
  margin-top: 14px;
}

.exchangesMenu {
  width: max-content;
  max-width: min(640px, calc(100vw - 32px));
}

.alwaysOnProviders {
  margin-top: 16px;
  padding-top: 14px;
  border-top: 1px solid var(--color-border);
}

.alwaysOnHeading {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 10px;
  margin-bottom: 8px;
}

.alwaysOnHeading strong {
  font-size: 12px;
}

.alwaysOnHeading span {
  color: var(--color-text-faint);
  font-size: 12px;
}

.exchangeOptions .alwaysOnProvider {
  justify-content: flex-start;
  background: color-mix(in srgb, var(--color-good) 12%, transparent);
  color: var(--color-text);
}

.alwaysOnProvider small {
  margin-left: auto;
  color: var(--color-good-ink);
  font-size: 12px;
  font-weight: 800;
  letter-spacing: 0.04em;
  text-transform: uppercase;
}

.intermediaryOptions {
  grid-template-columns: repeat(4, minmax(0, 1fr));
}

.intermediaryOptions .sourceOption:first-child {
  grid-column: 1 / -1;
}

.intermediaryAssetIcon {
  display: inline-grid;
  width: 18px;
  height: 18px;
  flex: 0 0 18px;
  place-items: center;
}

.intermediaryAssetIcon img {
  display: block;
  width: 100%;
  height: 100%;
  object-fit: contain;
}

.sourceOptionIcon {
  display: inline-grid;
  width: 18px;
  height: 18px;
  flex: 0 0 18px;
  place-items: center;
}

.sourceOptionIcon img {
  display: block;
  width: 100%;
  height: 100%;
  object-fit: contain;
}

.exchangeOptions .sourceOption {
  display: flex;
  flex-direction: row;
  align-items: center;
  justify-content: center;
  gap: 5px;
  line-height: 1;
  text-align: left;
  white-space: nowrap;
}

.intermediaryOptions .sourceOption {
  display: flex;
  flex-direction: row;
  align-items: center;
  justify-content: center;
  gap: 5px;
  line-height: 1;
  text-align: left;
  white-space: nowrap;
}

.sourceOption {
  min-height: 32px;
  padding: 0 9px;
  border: 1px solid var(--color-border);
  border-radius: 10px;
  background: var(--color-panel);
  color: var(--color-text-soft);
  font-size: 12px;
  font-weight: 800;
  transition: border-color 0.15s ease, background 0.15s ease, color 0.15s ease, box-shadow 0.15s ease;
}

.sourceOption:hover {
  border-color: var(--color-accent);
  border-width: var(--border-highlight-width);
}

.sourceOptionActive {
  border-color: var(--color-accent);
  border-width: var(--border-highlight-width);
  background: var(--color-accent);
  color: #171717;
  box-shadow: none;
}

.intentLabel {
  justify-content: space-between;
  padding: 5px 5px 3px;
  color: var(--color-text-faint);
  font-size: 12px;
  font-weight: 800;
  letter-spacing: 0.08em;
  text-transform: uppercase;
}

.moneyPanel {
  position: relative;
  display: flex;
  min-height: 136px;
  align-items: center;
  justify-content: space-between;
  gap: 18px;
  padding: 22px;
  overflow: hidden;
  border: 1px solid transparent;
  border-radius: 24px;
  transition: border-color 0.18s ease, box-shadow 0.18s ease, transform 0.18s ease;
}

.moneyPanel::after {
  position: absolute;
  top: -40px;
  right: -30px;
  width: 150px;
  height: 150px;
  border-radius: 50%;
  content: "";
  opacity: 0.6;
  filter: blur(8px);
  pointer-events: none;
}

.moneyPanelSource {
  background: linear-gradient(145deg, #f1f1ec 0%, #f7f7f2 100%);
}

.moneyPanelSource::after {
  background: var(--color-accent-soft);
}

.moneyPanelTarget {
  background: linear-gradient(145deg, #f5f2ff 0%, #f8f7fc 100%);
}

.moneyPanelTarget::after {
  background: rgba(117, 88, 246, 0.14);
}

.moneyPanel:focus-within {
  border-color: var(--color-border-strong);
  border-width: var(--border-highlight-width);
  box-shadow: none; outline: var(--focus-ring-width) solid var(--color-focus); outline-offset: 2px;
}

.panelCopy {
  position: relative;
  z-index: 1;
  display: flex;
  min-width: 0;
  flex: 1;
  flex-direction: column;
  gap: 6px;
}

.panelCopy label {
  color: var(--color-text-soft);
  font-size: 12px;
  font-weight: 750;
}

.amountInput,
.amountOutput,
.amountOutputEmpty {
  display: block;
  width: 100%;
  overflow: hidden;
  border: 0;
  outline: 0;
  background: transparent;
  color: var(--color-text);
  font-family: var(--font-sans);
  font-size: clamp(30px, 4vw, 42px);
  font-weight: 700;
  letter-spacing: -0.055em;
  line-height: 1.05;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-variant-numeric: tabular-nums;
}

.amountOutputEmpty {
  color: var(--color-text-faint);
}

.methodTrigger {
  position: relative;
  z-index: 1;
  display: flex;
  width: min(220px, 52%);
  min-height: 68px;
  flex: 0 0 auto;
  align-items: center;
  gap: 10px;
  padding: 8px 12px 8px 8px;
  overflow: hidden;
  border: 1px solid rgba(19, 22, 19, 0.09);
  border-radius: 19px;
  background: rgba(255, 255, 255, 0.8);
  color: var(--color-text);
  text-align: left;
  box-shadow: none;
  /* Avoid repaint-heavy backdrop sampling while the browser is zooming. */
  backdrop-filter: none;
  -webkit-backdrop-filter: none;
  transition: border-color 0.15s ease, transform 0.15s ease, box-shadow 0.15s ease;
}

.methodTrigger:hover {
  border-color: rgba(19, 22, 19, 0.2);
  border-width: var(--border-highlight-width);
  box-shadow: none;
  transform: translateY(-1px);
}

.methodAvatar {
  position: relative;
  display: grid;
  width: 48px;
  height: 48px;
  flex: 0 0 auto;
  place-items: center;
  border: 2px solid rgba(255, 255, 255, 0.72);
  border-radius: 15px;
  color: #fff;
  box-shadow: none;
  font-size: 12px;
  font-weight: 850;
  letter-spacing: 0.02em;
}

.methodAvatar img {
  position: absolute;
  inset: 5px;
  width: calc(100% - 10px);
  height: calc(100% - 10px);
  border-radius: 10px;
  object-fit: contain;
}

.methodText {
  display: flex;
  min-width: 0;
  flex: 1;
}

.methodText strong {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.methodText strong {
  font-size: 12px;
  font-weight: 800;
}

.marketBar {
  justify-content: space-between;
  gap: 16px;
  min-height: 28px;
  padding: 0 2px;
}

.marketState {
  min-width: 0;
  gap: 8px;
}

.marketState > div {
  display: flex;
  min-width: 0;
  flex-direction: column;
  gap: 2px;
}

.marketState strong {
  overflow: hidden;
  font-size: 12px;
  font-weight: 800;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.marketState > div > span {
  overflow: hidden;
  color: var(--color-text-faint);
  font-size: 12px;
  font-weight: 650;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.refreshProgress {
  display: inline-flex;
  width: 18px;
  height: 18px;
  flex: 0 0 auto;
}

.refreshProgress svg {
  overflow: visible;
}

.refreshTrack,
.refreshFill {
  fill: none;
  stroke-width: 2;
}

.refreshTrack {
  stroke: #d3d5ce;
}

.refreshFill {
  stroke: var(--color-good);
  stroke-dasharray: 100;
  transform: rotate(-90deg);
  transform-origin: center;
  transition: stroke-dashoffset 0.3s ease;
}

.nextRefresh {
  flex: 0 0 auto;
  color: var(--color-text-soft);
  font-family: var(--font-mono);
  font-size: 12px;
}

.cta {
  display: inline-flex;
  width: 100%;
  height: 66px;
  align-items: center;
  justify-content: center;
  gap: 10px;
  margin-top: 2px;
  border-radius: 19px;
  background: var(--color-primary);
  color: #fff;
  box-shadow: none;
  font-size: 14px;
  font-weight: 800;
  letter-spacing: -0.01em;
  transition: background 0.16s ease, transform 0.16s ease, box-shadow 0.16s ease;
}

.swapActions { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }
.swapActions .guideCta { background: var(--color-panel); color: var(--color-text); border: 1px solid var(--color-border); }
.swapActions .guideCta:hover { background: var(--color-panel-soft); }

.cta .ctaArrow {
  color: var(--color-accent);
  font-size: 20px;
}

.cta:hover:not(:disabled) {
  background: #050605;
  box-shadow: none;
  transform: translateY(-1px);
}

.cta:disabled {
  cursor: not-allowed;
  background: #e8e9e3;
  color: #9c9e96;
  box-shadow: none;
}

.spinner {
  width: 17px;
  height: 17px;
  border: 2px solid color-mix(in srgb, currentColor 24%, transparent);
  border-top-color: currentColor;
  border-radius: 50%;
  animation: spin 0.7s linear infinite;
}

.selectionBox {
  gap: 11px;
  padding: 12px 14px;
  border: 1px solid color-mix(in srgb, var(--color-good) 22%, transparent);
  border-radius: 17px;
  background: color-mix(in srgb, var(--color-good) 8%, transparent);
}

.selectionIcon {
  display: grid;
  width: 34px;
  height: 34px;
  flex: 0 0 auto;
  place-items: center;
  border-radius: 11px;
  background: var(--color-good);
  color: #152016;
  font-size: 13px;
  font-weight: 900;
}

.selectionBox > div:last-child {
  display: grid;
  min-width: 0;
  flex: 1;
  grid-template-columns: 1fr auto;
  gap: 2px 10px;
}

.selectionBox strong,
.selectionBox span {
  font-size: 12px;
  font-weight: 800;
}

.selectionBox small {
  grid-column: 1 / -1;
  color: var(--color-text-faint);
  font-size: 12px;
}

.errorBox {
  padding: 11px 13px;
  border: 1px solid rgba(212, 61, 53, 0.13);
  border-radius: 14px;
  background: rgba(212, 61, 53, 0.06);
  color: var(--color-danger);
  font-size: 12px;
  font-weight: 700;
  line-height: 1.45;
}

.authBackdrop {
  position: fixed;
  inset: 0;
  z-index: 1200;
  display: grid;
  place-items: center;
  padding: 20px;
  background: rgba(15, 17, 14, 0.68);
  backdrop-filter: blur(18px) saturate(120%);
  -webkit-backdrop-filter: blur(18px) saturate(120%);
  animation: fadeIn 0.2s ease;
}

.authModal {
  width: min(100%, 455px);
  animation: authIn 0.35s cubic-bezier(0.22, 1, 0.36, 1);
}

.authBox {
  position: relative;
  display: flex;
  flex-direction: column;
  gap: 16px;
  padding: 30px;
  overflow: hidden;
  border: 1px solid rgba(255, 255, 255, 0.72);
  border-radius: 30px;
  background: rgba(250, 250, 246, 0.97);
  box-shadow: none;
}

.authBox::before {
  position: absolute;
  top: -90px;
  right: -80px;
  width: 220px;
  height: 220px;
  border-radius: 50%;
  background: var(--color-accent);
  content: "";
  filter: blur(4px);
  opacity: 0.55;
}

.authBrand {
  position: relative;
  justify-content: space-between;
  color: var(--color-text-soft);
  font-size: 12px;
  font-weight: 850;
  letter-spacing: 0.14em;
}

.authMark {
  display: grid;
  width: 38px;
  height: 38px;
  place-items: center;
  border-radius: 12px;
  background: var(--color-primary);
  color: var(--color-accent);
  font-size: 12px;
  letter-spacing: -0.03em;
}

.authCopy {
  position: relative;
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 13px 0 4px;
}

.authEyebrow {
  color: var(--color-violet);
  font-size: 12px;
  font-weight: 850;
  letter-spacing: 0.1em;
  text-transform: uppercase;
}

.authCopy strong {
  max-width: 350px;
  font-size: 29px;
  font-weight: 700;
  letter-spacing: -0.055em;
  line-height: 1.08;
}

.authCopy p {
  max-width: 350px;
  color: var(--color-text-soft);
  font-size: 12px;
  line-height: 1.55;
}

.fieldLabel {
  position: relative;
  display: flex;
  flex-direction: column;
  gap: 7px;
  color: var(--color-text-soft);
  font-size: 12px;
  font-weight: 800;
}

.textInput {
  width: 100%;
  height: 53px;
  padding: 0 15px;
  border: 1px solid var(--color-border-strong);
  outline: 0;
  border-radius: 15px;
  background: #fff;
  font-size: 13px;
  font-weight: 650;
  transition: border-color 0.15s ease, box-shadow 0.15s ease;
}

.textInput:focus {
  border-color: var(--color-violet);
  box-shadow: none; outline: var(--focus-ring-width) solid var(--color-focus); outline-offset: 2px;
}

.demoNote {
  gap: 7px;
  color: var(--color-text-faint);
  font-size: 12px;
}

.demoNote span {
  padding: 4px 7px;
  border-radius: var(--radius-pill);
  background: var(--color-accent-soft);
  color: #536d0f;
  font-size: 12px;
  font-weight: 850;
  text-transform: uppercase;
}

.secondaryButton {
  width: 100%;
  height: 56px;
  border-radius: 16px;
  background: var(--color-primary);
  color: #fff;
  box-shadow: none;
  font-size: 13px;
  font-weight: 800;
  transition: background 0.15s ease, transform 0.15s ease;
}

.secondaryButton:hover:not(:disabled) {
  background: #000;
  transform: translateY(-1px);
}

.secondaryButton:disabled {
  cursor: wait;
  opacity: 0.65;
}

.authLegal {
  color: var(--color-text-faint);
  font-size: 12px;
  line-height: 1.5;
  text-align: center;
}

@keyframes spin {
  to { transform: rotate(360deg); }
}

@keyframes scanPulse {
  0%, 100% { opacity: 0.55; transform: scale(0.82); }
  50% { opacity: 1; transform: scale(1.12); }
}

@keyframes heroIn {
  from { opacity: 0; transform: translateY(18px); }
  to { opacity: 1; transform: translateY(0); }
}

@keyframes workspaceIn {
  from { opacity: 0; transform: translateY(25px) scale(0.985); }
  to { opacity: 1; transform: translateY(0) scale(1); }
}

@keyframes popIn {
  from { opacity: 0; transform: translateY(-5px) scale(0.98); }
  to { opacity: 1; transform: translateY(0) scale(1); }
}

@keyframes fadeIn {
  from { opacity: 0; }
  to { opacity: 1; }
}

@keyframes authIn {
  from { opacity: 0; transform: translateY(18px) scale(0.97); }
  to { opacity: 1; transform: translateY(0) scale(1); }
}

@media (max-width: 980px) {
  .shell {
    padding-top: 44px;
  }

  .workspace {
    width: min(610px, 100%);
    grid-template-columns: 1fr;
    gap: 18px;
  }

  .hero {
    margin-bottom: 32px;
  }
}

@media (max-width: 640px) {
  .shell {
    padding: 35px 12px 0;
  }

  .hero h1 {
    font-size: clamp(43px, 14vw, 64px);
  }

  .hero > p {
    font-size: 13px;
  }

  .card {
    padding: 12px;
    border-radius: 25px;
  }

  .moneyPanel {
    min-height: 184px;
    align-items: stretch;
    flex-direction: column;
    padding: 18px;
  }

  .methodTrigger {
    width: 100%;
  }

  .amountInput,
  .amountOutput,
  .amountOutputEmpty {
    font-size: 36px;
  }

  .marketBar {
    gap: 10px;
  }

  .authBox {
    padding: 24px 20px;
    border-radius: 24px;
  }
}

.shell {
  padding-top: 48px;
}

.hero {
  width: min(var(--swap-layout-width), 100%);
  margin: 0 auto 38px;
}

.hero > p {
  max-width: 560px;
  margin: 16px auto 0;
  color: var(--md-sys-color-on-surface-variant);
  font-size: 16px;
  line-height: 1.55;
  text-wrap: pretty;
}

.hero :global(.headline) { color: var(--md-sys-color-on-surface); }
.hero :global(.accentLine) { color: var(--md-sys-color-primary); }
.hero :global(.accentLine::after) { display: none; }

.workspace {
  --workspace-gap: 32px;
  width: min(var(--swap-layout-width), 100%);
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  gap: var(--workspace-gap);
}

@media (min-width: 981px) {
  .workspace:not(.routesCollapsed) {
    grid-template-columns: minmax(0, min(520px, 49%)) minmax(0, 1fr);
  }

  .workspace:not(.routesCollapsed) .amountInput {
    font-size: clamp(28px, calc(3.2vw - (var(--amount-digits) - 10) * 1px), 32px);
  }
}

.card.modalOpen {
  z-index: 5;
}

.converterStack { display: flex; min-width: 0; flex-direction: column; transition: transform .38s cubic-bezier(.22, 1, .36, 1); }
.workspace.routesCollapsed .converterStack { transform: translateX(calc(50% + var(--workspace-gap) / 2)); }
.routesReveal { display: flex; min-width: 0; align-self: start; }
.routesReveal :global(.side) { width: 100%; }
.workspace.activityExpanded .routesReveal { min-height: 690px; align-self: stretch; contain: size; }
.workspace.activityExpanded .routesReveal :global(.side) { height: 100%; }
.workspace.activityExpanded .routesReveal :global(.side .panel) { height: 100%; min-height: 0; }
.workspace.activityExpanded:not(.routesCollapsed) .converterStack { align-self: stretch; }
.panelToggles { position: relative; display: flex; height: 42px; flex: 0 0 auto; align-items: center; justify-content: center; padding: 8px 0 4px; }
.chartToggle, .routesToggle, .mobileRoutesToggle { z-index: 3; display: grid; width: 48px; height: 30px; flex: 0 0 auto; place-items: center; padding: 0; border: 0; background: transparent; box-shadow: none; color: var(--color-text-soft); opacity: 1; cursor: pointer; transition: opacity .2s ease; -webkit-tap-highlight-color: transparent; }
.routesToggle { position: absolute; top: 50%; right: calc(-1 * (var(--workspace-gap) + 20px)); width: var(--workspace-gap); transform: translateY(-50%); }
.mobileRoutesToggle { display: none; }
.chartToggle:hover, .routesToggle:hover, .mobileRoutesToggle:hover { opacity: .85; }
.chartToggle:focus-visible, .routesToggle:focus-visible, .mobileRoutesToggle:focus-visible { outline: var(--focus-ring-width) solid var(--color-focus); outline-offset: 2px; }
.chartToggle span, .routesToggle span, .mobileRoutesToggle span { display: block; font-size: 21px; line-height: 1; -webkit-text-stroke: .55px currentColor; transition: transform .26s ease; }
.chartToggle span, .mobileRoutesToggle span { transform: rotate(90deg); }
.chartToggleOpen span, .mobileRoutesToggleOpen span { transform: rotate(-90deg); }
.routesToggleOpen span { transform: rotate(180deg); }
  .activityReveal, .chartToggle { display: none !important; }
.activityReveal :global(.activityCard) { height: 100%; background: var(--md-sys-color-surface-container-lowest); }
@media (max-width: 980px) { .workspace { --workspace-gap: 22px; gap: 0; } .routesReveal { margin-top: 18px; } .workspace.routesCollapsed .converterStack { transform: none; } .activityReveal { display: none; } .routesToggle, .chartToggle { display: none; } .mobileRoutesToggle { display: grid; } }
@media (prefers-reduced-motion: reduce) { .converterStack, .chartToggle span, .routesToggle span, .mobileRoutesToggle span { transition: none; } }

.card {
  min-height: 0;
  gap: 14px;
  padding: 22px;
  border: 1px solid var(--md-sys-color-outline-variant);
  border-radius: 28px;
  background: var(--md-sys-color-surface-container-lowest);
  color: var(--md-sys-color-on-surface);
  --md-elevation-level: 1;
  box-shadow: none;
  backdrop-filter: none;
  -webkit-backdrop-filter: none;
}

.card::before {
  display: none;
}

.card :global(.referenceRates:empty) { display: none; }

.cardTop {
  min-height: 32px;
  padding: 0;
}

.cardTitle {
  margin: 0;
  color: var(--md-sys-color-on-surface);
  font-size: 22px;
  font-weight: 720;
  letter-spacing: -0.035em;
  line-height: 1.3;
}

.cardActions {
  gap: 6px;
}

.helpButton,
.refreshButton,
.exchangesButton,
.settingsButton {
  display: grid;
  position: relative;
  width: 44px;
  height: 44px;
  place-items: center;
  border: 0;
  border-radius: 50%;
  background: var(--md-sys-color-surface-container-low);
  color: var(--md-sys-color-on-surface-variant);
}

.helpButton {
  font-size: 17px;
  font-weight: 600;
}

.helpButton:hover,
.refreshButton:hover:not(:disabled),
.exchangesButton:hover,
.settingsButton:hover {
  background: var(--md-sys-color-surface-container-high);
  color: var(--md-sys-color-on-surface);
}

.refreshButton img,
.exchangesButton img,
.settingsButton img {
  opacity: 0.62;
}

.moneyPanel {
  display: grid;
  min-height: 0;
  grid-template-columns: minmax(0, 1fr) auto;
  align-items: center;
  gap: 8px 12px;
  min-height: 120px;
  padding: 16px;
  border: 1px solid var(--md-sys-color-outline-variant);
  border-radius: 20px;
  background: var(--md-sys-color-surface-container-low);
  box-shadow: none;
}

.moneyPanel:focus-within {
  border-width: 1px;
  border-color: var(--md-sys-color-primary);
  outline: 1px solid var(--md-sys-color-primary);
  outline-offset: 0;
}

.moneyStack {
  position: relative;
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.moneyPanelTarget {
  background: var(--md-sys-color-surface-container);
}

.moneyPanel::after {
  display: none;
}

.panelCopy {
  grid-column: 1;
  gap: 3px;
  width: 100%;
}

.moneyPanel > .marketMeta {
  grid-column: 1 / -1;
  grid-row: 2;
}

.moneyPanel .usdToggle {
  position: relative;
  min-width: 44px;
  min-height: 44px;
  padding-inline: 10px;
  border-color: var(--md-sys-color-outline-variant);
  background: var(--md-sys-color-surface-container-lowest);
  color: var(--md-sys-color-on-surface-variant);
  font-family: inherit;
  font-size: 12px;
}

.moneyPanel .usdToggleActive {
  border-color: var(--md-sys-color-primary);
  background: var(--md-sys-color-primary-container);
  color: var(--md-sys-color-on-primary-container);
}

.moneyPanel .panelCopy label {
  position: static;
  width: auto;
  height: auto;
  clip: auto;
  color: var(--md-sys-color-on-surface-variant);
  font-size: 13px;
  font-weight: 700;
}

.marketValue {
  /* The slot stays reserved so the USD line can appear without moving the money panels or the swap bridge. */
  min-height: 15px;
  overflow: hidden;
  color: var(--color-text-soft);
  font-size: 12px;
  font-weight: 600;
  line-height: 15px;
  font-variant-numeric: tabular-nums;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.amountInput,
.amountOutput,
.amountOutputEmpty {
  padding-block: 4px;
  color: var(--md-sys-color-on-surface);
  font-family: var(--font-mono);
  font-size: clamp(28px, 3.2vw, 36px);
  font-weight: 500;
  letter-spacing: -0.04em;
}

.amountOutputEmpty { color: var(--md-sys-color-on-surface-variant); }

.moneyStack :global(.bridgeIcon) {
  width: 40px;
  height: 40px;
  border: 2px solid var(--md-sys-color-surface-container-lowest);
  border-radius: 50%;
  background: var(--md-sys-color-primary-container);
  color: var(--md-sys-color-on-primary-container);
}
.moneyStack :global(.bridgeIcon:hover) { background: var(--md-sys-color-surface-container-high); }
.moneyStack :global(.bridgeIcon svg) { transform: rotate(90deg); }
.moneyStack :global(.bridgeIconReversed svg) { transform: rotate(270deg); }

.methodTrigger {
  width: min(190px, 48%);
  min-height: 42px;
  gap: 7px;
  padding: 6px 8px 6px 6px;
  border: 1px solid var(--exchange-asset-border);
  border-radius: 5px;
  background: var(--exchange-asset-bg);
  box-shadow: none;
}

.methodTrigger:hover {
  border-color: #a4af9e;
  border-width: var(--border-highlight-width);
  background: #edf2e8;
  box-shadow: none;
  transform: translateY(-1px);
}

.methodAvatar {
  width: 28px;
  height: 28px;
  border: 0;
  border-radius: 50%;
  box-shadow: none;
  font-size: 12px;
}

.methodAvatar img {
  inset: 4px;
  width: calc(100% - 8px);
  height: calc(100% - 8px);
  border-radius: 50%;
}

.methodText strong {
  font-size: 14px;
}

.methodTextAsset strong {
  font-size: 14px;
  font-weight: 850;
}

.marketBar {
  min-height: 25px;
}

.cta {
  position: relative;
  height: auto;
  min-height: 50px;
  gap: 10px;
  padding: 12px 20px;
  margin-top: 3px;
  border: 0;
  border-radius: 999px;
  background: var(--md-sys-color-primary);
  color: var(--md-sys-color-on-primary);
  font-size: 14px;
  font-weight: 750;
  line-height: 1.5;
  --md-ripple-hover-color: var(--md-sys-color-on-primary);
  --md-ripple-pressed-color: var(--md-sys-color-on-primary);
}

.cta .ctaContent {
  display: inline-flex;
  min-width: 0;
  align-items: center;
  gap: 10px;
}

.cta .ctaArrow { flex: 0 0 auto; color: inherit; font-size: 18px; }

.cta:hover:not(:disabled) {
  background: color-mix(in srgb, var(--md-sys-color-primary) 92%, var(--md-sys-color-on-primary));
  transform: none;
}

.swapActions .guideCta {
  border: 1px solid var(--md-sys-color-outline);
  background: transparent;
  color: var(--md-sys-color-primary);
}

.swapActions .guideCta:hover { background: var(--md-sys-color-surface-container); }

.cta:disabled {
  background: var(--md-sys-color-surface-container);
  color: var(--md-sys-color-on-surface-variant);
}

.moneyPanel {
  overflow: visible;
}

.networkControl {
  position: relative;
  z-index: 6;
  margin-top: 9px;
}

.networkButton {
  display: inline-flex;
  min-height: 25px;
  align-items: center;
  gap: 7px;
  padding: 0;
  border: 0;
  background: transparent;
  color: #536253;
  text-align: left;
}

.networkButton:focus-visible .networkCopy strong,
.networkButton:focus-visible .networkName {
  color: #4d7d0e;
}

.networkDot {
  display: grid;
  width: 18px;
  height: 18px;
  flex: 0 0 auto;
  place-items: center;
  overflow: hidden;
  border-radius: 50%;
  background: var(--color-panel);
}

.networkDot img {
  display: block;
  width: 100%;
  height: 100%;
  object-fit: contain;
}

.networkDot.currencyDot {
  background: #536253;
  color: #fff;
  font-size: 12px;
  font-weight: 800;
}

.networkDot.flagDot {
  background: transparent;
}

.networkDot.flagDot img {
  object-fit: cover;
}

.networkCopy {
  display: flex;
  align-items: center;
  gap: 4px;
  white-space: nowrap;
}

.networkName {
  font-size: 12px;
  font-weight: 600;
  line-height: 1;
}

.networkCopy strong {
  color: #344235;
  font-size: 12px;
  font-weight: 700;
  line-height: 1;
  transition: color 0.15s ease;
}

.networkChevron {
  color: #7b8878;
  flex: 0 0 auto;
}

.methodControls {
  position: relative;
  z-index: 4;
  display: flex;
  min-width: 0;
  max-width: min(100%, 288px);
  grid-column: 2;
  grid-row: 1;
  align-items: center;
  justify-content: flex-end;
  justify-self: end;
  overflow: hidden;
  border: 1px solid var(--md-sys-color-outline-variant);
  border-radius: 999px;
  background: var(--md-sys-color-surface-container-lowest);
  transition: border-color 0.15s ease;
}

.methodControls .methodTrigger {
  width: auto;
  min-width: 0;
  min-height: 44px;
  max-width: none;
  flex: 1 1 auto;
  border: 0;
  border-radius: 0;
  background: transparent;
  box-shadow: none;
}

.methodControls .methodTrigger:hover {
  box-shadow: none;
  transform: none;
}

.methodControls .methodTrigger:focus-visible,
.methodControls .networkButton:focus-visible {
  outline: var(--focus-ring-width) solid var(--color-focus);
  outline-offset: calc(-1 * var(--focus-ring-width));
}

.methodControls .networkControl {
  min-width: 0;
  max-width: 60%;
  margin-top: 0;
  border-left: 1px solid var(--md-sys-color-outline-variant);
}

.methodControls .networkButton {
  max-width: 100%;
  min-height: 44px;
  padding: 6px 11px 6px 8px;
  border: 0;
  border-radius: 0;
  background: transparent;
  color: var(--md-sys-color-on-surface-variant);
}

.methodControls .networkCopy { min-width: 0; }
.methodControls .networkName { overflow: hidden; text-overflow: ellipsis; }

.methodControls .methodTrigger:hover,
.methodControls .networkButton:hover {
  background: var(--md-sys-color-surface-container-high);
}

@media (max-width: 980px) {
  .shell {
    padding-top: 30px;
  }

  .workspace {
    grid-template-columns: minmax(0, 1fr);
  }

  .card,
  .side {
    width: 100%;
  }

  .side {
    order: 2;
  }

  .card {
    min-height: 0;
  }
}

@media (max-width: 640px) {
  .shell {
    padding: 25px var(--page-gutter) 0;
  }

  .hero {
    margin-bottom: 20px;
  }

  .hero h1 {
    font-size: 44px;
  }

  .workspace {
    gap: 0;
    transform: none;
  }

  .routesReveal {
    margin-top: 14px;
  }

  .card {
    padding: 16px;
    border-radius: 24px;
    backdrop-filter: none;
    -webkit-backdrop-filter: none;
  }

  .settingsBackdrop {
    position: fixed;
    inset: 0;
    height: 100dvh;
    z-index: 1100;
    display: grid;
    place-items: end center;
    padding: 0;
    background: #11172255;
    backdrop-filter: none;
    -webkit-backdrop-filter: none;
    touch-action: none;
  }

  .settingsMenu {
    width: 100%;
    max-height: 86dvh;
    box-sizing: border-box;
    padding-bottom: env(safe-area-inset-bottom);
    border-radius: 16px 16px 0 0;
    backdrop-filter: none;
    -webkit-backdrop-filter: none;
    overscroll-behavior: contain;
    transform: translateY(var(--sheet-drag, 0px));
    transition: transform 0.24s ease;
  }

  .settingsToggleGrid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }

  .exchangesMenu {
    width: 100%;
    max-width: none;
  }

  .exchangeModalOptions {
    grid-auto-flow: row;
    grid-template-rows: none;
    grid-auto-columns: auto;
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }

  .settingsMenu.settingsDragging {
    transition: none;
  }

  .settingsModalHeader {
    display: flex;
    min-height: 30px;
    justify-content: center;
  }

  .settingsSheetHandle {
    display: flex;
    width: 100%;
    height: 30px;
    align-items: center;
    justify-content: center;
    margin: 0;
    border-radius: 0;
    background: transparent;
    cursor: grab;
    touch-action: none;
    user-select: none;
  }

  .settingsSheetHandle:active {
    cursor: grabbing;
  }

  .settingsSheetHandle::after {
    width: 36px;
    height: 4px;
    border-radius: var(--radius-pill);
    background: var(--color-border-strong);
    content: "";
  }

  .searchRow { min-height: 56px; padding-left: 14px; }
  .searchBox input { font-size: 16px; }
  .settingsModalContent { max-height: calc(86dvh - 116px); padding-bottom: 18px; }

  .settingsClose {
    display: none;
  }

  .moneyPanel {
    min-height: 0;
    grid-template-columns: minmax(0, 1fr);
    gap: 8px;
    padding: 12px 14px;
  }

  .panelCopy {
    grid-column: 1;
    grid-row: 1;
    flex: none;
    width: 100%;
  }

  .methodTrigger {
    width: 100%;
  }

  .methodControls {
    grid-column: 1;
    grid-row: 2;
    justify-self: stretch;
    width: 100%;
    max-width: none;
  }

  .moneyPanelSource > .methodControls {
    grid-row: 3;
  }

  .methodControls .methodTrigger {
    width: auto;
    flex: 1 1 auto;
  }

  .methodControls .networkButton {
    flex: 0 0 auto;
  }

  .moneyStack :global(.bridgeIcon) { width: 44px; height: 44px; }
}

@keyframes settingsSheetIn {
  from { opacity: 0; transform: translateY(24px); }
  to { opacity: 1; transform: translateY(0); }
}

:global(html[data-theme="dark"]) .settingsMenu {
  border-color: var(--color-border-strong);
  background: var(--color-paper);
}

:global(html[data-theme="dark"]) .authBox {
  border-color: var(--color-border-strong);
  background: rgba(25, 25, 25, 0.98);
}

:global(html[data-theme="dark"]) .intentLabel {
  color: var(--color-text-soft);
}

:global(html[data-theme="dark"]) .networkButton,
:global(html[data-theme="dark"]) .networkCopy strong {
  color: var(--color-text);
}

:global(html[data-theme="dark"]) .networkName {
  color: var(--color-text-soft);
}

:global(html[data-theme="dark"]) .networkChevron {
  color: var(--color-text-faint);
}

:global(html[data-theme="dark"]) .textInput {
  border-color: var(--color-border-strong);
  background: #151515;
}


@media (max-width: 980px), (pointer: coarse) {
  .panelToggles { height: 56px; }
  .flowBridge { height: 44px; margin: 10px 0 4px; }
  .chartToggle, .mobileRoutesToggle { height: 44px; }
  .refreshOptions { grid-template-columns: repeat(3, minmax(44px, 1fr)); gap: 8px; }
  .sourceOptions { gap: 8px; }
  .sourceOption { min-height: 44px; }
  .searchBox input, .textInput { font-size: 16px; }
}
</style>
