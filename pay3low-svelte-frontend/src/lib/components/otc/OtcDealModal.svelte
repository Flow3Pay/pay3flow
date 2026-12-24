<script lang="ts">
  import { onDestroy, onMount, tick } from "svelte";
  import { scrambleText } from "$lib/scramble-on-load";
  import { locale } from "$lib/i18n";
  import { isWalletRejection, walletErrorMessage } from "$lib/wallet-errors";
  import { otcP2pNetwork, recoverNearOtcReference, request, sendAttempt, walletNetwork, type Attempt, type Config, type Session } from "$lib/otc/service";
  import { connectWallet } from "$lib/wallet-session";
  import type { RouteExecution } from "$lib/exchange";
  import { identiconDataUri } from "$lib/otc/identicon";
  import { getAnonymousUserId } from "$lib/anonymous-user";
  import { avatarRevision, loadCurrentAvatar, readOtcSession } from "$lib/avatar-profile";
  import { lockPageScroll } from "$lib/page-scroll-lock";
  import OtcChatModal from "./OtcChatModal.svelte";
  import PaymentMethodPicker from "../PaymentMethodPicker.svelte";
  import type { CryptoNetwork } from "$lib/networks";
  import type { PaymentMethod } from "$lib/payment-methods";
  import {
    otcNetworkAllowed, p2pAction, p2pActive, p2pBothConfirmed, p2pCompatibleSources, p2pDefaultSourceAsset, p2pDirectAssetMatch, p2pKind, p2pLegActive, p2pLegAsset, p2pLegDone,
    p2pFeeStatus, p2pFormatUnits, p2pLegFailed, p2pOpenAttempt, p2pOverdue, p2pPaymentAmount, p2pPaymentNetwork, p2pShortAddress, p2pStatus, p2pTempWalletDeal,
    type P2pDeal, type P2pLeg, type P2pStatus,
  } from "$lib/otc/p2p";

  export let config: Config | null = null;
  export let session: Session | null = null;
  export let locked = false;
  export let onError: (message: string) => void = () => {};
  export let onBusyChange: (value: boolean) => void = () => {};
  export let onActiveCount: (count: number) => void = () => {};
  export let onActiveDeals: (deals: P2pDeal[]) => void = () => {};

  let dialog: HTMLDialogElement | undefined;
  let unlockPageScroll: (() => void) | undefined;
  let chatModal: { openChat(current: P2pDeal, owner: Session): Promise<void>; closeChat(): void } | undefined;
  let chatOpen = false;
  let chatWasOpen = false;
  let unreadChatCount = 0;
  let sourcePickerOpen = false;
  let sourcePickerStage: "currency" | "detail" = "currency";
  let deals: P2pDeal[] = [];
  let selectedId = "";
  let busy = false;
  export let walletDealId = "";
  let error = "";
  let loadedActor = "";
  let configReady = false;
  let revision = 0;
  let autoOpen = true;
  let dismissed = new Set<string>();
  let autoTried = new Set<string>();
  let reportedActive = -1;
  let reportedActiveIds = "";
  type RouteAsset = { asset: string; symbol: "USDT" | "USDC"; network: string; asset_id: string; decimals: number; contract_address: string | null; destination_asset_ids: string[] };
  type DestinationAsset = Omit<RouteAsset, "destination_asset_ids">;
  let sourceAssets: RouteAsset[] = [];
  let destinationAssets: DestinationAsset[] = [];
  let selectedSourceAsset = "";
  /** Payment network the taker chose on the offer card, per deal. */
  const preferredSources: Record<string, string> = {};
  let routePickerOpen = false;
  let assetLoadError = "";
  let copied = "";
  // The deal dialog polls every POLL_MS and spins a status ring while it waits.
  const POLL_MS = 4500;
  // A status change fills the ring first and swaps the copy one beat later, so
  // the new line is noticed instead of appearing mid-refresh.
  const STATUS_SWAP_MS = 1000;
  let statusFill = false;
  let statusShown: { title: string; detail: string } | null = null;
  let statusKey = "";
  let statusTimer: ReturnType<typeof setTimeout> | undefined;
  let statusResetTimer: ReturnType<typeof setTimeout> | undefined;
  // The studio selection is local-first, with the session copy as a fallback
  // for devices that have not opened the avatar studio yet.
  const anonId = (() => { const id = typeof window !== "undefined" ? getAnonymousUserId() : null; return id || ""; })();
  const browserAvatar = anonId ? identiconDataUri(anonId) : "";
  let selfAvatar = "";

  const autoMarker = "pay3flow.otc.p2p.auto.";
  const dismissMarker = "pay3flow.otc.p2p.dismissed.v1.";
  $: say = (en: string, ru: string, hy: string = en) => $locale === "ru" ? ru : $locale === "hy" ? hy : en;
  function markerKey(current: P2pDeal, kind: P2pLeg) {
    return `${autoMarker}${current.id}:${kind}`;
  }
  function autoBlocked(current: P2pDeal, kind: P2pLeg) {
    try { return sessionStorage.getItem(markerKey(current, kind)) === "1"; } catch { return false; }
  }
  function markAuto(current: P2pDeal, kind: P2pLeg, key: string) {
    autoTried.add(key);
    try { sessionStorage.setItem(markerKey(current, kind), "1"); } catch { /* private mode keeps the in-memory guard */ }
  }
  function dismissKey(actor: string) {
    return `${dismissMarker}${encodeURIComponent(actor)}`;
  }
  function loadDismissed(actor: string): Set<string> {
    if (!actor || typeof localStorage === "undefined") return new Set<string>();
    try {
      const saved = JSON.parse(localStorage.getItem(dismissKey(actor)) || "[]");
      const ids = Array.isArray(saved) ? saved.filter((id: unknown) => typeof id === "string") : [];
      return new Set<string>(ids as string[]);
    } catch { return new Set<string>(); }
  }
  function saveDismissed(actor: string) {
    if (!actor || typeof localStorage === "undefined") return;
    try { localStorage.setItem(dismissKey(actor), JSON.stringify([...dismissed])); } catch { /* private mode keeps the in-memory dismissal */ }
  }
  $: deal = deals.find(item => item.id === selectedId) || null;
  $: action = deal ? p2pAction(deal) : null;
  $: actionKind = deal ? p2pKind(deal) : null;
  $: actionAsset = actionKind ? p2pLegAsset(actionKind, deal?.terms.stablecoin) : "";
  $: outputNetwork = deal?.terms.stablecoin_network || "ethereum";
  $: outputAsset = `${deal?.terms.stablecoin || "USDT"}@${outputNetwork}`;
  $: outputAssetId = deal?.terms.stablecoin_asset_id
    || destinationAssets.find(item => item.asset === outputAsset)?.asset_id
    || "";
  $: compatibleSourceAssets = p2pCompatibleSources(sourceAssets, outputAssetId);
  $: sourceNetworks = buildSourceNetworks(compatibleSourceAssets);
  $: sourceMethods = buildSourceMethods(compatibleSourceAssets);
  $: selectedSourceSymbol = selectedSourceAsset.split("@")[0].toUpperCase();
  $: selectedSourceMethod = sourceMethods.find(method => method.currency === selectedSourceSymbol) || null;
  $: selectedSourceNetwork = sourceNetworks.find(network => network.id === (selectedSourceAsset.split("@")[1] || "")) || undefined;
  $: directPaymentAvailable = p2pDirectAssetMatch(selectedSource, outputAsset, outputAssetId, outputNetwork);
  $: choosePaymentNetworkLabel = say("Choose payment network", "Выбрать сеть оплаты", "Ընտրեք վճարման ցանցը");
  $: directPaymentLabel = say("Send directly", "Отправить напрямую", "Ուղարկել ուղիղ");
  $: preparePaymentLabel = deal?.terms.temp_wallet ? directPaymentLabel : choosePaymentNetworkLabel;
  $: selectedSource = sourceAssets.find(item => item.asset === selectedSourceAsset) || null;
  $: intentQuote = deal?.attempts?.find(attempt => attempt.kind === "payment" && !!attempt.instructions.source_asset && attempt.state !== "failed") || null;
  $: actionLabel = action === "retry"
    ? actionKind === "payment" && deal && !p2pOpenAttempt(deal, "payment") ? preparePaymentLabel
      : actionAsset ? say(`Retry ${actionAsset}`, `Повторить ${actionAsset}`, `Կրկնել ${actionAsset}`) : say("Retry", "Повторить", "Կրկնել")
    : action === "send"
      ? actionKind === "payment" && deal && !p2pOpenAttempt(deal, "payment") ? preparePaymentLabel
        : intentQuote ? say("Review quote and send", "Проверить котировку и отправить", "Ստուգել գնանշումը և ուղարկել")
          : actionAsset ? say(`Send ${actionAsset}`, `Отправить ${actionAsset}`, `Ուղարկել ${actionAsset}`) : say("Send", "Отправить", "Ուղարկել")
      : say("Confirm", "Подтвердить", "Հաստատել");
  $: overdue = !!deal && deal.state === "delivery_pending" && p2pOverdue(deal);
  $: statusMessage = (state: P2pStatus): { title: string; detail: string } => {
    const coin = deal?.terms.stablecoin || "USDT";
    const asset = state.leg === "payout" ? "EVER" : coin;
    const chain = state.leg === "payout"
      ? "Everscale"
      : state.leg === "payment" && deal ? p2pPaymentNetwork(deal) : outputNetwork;
    const review = say("Do not send again. Copy the deal ID and contact support.", "Не отправляйте средства повторно. Скопируйте ID сделки и обратитесь в поддержку.", "Կրկին մի ուղարկեք։ Պատճենեք գործարքի ID-ն և դիմեք աջակցությանը։");
    switch (state.key) {
      case "ever_pending": return { title: say("Preparing EVER payout", "Готовим выплату EVER", "Պատրաստում ենք EVER-ի վճարումը"), detail: say("Both deposits are verified. No action is needed.", "Оба депозита подтверждены. От вас ничего не требуется.", "Երկու ավանդներն էլ հաստատված են։ Որևէ գործողություն պետք չէ։") };
      case "ever_submitted": return { title: say("Checking EVER delivery", "Проверяем зачисление EVER", "Ստուգում ենք EVER-ի ստացումը"), detail: say("Waiting for the recipient’s wallet to be credited. Do not send again.", "Ждём зачисления на кошелёк получателя. Не отправляйте EVER повторно.", "Սպասում ենք ստացողի դրամապանակի համալրմանը։ Կրկին մի ուղարկեք։") };
      case "ever_delayed":
      case "ever_underfunded":
      case "ever_failed": return { title: say("EVER payout needs review", "Нужна проверка выплаты EVER", "EVER-ի վճարումը ստուգման կարիք ունի"), detail: review };
      case "intents_quote_retry": return { title: say("Waiting for a NEAR Intents quote", "Ждём котировку NEAR Intents", "Սպասում ենք NEAR Intents-ի գնանշմանը"), detail: say("The route is unavailable. We retry automatically every two minutes.", "Маршрут недоступен. Повторяем запрос каждые две минуты.", "Երթուղին անհասանելի է։ Հարցումը կրկնում ենք երկու րոպեն մեկ։") };
      case "intents_quote_over_budget": return { title: say("NEAR Intents route cost is too high", "Маршрут NEAR Intents слишком дорогой", "NEAR Intents-ի երթուղին չափազանց թանկ է"), detail: say("We check for a better quote every two minutes. Do not send more funds.", "Ищем подходящую котировку каждые две минуты. Не переводите дополнительные средства.", "Երկու րոպեն մեկ նոր գնանշում ենք ստուգում։ Հավելյալ գումար մի ուղարկեք։") };
      case "intents_submitted": return { title: say("Checking the NEAR Intents deposit", "Проверяем депозит NEAR Intents", "Ստուգում ենք NEAR Intents-ի ավանդը"), detail: say("The deposit is signed. Do not send again.", "Депозит подписан. Не отправляйте средства повторно.", "Ավանդը ստորագրված է։ Կրկին մի ուղարկեք։") };
      case "intents_processing": return { title: say("NEAR Intents settlement in progress", "Идёт расчёт через NEAR Intents", "Ընթանում է NEAR Intents-ի հաշվարկը"), detail: say("The deposit was detected. Waiting for delivery. Do not send again.", "Депозит обнаружен. Ждём зачисления. Не отправляйте средства повторно.", "Ավանդը հայտնաբերվել է։ Սպասում ենք փոխանցմանը։ Կրկին մի ուղարկեք։") };
      case "intents_review": return { title: say("NEAR Intents deposit needs review", "Нужна проверка депозита NEAR Intents", "NEAR Intents-ի ավանդը ստուգման կարիք ունի"), detail: review };
      case "intents_refunded": return { title: say("NEAR Intents returned the deposit to the deal wallet", "NEAR Intents вернул депозит на кошелёк сделки", "NEAR Intents-ը վերադարձրել է ավանդը գործարքի դրամապանակին"), detail: review };
      case "gas_delayed": return { title: say("Network fee funding is delayed", "Задержка пополнения для комиссии сети", "Ցանցի վճարի համալրումն ուշանում է"), detail: review };
      case "settlement_review": return { title: say("Settlement needs review", "Нужна проверка расчёта", "Հաշվարկը ստուգման կարիք ունի"), detail: review };
      case "stablecoin_pending": return { title: say(`Finalizing ${coin} payout`, `Завершаем выплату ${coin}`, `Ավարտում ենք ${coin}-ի վճարումը`), detail: say("We are checking settlement. No action is needed.", "Проверяем расчёт. От вас ничего не требуется.", "Ստուգում ենք հաշվարկը։ Որևէ գործողություն պետք չէ։") };
      case "completed": return { title: say("Deal completed", "Сделка завершена", "Գործարքը ավարտված է"), detail: say("Both legs are verified.", "Обе части подтверждены.", "Երկու մասերն էլ հաստատված են։") };
      case "cancelled": return { title: say("Deal cancelled", "Сделка отменена", "Գործարքը չեղարկված է"), detail: say("The deal was cancelled before the transfer.", "Сделка отменена до перевода.", "Գործարքը չեղարկվել է փոխանցումից առաջ։") };
      case "expired": return { title: say("Deal expired", "Сделка истекла", "Գործարքի ժամկետը լրացել է"), detail: say("The deal window closed before the transfer.", "Срок сделки истёк до перевода.", "Գործարքի ժամկետը լրացել է փոխանցումից առաջ։") };
      case "rejected": return { title: say("Deal rejected", "Сделка отклонена", "Գործարքը մերժված է"), detail: say("This deal was not accepted.", "Эта сделка не была принята.", "Այս գործարքը չի ընդունվել։") };
      case "confirm_self": return { title: say("Confirm the deal", "Подтвердите сделку", "Հաստատեք գործարքը"), detail: say("Review the terms and confirm to reserve this deal.", "Проверьте условия и подтвердите, чтобы зарезервировать сделку.", "Ստուգեք պայմանները և հաստատեք՝ գործարքը ամրագրելու համար։") };
      case "confirm_counterparty": return { title: say("Waiting for confirmation", "Ожидаем подтверждения", "Սպասում ենք հաստատմանը"), detail: say("The counterparty has not confirmed the deal yet.", "Контрагент ещё не подтвердил сделку.", "Գործարքի մյուս կողմը դեռ չի հաստատել գործարքը։") };
      case "fee_send": return { title: say("Transfer the service fee", "Переведите комиссию сервиса", "Փոխանցեք ծառայության միջնորդավճարը"), detail: say("The EVER payout starts after the fee is sent.", "Выплата EVER начнётся после отправки комиссии.", "EVER-ի վճարումը կսկսվի միջնորդավճարը ուղարկելուց հետո։") };
      case "fee_prepare": return { title: say("Confirm the fee in your wallet", "Подтвердите комиссию в кошельке", "Հաստատեք միջնորդավճարը դրամապանակում"), detail: say("Sign the service-fee transfer in your wallet.", "Подпишите перевод комиссии в кошельке.", "Ստորագրեք միջնորդավճարի փոխանցումը դրամապանակում։") };
      case "fee_submitted": return { title: say("Service fee sent", "Комиссия отправлена", "Միջնորդավճարն ուղարկված է"), detail: say("Waiting for the first confirmation.", "Ожидаем первого подтверждения.", "Սպասում ենք առաջին հաստատմանը։") };
      case "fee_confirming": return { title: say("Confirming the service fee", "Подтверждаем комиссию", "Հաստատում ենք միջնորդավճարը"), detail: say("The fee transfer was detected; waiting for finality.", "Перевод комиссии обнаружен; ожидаем финализации.", "Միջնորդավճարի փոխանցումը հայտնաբերված է. սպասում ենք վերջնական հաստատմանը։") };
      case "fee_failed": return { title: say("Service fee failed", "Комиссия не отправлена", "Միջնորդավճարը ձախողվեց"), detail: say("Retry the fee transfer from the fee section.", "Повторите перевод комиссии в блоке комиссии.", "Կրկնեք միջնորդավճարի փոխանցումը միջնորդավճարի բաժնից։") };
      case "fee_wait": return { title: say("Waiting for the service fee", "Ожидаем комиссию сервиса", "Սպասում ենք ծառայության միջնորդավճարին"), detail: say("The EVER payout starts after the fee is confirmed.", "Выплата EVER начнётся после подтверждения комиссии.", "EVER-ի վճարումը կսկսվի միջնորդավճարի հաստատումից հետո։") };
    }
    return statusMessageForLeg(state.key, asset, chain);
  };
  $: status = deal ? p2pStatus(deal, session?.actor) : null;
  $: statusView = status ? statusMessage(status) : null;
  $: statusLive = !!status && (status.tone === "waiting" || status.tone === "progress");
  $: showStatus(statusView);

  function showStatus(next: { title: string; detail: string } | null) {
    const key = next ? `${next.title}\u0000${next.detail}` : "";
    if (key === statusKey) return;
    const first = !statusKey;
    statusKey = key;
    if (statusTimer) { clearTimeout(statusTimer); statusTimer = undefined; }
    if (statusResetTimer) { clearTimeout(statusResetTimer); statusResetTimer = undefined; }
    if (!next || first) {
      statusShown = next;
      statusFill = false;
      return;
    }
    statusFill = true;
    statusTimer = setTimeout(() => {
      statusTimer = undefined;
      statusShown = next;
      // Dropping the class is instant, so the ring restarts as a spinning arc.
      statusResetTimer = setTimeout(() => { statusResetTimer = undefined; statusFill = false; }, 60);
    }, STATUS_SWAP_MS);
  }

  /** Re-decodes the copy of a freshly mounted status line, like the rest of the UI. */
  function scramble(node: HTMLElement) {
    let cancel = () => {};
    const frame = window.requestAnimationFrame(() => { cancel = scrambleText(node); });
    return { destroy() { window.cancelAnimationFrame(frame); cancel(); } };
  }
  $: {
    const active = deals.filter(p2pActive);
    if (active.length !== reportedActive) {
      reportedActive = active.length;
      onActiveCount(active.length);
    }
    const ids = active.map(item => item.id).join(",");
    if (ids !== reportedActiveIds) {
      reportedActiveIds = ids;
      onActiveDeals(active);
    }
  }
  $: selfWallet = session?.wallets.find(wallet => wallet.chain === "everscale") || null;
  $: selfEver = deal?.my_ever || selfWallet?.address || "";
  $: counterpartyEver = deal?.counterparty_ever || "";
  $: {
    $avatarRevision;
    const storedWallet = readOtcSession()?.wallets.find(wallet => wallet.chain === "everscale") ?? null;
    selfAvatar = (selfEver ? loadCurrentAvatar(selfEver) : "")
      || (anonId ? loadCurrentAvatar(anonId) : "")
      || deal?.my_avatar
      || selfWallet?.avatar
      || storedWallet?.avatar
      || browserAvatar
      || (selfEver ? identiconDataUri(selfEver) : "");
  }
  $: counterpartyAvatar = deal?.counterparty_avatar || (counterpartyEver ? identiconDataUri(counterpartyEver) : "");
  $: selfSendsUsdt = deal?.my_leg === "payment";
  $: paymentDone = deal ? p2pLegDone(deal, "payment") : false;
  $: payoutDone = deal ? p2pLegDone(deal, "payout") : false;
  $: feeStatus = deal ? p2pFeeStatus(deal) : "not_due";
  $: feeAttempts = deal?.attempts?.filter(attempt => attempt.kind === "fee") || [];
  $: feeAttempt = feeAttempts[feeAttempts.length - 1] || null;
  $: feeAmount = deal?.fee_policy ? p2pFormatUnits(deal.fee_policy.fee_units, deal.fee_policy.precision) : "";
  $: serviceFeeAmount = deal?.fee_policy?.service_fee_units ? p2pFormatUnits(deal.fee_policy.service_fee_units, deal.fee_policy.precision) : feeAmount;
  $: connectionFeeAmount = deal?.fee_policy?.connection_fee_units ? p2pFormatUnits(deal.fee_policy.connection_fee_units, deal.fee_policy.precision) : "";
  $: routeCostAmount = deal?.fee_policy?.route_cost_units ? p2pFormatUnits(deal.fee_policy.route_cost_units, deal.fee_policy.precision) : "";
  $: netAmount = deal?.fee_policy ? p2pFormatUnits(deal.fee_policy.net_units, deal.fee_policy.precision) : deal?.terms.usdt_amount || "";
  $: tempWalletDeal = !!deal && p2pTempWalletDeal(deal);
  $: isFeePayer = !!deal && deal.terms.fee_payer_actor === session?.actor;
  $: canPrepareFee = isFeePayer && feeStatus === "accrued" && !tempWalletDeal;
  $: flowActive = deal ? p2pLegActive(deal, "payment") || p2pLegActive(deal, "payout") : false;
  $: canCancel = !!deal && deal.state === "payment_pending";


  $: {
    const actor = session?.actor || "";
    if (actor !== loadedActor) {
      loadedActor = actor;
      deals = [];
      selectedId = "";
      autoOpen = true;
      dismissed = loadDismissed(actor);
      autoTried.clear();
      configReady = false;
      routePickerOpen = false;
      selectedSourceAsset = "";
      error = "";
      if (dialog?.open) dialog.close();
      chatModal?.closeChat();
    }
    if (config?.p2p_available && session) {
      if (!configReady) { configReady = true; void refresh(); }
    } else {
      configReady = false;
    }
  }

  const sourceNetworkNames: Record<string, string> = {
    ethereum: "Ethereum",
    polygon: "Polygon",
    avalanche: "Avalanche",
    arbitrum: "Arbitrum",
    optimism: "Optimism",
    base: "Base",
    bsc: "BNB Chain",
    solana: "Solana",
    near: "NEAR",
    ton: "TON",
  };
  function networkIconSrc(network: string): string {
    const id = network.toLowerCase();
    if (id === "ethereum") return "/icons/assets/eth.png";
    if (id === "solana") return "/icons/assets/sol.webp";
    if (id === "near") return "/icons/assets/near.webp";
    if (id === "ton") return "/icons/assets/ton.png";
    return `/icons/assets/${id}.png`;
  }
  function sourceNetworkName(network: string): string {
    return sourceNetworkNames[network.toLowerCase()] || network.charAt(0).toUpperCase() + network.slice(1);
  }
  function buildSourceNetworks(sources: typeof compatibleSourceAssets): CryptoNetwork[] {
    const byNetwork = new Map<string, Set<string>>();
    for (const source of sources) {
      const network = source.network.toLowerCase();
      if (!byNetwork.has(network)) byNetwork.set(network, new Set());
      byNetwork.get(network)!.add(source.symbol.toUpperCase());
    }
    return [...byNetwork.entries()].map(([id, currencies]) => ({
      id,
      name: sourceNetworkName(id),
      currencies: [...currencies],
    }));
  }
  function buildSourceMethods(sources: typeof compatibleSourceAssets): PaymentMethod[] {
    const symbols = [...new Set(sources.map(source => source.symbol.toUpperCase()))];
    return symbols.map(symbol => ({
      id: symbol,
      name: symbol,
      country: "",
      currency: symbol,
      role: "sender" as const,
      kind: "wallet" as const,
      color: "#2775ca",
      initials: symbol.slice(0, 2),
      p2pQuery: symbol,
      iconUrl: `/icons/assets/${symbol.toLowerCase()}.png`,
    }));
  }
  function openSourcePicker(stage: "currency" | "detail") {
    sourcePickerStage = stage;
    sourcePickerOpen = true;
  }
  function selectSourceAsset(method: PaymentMethod, network?: CryptoNetwork) {
    if (network) selectedSourceAsset = `${method.currency.toUpperCase()}@${network.id}`;
    else selectedSourceAsset = selectedSourceAsset;
    sourcePickerOpen = false;
  }

  function playChatSound() {
    try {
      const audio = new Audio("/sounds/chat-notification.mp3");
      void audio.play();
    } catch {
      // Ignore autoplay restrictions.
    }
  }

  function playChatOpenSound() {
    try {
      const audio = new Audio("/sounds/chat-open-notification.mp3");
      void audio.play();
    } catch {
      // Ignore autoplay restrictions.
    }
  }

  function handleIncomingChatMessage() {
    if (chatOpen) {
      unreadChatCount = 0;
      playChatOpenSound();
      return;
    }
    unreadChatCount += 1;
    playChatSound();
  }

  function toggleChat() {
    if (!deal || !session) return;
    if (chatOpen) {
      chatModal?.closeChat();
      return;
    }
    unreadChatCount = 0;
    chatOpen = true;
    void chatModal?.openChat(deal, session);
  }

  onMount(() => {
    void request<{ assets: RouteAsset[]; destination_assets: DestinationAsset[] }>("/p2p/assets")
      .then(result => {
        sourceAssets = (result.assets || []).filter(asset => otcNetworkAllowed(asset.network));
        destinationAssets = (result.destination_assets || []).filter(asset => otcNetworkAllowed(asset.network));
        if (routePickerOpen && deal && !selectedSourceAsset) selectedSourceAsset = defaultSourceAsset(deal);
      })
      .catch(() => { assetLoadError = say("Payment networks are temporarily unavailable.", "Сети оплаты временно недоступны.", "Վճարային ցանցերը ժամանակավորապես անհասանելի են։"); });
    const timer = setInterval(() => { if (!busy && !locked) void refresh(); }, POLL_MS);
    return () => { clearInterval(timer); };
  });

  onDestroy(() => {
    if (statusTimer) clearTimeout(statusTimer);
    if (statusResetTimer) clearTimeout(statusResetTimer);
  });

  async function present() {
    await tick();
    if (dialog && !dialog.open && !walletDealId) {
      unlockPageScroll?.();
      unlockPageScroll = lockPageScroll();
      dialog.showModal();
      if (chatWasOpen && deal && session) {
        chatWasOpen = false;
        chatOpen = true;
        void chatModal?.openChat(deal, session);
      }
    }
  }

  async function withWalletInteraction<T>(work: () => Promise<T>): Promise<T> {
    const activeDialog = dialog;
    if (!activeDialog?.open) return work();
    const activeDealId = selectedId;
    const activeToken = session?.token;
    // Wallet SDKs can mount their own prompts beside the native deal dialog.
    // Keep the order visible outside the top layer while the SDK is active.
    walletDealId = activeDealId;
    activeDialog.close();
    activeDialog.show();
    try {
      return await work();
    } finally {
      walletDealId = "";
      if (activeDialog.open && activeDialog.isConnected && dialog === activeDialog && selectedId === activeDealId && session?.token === activeToken) {
        activeDialog.close();
        await present();
      }
    }
  }

  function dismiss() {
    chatWasOpen = chatOpen;
    chatModal?.closeChat();
    if (selectedId) {
      dismissed.add(selectedId);
      saveDismissed(session?.actor || "");
    }
    autoOpen = false;
    if (dialog?.open) dialog.close();
    unlockPageScroll?.();
    unlockPageScroll = undefined;
    selectedId = "";
    error = "";
    copied = "";
  }

  async function copyText(value: string, key: string) {
    try {
      await navigator.clipboard.writeText(value);
      copied = key;
      setTimeout(() => { if (copied === key) copied = ""; }, 2000);
    } catch { copied = ""; }
  }

  // The bottom "Close" ends the deal itself, not just the dialog. A deal that
  // has not handed off its stablecoin transfer is cancelled on the server; a
  // deal already in delivery only closes the window so its funds stay tracked.
  async function closeDeal() {
    const current = deal;
    const token = session?.token;
    if (current && token && current.state === "payment_pending" && !p2pOpenAttempt(current, "payment")) {
      await run(async () => {
        applyDeal(await request<P2pDeal>(`/p2p/trades/${current.id}/cancel`, token, {}), current);
        dismiss();
      });
      return;
    }
    dismiss();
  }

  async function cancelDeal() {
    const current = deal;
    const token = session?.token;
    if (!current || !token) return;
    await run(async () => {
      applyDeal(await request<P2pDeal>(`/p2p/trades/${current.id}/cancel`, token, {}), current);
      dismiss();
    });
  }

  /** Leg messages keyed by suffix: send, prepare, submitted, confirming, … */
  function statusMessageForLeg(key: string, asset: string, chain: string): { title: string; detail: string } {
    const phase = key.slice(key.indexOf("_") + 1);
    switch (phase) {
      case "send": return { title: say(`Send ${asset}`, `Отправьте ${asset}`, `Ուղարկեք ${asset}`), detail: say("Prepare the transfer to continue the deal.", "Подготовьте перевод, чтобы продолжить сделку.", "Պատրաստեք փոխանցումը՝ գործարքը շարունակելու համար։") };
      case "prepare": return { title: say("Confirm in your wallet", "Подтвердите в кошельке", "Հաստատեք ձեր դրամապանակում"), detail: say(`Sign the ${asset} transfer in your wallet.`, `Подпишите перевод ${asset} в кошельке.`, `Ստորագրեք ${asset}-ի փոխանցումը ձեր դրամապանակում։`) };
      case "submitted": return { title: say(`${asset} transfer sent`, `Перевод ${asset} отправлен`, `${asset}-ի փոխանցումն ուղարկվեց`), detail: say(`Waiting for the first confirmation on ${chain}.`, `Ожидаем первого подтверждения в сети ${chain}.`, `Սպասում ենք առաջին հաստատմանը ${chain} ցանցում։`) };
      case "confirming": return { title: say(`Confirming ${asset} on-chain`, `Подтверждаем ${asset} в блокчейне`, `Հաստատում ենք ${asset}-ը բլոկչեյնում`), detail: say(`The transfer was detected; the funds are at the recipient, waiting for finality on ${chain}.`, `Перевод обнаружен; средства уже у получателя, ожидаем финализации в сети ${chain}.`, `Փոխանցումը հայտնաբերված է. միջոցներն արդեն ստացողի մոտ են, սպասում ենք ${chain} ցանցի վերջնական հաստատմանը։`) };
      case "checking": return { title: say(`Checking ${asset} on ${chain}`, `Проверяем ${asset} в сети ${chain}`, `Ստուգում ենք ${asset}-ը ${chain} ցանցում`), detail: say("The transfer is not matched to a block yet; the service keeps checking.", "Перевод пока не найден в блоке; сервис продолжает проверку.", "Փոխանցումը դեռ չի համընկնում բլոկի հետ. ծառայությունը շարունակում է ստուգումը։") };
      case "failed": return { title: say(`${asset} transfer failed`, `Перевод ${asset} не выполнен`, `${asset}-ի փոխանցումը ձախողվեց`), detail: say("The transfer could not be verified. Retry it from your wallet.", "Не удалось подтвердить перевод. Повторите его из кошелька.", "Չհաջողվեց հաստատել փոխանցումը։ Կրկնեք այն ձեր դրամապանակից։") };
      case "wait": return { title: say(`Waiting for ${asset}`, `Ожидаем ${asset}`, `Սպասում ենք ${asset}-ի`), detail: say("The counterparty has not sent the transfer yet.", "Контрагент ещё не отправил перевод.", "Գործարքի մյուս կողմը դեռ չի ուղարկել փոխանցումը։") };
      case "preparing": return { title: say("Counterparty is preparing the transfer", "Контрагент готовит перевод", "Մյուս կողմը պատրաստում է փոխանցումը"), detail: say("The transfer is being signed in the counterparty's wallet.", "Перевод подписывается в кошельке контрагента.", "Փոխանցումը ստորագրվում է մյուս կողմի դրամապանակում։") };
      case "broadcast": return { title: say(`Counterparty sent ${asset}`, `Контрагент отправил ${asset}`, `Մյուս կողմն ուղարկել է ${asset}`), detail: say(`Waiting for the first confirmation on ${chain}.`, `Ожидаем первого подтверждения в сети ${chain}.`, `Սպասում ենք առաջին հաստատմանը ${chain} ցանցում։`) };
      case "finalizing": return { title: say(`Confirming ${asset} on-chain`, `Подтверждаем ${asset} в блокчейне`, `Հաստատում ենք ${asset}-ը բլոկչեյնում`), detail: say(`The counterparty's transfer was detected; the funds are at the recipient, waiting for finality on ${chain}.`, `Перевод контрагента обнаружен; средства уже у получателя, ожидаем финализации в сети ${chain}.`, `Մյուս կողմի փոխանցումը հայտնաբերված է. միջոցներն արդեն ստացողի մոտ են, սպասում ենք ${chain} ցանցի վերջնական հաստատմանը։`) };
      case "failed_other": return { title: say("Counterparty transfer failed", "Перевод контрагента не выполнен", "Մյուս կողմի փոխանցումը ձախողվեց"), detail: say("The counterparty needs to retry the transfer.", "Контрагенту нужно повторить перевод.", "Մյուս կողմը պետք է կրկնի փոխանցումը։") };
      case "delivered": return { title: say("Deal complete", "Сделка выполнена", "Գործարքը կատարված է"), detail: say("Both legs are verified.", "Обе части подтверждены.", "Երկու մասերն էլ հաստատված են։") };
      case "forwarding": return { title: say("Processing payout", "Выплата в процессе", "Վճարումն ընթացքի մեջ է"), detail: say("The temporary wallet is forwarding the payout.", "Временный кошелёк пересылает выплату.", "Ժամանակավոր դրամապանակը փոխանցում է վճարումը։") };
      default: return { title: say("Deal in progress", "Сделка в процессе", "Գործարքն ընթացքի մեջ է"), detail: "" };
    }
  }

  function explain(reason: unknown) {
    const message = walletErrorMessage(reason, "");
    if (isWalletRejection(reason, message)) {
      return say("You declined the transfer in your wallet.", "Вы отклонили перевод в кошельке.", "Դուք մերժեցիք փոխանցումը ձեր դրամապանակում։");
    }
    return message || say("Request failed", "Запрос не выполнен", "Հարցումը ձախողվեց");
  }

  function applyDeal(updated: P2pDeal, previous?: P2pDeal | null) {
    const attempts = updated.attempts ?? previous?.attempts ?? [];
    const next = { ...updated, attempts };
    deals = deals.some(item => item.id === updated.id)
      ? deals.map(item => item.id === updated.id ? next : item)
      : [...deals, next];
  }

  function sortNewest(items: P2pDeal[]) {
    return [...items].sort((a, b) => Date.parse(b.created_at || "") - Date.parse(a.created_at || ""));
  }

  function defaultSourceAsset(current: P2pDeal) {
    return p2pDefaultSourceAsset(current, sourceAssets, destinationAssets, preferredSources[current.id]);
  }

  $: if (routePickerOpen && deal && compatibleSourceAssets.length
    && !compatibleSourceAssets.some(item => item.asset === selectedSourceAsset)) {
    selectedSourceAsset = defaultSourceAsset(deal);
  }

  export async function refresh() {
    if (!config?.p2p_available || !session || busy) return;
    const owner = session;
    const current = ++revision;
    try {
      let page = await request<{ deals: P2pDeal[] }>("/p2p/trades", owner.token);
      if (revision !== current || session?.token !== owner.token) return;
      if (await recoverNearOtcReference(owner.token, (page.deals || []).flatMap(item => item.attempts || []))) {
        page = await request<{ deals: P2pDeal[] }>("/p2p/trades", owner.token);
      }
      if (revision !== current || session?.token !== owner.token) return;
      deals = page.deals || [];
      const active = deals.filter(p2pActive);
      if (selectedId && !active.some(item => item.id === selectedId)) {
        if (dialog?.open) dialog.close();
        chatModal?.closeChat();
        selectedId = "";
        autoOpen = false;
      }
      if (!selectedId && autoOpen) {
        const candidate = sortNewest(active.filter(item => !item.terms.background && !dismissed.has(item.id)))[0];
        if (candidate) {
          selectedId = candidate.id;
          await present();
        }
      }
      const live = deals.find(item => item.id === selectedId);
      if (live) await maybeSettle(live);
    } catch (reason) {
      if (revision !== current) return;
      const message = walletErrorMessage(reason, "");
      if (message && !/fetch|network|failed to fetch/i.test(message)) {
        error = explain(reason);
        onError(error);
      }
    }
  }

  /** A deal just booked by this window must open even when the list refresh races or fails. */
  async function loadDeal(id: string) {
    if (!session) return;
    try {
      const result = await request<{ deal: P2pDeal; attempts?: Attempt[] }>(`/p2p/trades/${id}`, session.token);
      if (result?.deal) applyDeal({ ...result.deal, attempts: result.deal.attempts ?? result.attempts ?? [] });
    } catch (reason) {
      error = explain(reason);
      onError(error);
    }
  }

  export async function openDeal(id: string, paymentSource?: string) {
    if (walletDealId) {
      if (id === walletDealId && dialog && !dialog.open && deals.some(item => item.id === id)) {
        dismissed.delete(id);
        saveDismissed(session?.actor || "");
        selectedId = id;
        await tick();
        if (walletDealId === id && !dialog.open) {
          unlockPageScroll = lockPageScroll();
          dialog.show();
        }
      }
      return;
    }
    if (paymentSource) preferredSources[id] = paymentSource;
    dismissed.delete(id);
    saveDismissed(session?.actor || "");
    autoOpen = true;
    if (!deals.some(item => item.id === id)) await refresh();
    if (!deals.some(item => item.id === id)) await loadDeal(id);
    if (!deals.some(item => item.id === id)) return;
    selectedId = id;
    error = "";
    await present();
  }

  export async function openActive() {
    if (walletDealId || !session || !config?.p2p_available) return;
    autoOpen = true;
    await refresh();
    const active = deals.filter(p2pActive);
    // Prefer a deal where this viewer still has to sign something.
    const next = sortNewest(active).find(item => p2pKind(item)) || sortNewest(active)[0];
    if (!next) return;
    dismissed.delete(next.id);
    saveDismissed(session?.actor || "");
    selectedId = next.id;
    error = "";
    await present();
  }

  async function run(work: () => Promise<void>) {
    if (busy || locked || !session) return;
    busy = true;
    onBusyChange(true);
    error = "";
    try {
      await work();
    } catch (reason) {
      error = explain(reason);
      onError(error);
    } finally {
      busy = false;
      onBusyChange(false);
      await refresh();
    }
  }

  function settleKey(current: P2pDeal, kind: P2pLeg) {
    return `${current.id}:${kind}:${current.state}:${p2pOpenAttempt(current, kind)?.id || "new"}`;
  }

  function paymentNetwork(current: P2pDeal): string {
    const terms = current.terms;
    return terms.temp_wallet?.chain
      || (terms.temp_wallet ? terms.payer_network : null)
      || terms.stablecoin_network
      || "ethereum";
  }

  async function paymentSourceAddress(current: P2pDeal): Promise<string | undefined> {
    const network = paymentNetwork(current);
    if (network !== "near" && network !== "solana" && network !== "ton") return;
    const connected = await withWalletInteraction(() => connectWallet(walletNetwork(network, otcP2pNetwork())));
    return connected.address;
  }

  async function prepareLeg(current: P2pDeal, kind: P2pLeg, token: string): Promise<Attempt> {
    const storageKey = kind === "payment" ? `pay3flow.otc.direct-key.${current.id}` : null;
    const key = (storageKey && sessionStorage.getItem(storageKey)) || crypto.randomUUID();
    if (storageKey) sessionStorage.setItem(storageKey, key);
    const prepared = await request<P2pDeal & { attempt: Attempt }>(
      `/p2p/trades/${current.id}/prepare`,
      token,
      { kind, source_address: kind === "payment" ? await paymentSourceAddress(current) : undefined },
      key,
    );
    if (storageKey) sessionStorage.removeItem(storageKey);
    const attempt = { ...prepared.attempt, kind };
    applyDeal(prepared, {
      ...current,
      attempts: [...(current.attempts || []), attempt],
    });
    return attempt;
  }

  async function sendLeg(current: P2pDeal, kind: P2pLeg) {
    if (!session) return;
    const token = session.token;
    const attempt = p2pOpenAttempt(current, kind) ?? await prepareLeg(current, kind, token);
    if (attempt.state !== "prepared") return;
    // A previous wallet signature may have produced a reference whose POST was
    // lost. Reuse it instead of asking the wallet to sign a second transfer.
    const original = sessionStorage.getItem(`pay3flow.otc.reference.${attempt.id}`);
    if (original) {
      await request(attempt.instructions.submit_path || `/attempts/${attempt.id}/reference`, token, { reference: original });
      return;
    }
    await withWalletInteraction(() => sendAttempt(token, attempt));
  }

  async function prepareFee() {
    const current = deal;
    const owner = session;
    if (!current || !owner) return;
    await run(async () => {
      // The backend decides how the fee travels: it sends plain USDT on the
      // payer's own network whenever that is possible and only bridges the fee
      // when the payer did not send USDT (a bridge cannot carry a 3% fee on a
      // small deal).
      const storageKey = `pay3flow.otc.fee-key.${current.id}`;
      const key = sessionStorage.getItem(storageKey) || crypto.randomUUID();
      sessionStorage.setItem(storageKey, key);
      const prepared = await request<P2pDeal & { attempt: Attempt }>(
        `/p2p/trades/${current.id}/prepare`,
        owner.token,
        { kind: "fee" },
        key,
      );
      sessionStorage.removeItem(storageKey);
      const feeTransfer = { ...prepared.attempt, kind: "fee" };
      applyDeal(prepared, {
        ...current,
        attempts: [
          ...(current.attempts || []).filter(attempt => attempt.kind !== "fee" || attempt.state === "failed"),
          feeTransfer,
        ],
      });
    });
  }

  async function sendFee() {
    const current = deal;
    const owner = session;
    const attempt = feeAttempt;
    if (!current || !owner || !attempt || attempt.state !== "prepared") return;
    await run(async () => {
      const original = sessionStorage.getItem(`pay3flow.otc.reference.${attempt.id}`);
      if (original) {
        await request(attempt.instructions.submit_path || `/attempts/${attempt.id}/reference`, owner.token, { reference: original });
      } else {
        await withWalletInteraction(() => sendAttempt(owner.token, attempt));
      }
    });
  }

  async function confirmDeal() {
    const current = deal;
    if (!current) return;
    await run(async () => {
      const confirmed = await request<P2pDeal>(`/p2p/trades/${current.id}/confirm`, session!.token, {});
      const merged = {
        ...confirmed,
        attempts: confirmed.attempts ?? current.attempts ?? [],
      };
      applyDeal(merged, current);
      if (!p2pBothConfirmed(merged)) return;
      const kind = p2pKind(merged);
      const next = p2pAction(merged);
      if (kind && (next === "send" || next === "retry")) {
        if (kind === "payment" && !p2pOpenAttempt(merged, kind)) {
          if (!merged.terms.temp_wallet) {
            routePickerOpen = true;
            selectedSourceAsset = defaultSourceAsset(merged);
          }
          return;
        }
        markAuto(merged, kind, settleKey(merged, kind));
        await sendLeg(merged, kind);
      }
    });
  }

  function settleDeal() {
    const current = deal;
    if (!current) return;
    const kind = p2pKind(current);
    if (!kind) return;
    if (kind === "payment" && !current.terms.temp_wallet && !p2pOpenAttempt(current, kind)) {
      routePickerOpen = true;
      selectedSourceAsset = defaultSourceAsset(current);
      return;
    }
    markAuto(current, kind, settleKey(current, kind));
    return run(async () => { await sendLeg(current, kind); });
  }

  async function maybeSettle(current: P2pDeal) {
    if (selectedId !== current.id || !dialog?.open || busy || locked) return;
    if (!p2pBothConfirmed(current)) return;
    const kind = p2pKind(current);
    const next = p2pAction(current);
    if (!kind || next !== "send") return;
    const open = p2pOpenAttempt(current, kind);
    if (kind === "payment" && !open) return;
    if (open && (open.state === "submitted" || open.state === "confirming")) return;
    const key = settleKey(current, kind);
    if (autoTried.has(key) || autoBlocked(current, kind)) return;
    markAuto(current, kind, key);
    await run(async () => { await sendLeg(current, kind); });
  }

  function act() {
    if (action === "confirm") void confirmDeal();
    else if (action) void settleDeal();
  }

  async function preparePayment() {
    const current = deal;
    const owner = session;
    const source = selectedSource;
    if (!current || !owner) return;
    await run(async () => {
      if (directPaymentAvailable) {
        await prepareLeg(current, "payment", owner.token);
        routePickerOpen = false;
        return;
      }
      if (!source) return;
      const connected = await withWalletInteraction(() => connectWallet(walletNetwork(source.network, otcP2pNetwork())));
      const storageKey = `pay3flow.otc.quote-key.${current.id}`;
      const quoteKey = sessionStorage.getItem(storageKey) || crypto.randomUUID();
      sessionStorage.setItem(storageKey, quoteKey);
      const prepared = await request<P2pDeal & { attempt: Attempt }>(
        `/p2p/trades/${current.id}/prepare`,
        owner.token,
        {
          kind: "near-intents",
          source_asset: source.asset,
          source_asset_id: source.asset_id,
          source_address: connected.address,
          slippage_bps: 100,
        },
        quoteKey,
      );
      sessionStorage.removeItem(storageKey);
      const paymentAttempt = { ...prepared.attempt, kind: "payment" };
      applyDeal(prepared, {
        ...current,
        attempts: [...(current.attempts || []), paymentAttempt],
      });
      routePickerOpen = false;
    });
  }
</script>

<dialog
  bind:this={dialog}
  class="dealDialog"
  class:chatOpen
  aria-label={say("P2P deal", "Сделка P2P", "P2P գործարք")}
  data-testid="otc-p2p-modal"
  on:cancel|preventDefault={dismiss}
  on:click={(event) => { if (event.target === dialog) dismiss(); }}
>
  {#if deal}
    <div class="modalPanels">
    <section class="dealPanel" aria-label={say("Deal details", "Детали сделки", "Գործարքի մանրամասներ")}>
    <div class="dealHead">
      <h2 class="dealTitle">{say("Order request", "Заявка на сделку", "Գործարքի հայտ")}</h2>
      <div class="dealActions">
      {#if session}
        <button type="button" class="chatButton" aria-label={chatOpen ? say("Close deal chat", "Закрыть чат сделки", "Փակել գործարքի չաթը") : say("Open deal chat", "Открыть чат сделки", "Բացել գործարքի չաթը")} on:click={toggleChat} data-testid="otc-p2p-open-chat">
          <svg width="17" height="17" viewBox="0 0 20 20" fill="none" aria-hidden="true"><path d="M4 4.5h12a1.5 1.5 0 0 1 1.5 1.5v7a1.5 1.5 0 0 1-1.5 1.5H9l-4.5 2v-2H4A1.5 1.5 0 0 1 2.5 13V6A1.5 1.5 0 0 1 4 4.5Z" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/><path d="M6 8h8M6 11h5" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>
          {#if unreadChatCount > 0}
            <span class="chatBadge" aria-label={say(`${unreadChatCount} unread messages`, `${unreadChatCount} непрочитанных сообщений`, `${unreadChatCount} չկարդացված հաղորդագրություն`)}>{unreadChatCount > 9 ? "9+" : unreadChatCount}</span>
          {/if}
        </button>
      {/if}
      <button type="button" class="closeButton" aria-label={say("Close window", "Закрыть окно", "Փակել պատուհանը")} on:click={dismiss}>
        <svg width="18" height="18" viewBox="0 0 20 20" fill="none" aria-hidden="true"><path d="m5 5 10 10M15 5 5 15" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/></svg>
      </button>
      </div>
    </div>

    <div class="dealMeta" data-testid="otc-p2p-deal-id">
      {#if deal.expires_at && p2pActive(deal)}
        <p class="dealDeadline" data-testid="otc-p2p-deadline">
          {say("Open for 24 hours, closes", "Открыта 24 часа, закроется", "Բաց է 24 ժամ, կփակվի")} {new Date(deal.expires_at).toLocaleString($locale === "ru" ? "ru-RU" : "en-US", { hour12: false })}
        </p>
      {/if}
      <span class="dealIdLabel">{say("Deal ID", "ID сделки", "Գործարքի ID")}</span>
      <button type="button" class="copyButton" title={deal.id} aria-label={say("Copy deal ID", "Копировать ID сделки", "Պատճենել գործարքի ID-ն")} on:click={() => void copyText(deal.id, "id")}>
        {#if copied === "id"}<span>{say("Copied", "Скопировано", "Պատճենվեց")}</span>{:else}<svg width="16" height="16" viewBox="0 0 20 20" fill="none" aria-hidden="true"><rect x="7" y="7" width="9" height="10" rx="1.5" stroke="currentColor" stroke-width="1.5"/><path d="M12 7V4.5A1.5 1.5 0 0 0 10.5 3h-6A1.5 1.5 0 0 0 3 4.5v8A1.5 1.5 0 0 0 4.5 14H7" stroke="currentColor" stroke-width="1.5"/></svg>{/if}
      </button>
    </div>

    <div class="people">
      <div class="person self">
        <span class="avatarFrame">
          <img src={selfSendsUsdt ? selfAvatar : counterpartyAvatar} alt="" data-testid="otc-p2p-avatar-self" />
          {#if selfSendsUsdt ? deal.my_confirmed : deal.counterparty_confirmed}
            <span class="confirmed" aria-hidden="true"><svg width="11" height="11" viewBox="0 0 20 20" fill="none"><path d="m5 10 3.2 3.2L15 6.5" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"/></svg></span>
          {/if}
        </span>
        <span class="personLabel" title={selfSendsUsdt ? selfEver : counterpartyEver}>{selfSendsUsdt ? say("You", "Вы", "Դուք") : p2pShortAddress(counterpartyEver)}</span>
      </div>
      <div class="person other" class:pending={selfSendsUsdt ? !deal.counterparty_confirmed : !deal.my_confirmed}>
        <span class="avatarFrame">
          <img src={selfSendsUsdt ? counterpartyAvatar : selfAvatar} alt="" data-testid="otc-p2p-avatar-counterparty" />
          {#if selfSendsUsdt ? deal.counterparty_confirmed : deal.my_confirmed}
            <span class="confirmed" aria-hidden="true"><svg width="11" height="11" viewBox="0 0 20 20" fill="none"><path d="m5 10 3.2 3.2L15 6.5" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"/></svg></span>
          {/if}
        </span>
        <span class="personLabel" title={selfSendsUsdt ? counterpartyEver : selfEver}>{selfSendsUsdt ? p2pShortAddress(counterpartyEver) : say("You", "Вы", "Դուք")}</span>
      </div>
    </div>

    <div class="flow" class:active={flowActive} class:done={paymentDone && payoutDone}>
      <span class="token usdt" class:done={paymentDone} class:active={p2pLegActive(deal, "payment")} class:failed={p2pLegFailed(deal, "payment")}>
        <img src={deal.terms.stablecoin === "USDC" ? "/icons/assets/usdc.png" : "/icons/assets/usdt.png"} alt="" width="24" height="24" />
        <b>{p2pPaymentAmount(deal)}</b>
      </span>
      <span class="rail" aria-hidden="true"><img src="/icons/assets/p2p-flow-icon.png" alt="" width="32" height="32" /></span>
      <span class="token ever" class:done={payoutDone} class:active={p2pLegActive(deal, "payout")} class:failed={p2pLegFailed(deal, "payout")}>
        <img src="/icons/assets/ever.svg" alt="" width="24" height="24" />
        <b>{deal.terms.ever_amount}</b>
      </span>
    </div>
    <div class="destination" data-testid="otc-stablecoin-destination">
      <span>{say(`${deal.terms.stablecoin || "USDT"} recipient, ${outputNetwork}`, `Получатель ${deal.terms.stablecoin || "USDT"}, ${outputNetwork}`, `${deal.terms.stablecoin || "USDT"} ստացող, ${outputNetwork}`)}</span>
      <div class="destinationRow">
        <span class="destinationIcons" aria-hidden="true">
          <img src={deal.terms.stablecoin === "USDC" ? "/icons/assets/usdc.png" : "/icons/assets/usdt.png"} alt="" width="18" height="18" />
          <img src={networkIconSrc(outputNetwork)} alt="" width="18" height="18" />
        </span>
        <button type="button" class="copyButton" aria-label={say("Copy recipient address", "Копировать адрес получателя", "Պատճենել ստացողի հասցեն")} on:click={() => void copyText(deal.terms.usdt_payee, "payee")}>
          {#if copied === "payee"}<span>{say("Copied", "Скопировано", "Պատճենվեց")}</span>{:else}<svg width="16" height="16" viewBox="0 0 20 20" fill="none" aria-hidden="true"><rect x="7" y="7" width="9" height="10" rx="1.5" stroke="currentColor" stroke-width="1.5"/><path d="M12 7V4.5A1.5 1.5 0 0 0 10.5 3h-6A1.5 1.5 0 0 0 3 4.5v8A1.5 1.5 0 0 0 4.5 14H7" stroke="currentColor" stroke-width="1.5"/></svg>{/if}
        </button>
      </div>
    </div>

    {#if deal.fee_accrued || deal.fee_policy}
      <section class="feeBox" data-testid="otc-p2p-fee">
        <strong>
          {say("Seller receives", "Продавец получает", "Վաճառողը ստանում է")} {netAmount} {deal.terms.stablecoin || "USDT"}
          · {say("service fee", "комиссия сервиса", "ծառայության միջնորդավճար")} {serviceFeeAmount} USDT
          {#if connectionFeeAmount && connectionFeeAmount !== "0"}
            + {deal.fee_policy?.payment_walletconnect ? "WalletConnect" : say("connection fee", "комиссия подключения", "կապի միջնորդավճար")} {connectionFeeAmount} USDT
          {/if}
        </strong>
        {#if routeCostAmount && routeCostAmount !== "0"}
          <strong>{say("NEAR Intents route cost", "Стоимость маршрута NEAR Intents", "NEAR Intents երթուղու արժեքը")} {routeCostAmount} {deal.terms.stablecoin || "USDT"}</strong>
        {/if}
        {#if deal.fee_accrued}
          {#if feeStatus === "collected"}
            <small>{say(`Payment confirmed on ${outputNetwork}.`, `Платёж подтверждён в сети ${outputNetwork}.`, `Վճարումը հաստատվեց ${outputNetwork} ցանցում։`)}</small>
          {:else if isFeePayer && feeAttempt?.state === "prepared"}
            {#if feeAttempt.instructions.source_asset}
              <small>{feeAttempt.instructions.source_amount} {feeAttempt.instructions.source_asset} → {feeAttempt.instructions.minimum_output} {feeAttempt.instructions.destination_asset}</small>
              {#if feeAttempt.instructions.expected_fee}
                <small>{say("Route fee", "Комиссия маршрута", "Երթուղու միջնորդավճար")}: {feeAttempt.instructions.expected_fee.amount} {feeAttempt.instructions.expected_fee.asset}</small>
              {/if}
              {#if feeAttempt.instructions.quote_expires_at}
                <small>{say("Quote expires", "Котировка действует до", "Գնանշումն ավարտվում է")}: {new Date(feeAttempt.instructions.quote_expires_at).toLocaleString($locale === "ru" ? "ru-RU" : "en-US", { hour12: false })}</small>
              {/if}
            {:else}
              <small>{`USDT, ${outputNetwork}`}</small>
            {/if}
            <small>{feeAttempt.instructions.source_asset ? say("Route deposit address", "Адрес депозита маршрута", "Երթուղու դեպոզիտի հասցե") : say("Fee recipient", "Получатель комиссии", "Միջնորդավճարի ստացող")}</small>
            <code>{feeAttempt.instructions.leg.recipient}</code>
            <button type="button" class="confirmButton" disabled={busy || locked} on:click={() => void sendFee()}>
              {say(`Send ${feeAmount} USDT`, `Отправить ${feeAmount} USDT`, `Ուղարկել ${feeAmount} USDT`)}
            </button>
          {:else if tempWalletDeal}
            <small>{say("The service fee is withheld on the temporary wallet and will be settled automatically.", "Комиссия удержана на временном кошельке и будет списана автоматически.", "Ծառայության միջնորդավճարը պահվում է ժամանակավոր դրամապանակում և կմարվի ավտոմատ։")}</small>
          {:else if canPrepareFee}
            <small>{say(`Paid to the configured ${outputNetwork} address by the agreed fee payer.`, `Комиссия переводится на настроенный адрес в сети ${outputNetwork} согласованным плательщиком.`, `Կոնֆիգուրացված ${outputNetwork} հասցեին վճարվեց համաձայնեցված վճարողի կողմից։`)}</small>
            <button type="button" class="confirmButton" disabled={busy || locked} on:click={() => void prepareFee()}>
              {#if busy}<span class="spinner" aria-hidden="true"></span>{/if}
              {say("Prepare fee transfer", "Подготовить перевод комиссии", "Նախապատրաստել միջնորդավճարի փոխանցումը")}
            </button>
          {:else if feeStatus === "pending"}
            <small>{say("Waiting for the fee transfer to confirm.", "Ожидаем подтверждения перевода комиссии.", "Սպասում ենք միջնորդավճարի փոխանցման հաստատմանը։")}</small>
          {:else}
            <small>{say("The agreed fee is paid separately by the designated payer.", "Согласованная комиссия оплачивается отдельно назначенным плательщиком.", "Համաձայնեցված միջնորդավճարը վճարվում է առանձին՝ նշանակված վճարողի կողմից։")}</small>
          {/if}
        {/if}
      </section>
    {/if}

    {#if overdue && !payoutDone && !deal.settlement_phase}
      <p class="notice" role="status">{say("The nominal delivery window has passed. You can still complete this transfer.", "Номинальный срок доставки прошёл. Вы всё ещё можете выполнить этот перевод.", "Անվանական առաքման ժամկետն անցել է։ Դուք դեռ կարող եք կատարել այս փոխանցումը։")}</p>
    {/if}

    {#if error}<p class="error" role="alert">{error}</p>{/if}

    {#if routePickerOpen && actionKind === "payment" && !deal.terms.temp_wallet}
      <section class="routePicker" aria-label={choosePaymentNetworkLabel} data-testid="otc-payment-network-picker">
        <div class="methodControls">
          <button type="button" class="methodTrigger" aria-haspopup="dialog" aria-label={say("Select payment asset", "Выбрать актив оплаты", "Ընտրեք վճարման ակտիվը")} disabled={busy || locked} on:click={() => openSourcePicker("currency")}>
            <span class="methodAvatar" aria-hidden="true"><img alt="" width="24" height="24" src={selectedSourceMethod?.iconUrl || "/icons/assets/usdt.png"} /></span>
            <span class="methodText methodTextAsset"><strong>{selectedSourceMethod?.currency || selectedSourceSymbol}</strong></span>
            <svg width="15" height="15" viewBox="0 0 16 16" fill="none" aria-hidden="true"><path d="m4 6 4 4 4-4" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"></path></svg>
          </button>
          <div class="networkControl">
            <button type="button" class="networkButton" aria-haspopup="dialog" aria-label={say("Select payment network", "Выбрать сеть оплаты", "Ընտրեք վճարման ցանցը")} disabled={busy || locked} title={selectedSourceNetwork?.name} on:click={() => openSourcePicker("detail")}>
              <span class="networkDot" aria-hidden="true"><img alt="" width="18" height="18" src={selectedSourceNetwork ? networkIconSrc(selectedSourceNetwork.id) : "/icons/assets/eth.png"} /></span>
              <span class="networkCopy"><span class="networkName">{selectedSourceNetwork?.name || selectedSourceAsset.split("@")[1]}</span></span>
              <svg class="networkChevron" width="14" height="14" viewBox="0 0 16 16" fill="none" aria-hidden="true"><path d="m4 6 4 4 4-4" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"></path></svg>
            </button>
          </div>
        </div>
        {#if selectedSource && selectedSource.asset !== outputAsset}
          <p class="routeNote">{say(`The quote delivers ${netAmount} ${deal?.terms.stablecoin || "USDT"} to the seller; ${feeAmount} USDT is routed separately to the service-fee address on ${outputNetwork}.`, `Котировка доставит продавцу ${netAmount} ${deal?.terms.stablecoin || "USDT"}; ${feeAmount} USDT отдельно переводится на адрес комиссии в сети ${outputNetwork}.`, `Գնանշումը վաճառողին է հասցնում ${netAmount} ${deal?.terms.stablecoin || "USDT"}; ${feeAmount} USDT առանձին ուղարկվում է ծառայության միջնորդավճարի հասցեին ${outputNetwork} ցանցում։`)}</p>
        {:else if !selectedSource}
          <p class="routeNote">{assetLoadError || say("No compatible production payment networks are available.", "Нет доступных production-сетей для оплаты.", "Համատեղելի production վճարային ցանցեր չկան։")}</p>
        {/if}
        <div class="routeActions">
          <button type="button" class="confirmButton" disabled={busy || locked || !selectedSource || (selectedSource.asset === outputAsset && !directPaymentAvailable)} on:click={() => void preparePayment()}>
            {#if busy}<span class="spinner" aria-hidden="true"></span>{/if}
            <span>{directPaymentAvailable ? directPaymentLabel : say("Get payment quote", "Получить котировку", "Ստանալ վճարման գնանշում")}</span>
          </button>
          <button type="button" class="quitButton" disabled={busy} on:click={() => { routePickerOpen = false; }}>{say("Back", "Назад", "Հետ")}</button>
        </div>
      </section>
      {#if sourcePickerOpen}
        <PaymentMethodPicker open={sourcePickerOpen} title={say("Choose payment asset and network", "Выберите актив и сеть оплаты", "Ընտրեք վճարման ակտիվը և ցանցը")} role="sender" networks={sourceNetworks} paymentMethods={sourceMethods} selected={selectedSourceMethod} selectedNetwork={selectedSourceNetwork} initialStage={sourcePickerStage} initialCurrency={selectedSourceSymbol} onClose={() => { sourcePickerOpen = false; }} onSelect={selectSourceAsset} />
      {/if}
    {/if}

    {#if intentQuote && actionKind === "payment"}
      <section class="routeQuote" aria-label={say("Payment quote", "Котировка оплаты", "Վճարման գնանշում")} data-testid="otc-payment-quote">
        <strong>{say("Payment route", "Маршрут оплаты", "Վճարման երթուղի")}</strong>
        <p>{intentQuote.instructions.source_amount} {intentQuote.instructions.source_asset} → {intentQuote.instructions.minimum_output} {intentQuote.instructions.destination_asset}</p>
        <small>{say("Quoted output", "Расчётное получение", "Գնանշված ստացում")}: {intentQuote.instructions.expected_output} {intentQuote.instructions.destination_asset}</small>
        {#if intentQuote.instructions.expected_fee}
          <small>{say("Route fee", "Комиссия маршрута", "Երթուղու միջնորդավճար")}: {intentQuote.instructions.expected_fee.amount} {intentQuote.instructions.expected_fee.asset}</small>
        {/if}
        {#if intentQuote.instructions.slippage_bps !== undefined}
          <small>{say("Maximum slippage", "Максимальное проскальзывание", "Առավելագույն սահք")}: {(intentQuote.instructions.slippage_bps / 100).toFixed(2)}%</small>
        {/if}
        <small>{say("Quote expires", "Котировка действует до", "Գնանշումն ավարտվում է")}: {new Date(intentQuote.instructions.quote_expires_at || "").toLocaleString($locale === "ru" ? "ru-RU" : "en-US", { hour12: false })}</small>
        {#if intentQuote.instructions.deposit_memo}
          <small>{say("Required payment memo", "Обязательное сообщение платежа", "Պարտադիր վճարային հաղորդագրություն")}: <code>{intentQuote.instructions.deposit_memo}</code></small>
        {/if}
        <small class="depositAddress">{say("Deposit address", "Адрес депозита", "Դեպոզիտի հասցե")}: <code>{intentQuote.instructions.deposit_address}</code></small>
        {#if intentQuote.instructions.fee_preflight}
          <strong>{say("Service-fee route estimate", "Расчёт маршрута комиссии", "Ծառայության միջնորդավճարի երթուղու գնահատում")}</strong>
          <p>{intentQuote.instructions.fee_preflight.source_amount} {intentQuote.instructions.fee_preflight.source_asset} → {intentQuote.instructions.fee_preflight.expected_output} {intentQuote.instructions.fee_preflight.destination_asset}</p>
          {#if intentQuote.instructions.fee_preflight.expected_fee}
            <small>{say("Additional route fee estimate", "Оценка дополнительной комиссии маршрута", "Երթուղու լրացուցիչ միջնորդավճարի գնահատում")}: {intentQuote.instructions.fee_preflight.expected_fee.amount} {intentQuote.instructions.fee_preflight.expected_fee.asset}</small>
          {/if}
        {/if}
      </section>
    {/if}
    <div class="action">
      {#if action}
        <button type="button" class="confirmButton" disabled={busy || locked} data-testid="otc-p2p-confirm" on:click={act}>
          {#if busy}<span class="spinner" aria-hidden="true"></span>{/if}
          <span>{actionLabel}</span>
        </button>
      {:else if statusShown}
        <p class="waitingAction" role="status">
          {#if statusLive || statusFill}
            <span class="statusRing" class:fill={statusFill} aria-hidden="true">
              <svg width="16" height="16" viewBox="0 0 18 18"><circle class="statusRingTrack" cx="9" cy="9" r="7" pathLength="100" /><circle class="statusRingFill" cx="9" cy="9" r="7" pathLength="100" /></svg>
            </span>
          {/if}
          <span class="statusText">
            {#key statusShown.title}<strong use:scramble>{statusShown.title}</strong>{/key}
            {#if statusShown.detail}{#key statusShown.detail}<small use:scramble>{statusShown.detail}</small>{/key}{/if}
          </span>
        </p>
      {/if}
      {#if canCancel}
        <button type="button" class="quitButton" disabled={busy || locked} data-testid="otc-p2p-cancel" on:click={cancelDeal}>{say("Cancel deal", "Отменить сделку", "Չեղարկել գործարքը")}</button>
      {:else}
        <button type="button" class="quitButton" disabled={busy || locked} data-testid="otc-p2p-close" on:click={() => void closeDeal()}>{say("Close deal", "Закрыть сделку", "Փակել գործարքը")}</button>
      {/if}
    </div>
    </section>
    <OtcChatModal bind:this={chatModal} onClose={() => { chatOpen = false; }} onIncomingMessage={handleIncomingChatMessage} />
    </div>
  {/if}
</dialog>

<style>
  .dealDialog { position:fixed; top:50%; right:auto; bottom:auto; left:50%; margin:0; width:min(430px,calc(100% - 32px)); max-height:calc(100dvh - 32px); height:fit-content; padding:0; overflow:auto; transform:translate(-50%,-50%); border:1px solid var(--color-border-strong); border-radius:18px; background:var(--color-paper); color:var(--color-text); box-shadow:0 24px 80px #0005; }
  .dealDialog[open]:not(:modal) { z-index: 100; }
  .dealDialog.chatOpen { box-sizing:border-box; width:min(896px,calc(100% - 32px)); height:min(680px,calc(100dvh - 32px)); padding:12px; overflow:hidden; }
  .dealDialog::backdrop { background:#10151bcc; backdrop-filter:blur(4px); }
  .modalPanels { display:grid; min-height:0; grid-template-columns:minmax(0,1fr); }
  .dealDialog.chatOpen .modalPanels { height:100%; grid-template-columns:repeat(2,minmax(0,1fr)); gap:12px; }
  .dealPanel { min-width:0; height:100%; max-height:inherit; overflow-y:auto; display:flex; flex-direction:column; }
  .dealPanel > * { flex:0 0 auto; }
  .dealDialog.chatOpen .dealPanel { border:1px solid var(--color-border-strong); border-radius:18px; background:var(--color-paper); }
     .dealHead { display:flex; align-items:center; justify-content:space-between; gap:12px; padding:18px 20px 0; }
   .dealTitle { min-width:0; margin:0; color:var(--color-text); font-size:13px; font-weight:700; letter-spacing:-.2px; overflow:hidden; text-overflow:ellipsis; white-space:nowrap; }
   .dealActions { display:flex; align-items:center; gap:8px; flex:0 0 auto; }
  .closeButton { display:grid; width:34px; height:34px; flex:0 0 auto; place-items:center; border:1px solid var(--color-border); border-radius:9px; color:var(--color-text-soft); }
  .chatButton { position:relative; display:grid; width:34px; height:34px; flex:0 0 auto; place-items:center; border:1px solid var(--color-border); border-radius:9px; color:var(--color-text-soft); }
  .chatBadge { position:absolute; top:-6px; right:-6px; min-width:16px; height:16px; padding:0 4px; border-radius:999px; background:var(--color-danger,#d64545); color:#fff; font-size:10px; font-weight:700; line-height:16px; text-align:center; box-shadow:0 2px 6px #0004; }
  .chatButton:hover { border-color:var(--color-border-strong); color:var(--color-text); }
  .chatButton:focus-visible { outline:var(--focus-ring-width) solid var(--color-focus); outline-offset:2px; }
     .dealMeta { display:flex; align-items:center; gap:10px; margin:10px 20px 0; }
  .dealIdLabel { flex:0 0 auto; color:var(--color-text-faint); font-size:9px; font-weight:650; letter-spacing:.04em; text-transform:uppercase; }
  .copyButton { display:grid; min-width:30px; min-height:30px; flex:0 0 auto; place-items:center; border:1px solid var(--color-border); border-radius:7px; color:var(--color-text-soft); font-size:9px; }
  .copyButton:focus-visible { outline:var(--focus-ring-width) solid var(--color-focus); outline-offset:2px; }
     .dealDeadline { flex:1 1 auto; min-width:0; margin:0; color:var(--color-text-faint); font-size:10px; line-height:1.45; }
  .people { display:grid; grid-template-columns:minmax(0,1fr) minmax(0,1fr); gap:16px; padding:26px 26px 0; }
  .person { display:grid; min-width:0; justify-items:start; gap:8px; }
  .person.other { justify-items:end; }
  .avatarFrame { position:relative; display:grid; width:64px; height:64px; place-items:center; border:1px solid var(--color-border); border-radius:18px; background:transparent; }
  .avatarFrame img { width:100%; height:100%; border-radius:inherit; object-fit:cover; }
  .person.other.pending .avatarFrame img { filter:grayscale(1); opacity:.28; }
  .confirmed { position:absolute; right:-5px; bottom:-5px; display:grid; width:19px; height:19px; place-items:center; border:2px solid var(--color-paper); border-radius:50%; background:var(--color-accent); color:#152016; }
  .personLabel { max-width:100%; overflow:hidden; color:var(--color-text-soft); font-family:var(--font-mono); font-size:10px; text-overflow:ellipsis; white-space:nowrap; }
  .person.self .personLabel { color:var(--color-text); font-family:var(--font-sans,inherit); font-weight:650; }
  .flow { display:grid; grid-template-columns:minmax(0,1fr) 46px minmax(0,1fr); align-items:center; padding:24px 26px 0; }
  .token { display:flex; min-width:0; min-height:42px; align-items:center; gap:7px; padding:7px 10px; border:1px solid var(--color-border); border-radius:12px; background:var(--color-panel); font-family:var(--font-mono); font-size:11px; }
  .token.ever { justify-content:flex-end; }
  .token img { width:24px; height:24px; flex:0 0 auto; }
  .token b { overflow:hidden; text-overflow:ellipsis; font-weight:650; white-space:nowrap; }
  .token.done { border-color:color-mix(in srgb, var(--color-good-ink) 38%, var(--color-border)); background:var(--otc-buy-soft); }
  .token.active { border-color:var(--color-accent-strong); box-shadow:inset 0 0 0 1px var(--color-accent-strong); }
  .token.failed { border-color:var(--color-danger); }
  .rail { display:flex; align-items:center; justify-content:center; height:32px; background:transparent; }
  .rail img { width:32px; height:32px; object-fit:contain; }
     .destination { display:flex; align-items:center; justify-content:space-between; gap:10px; margin:14px 26px 0; padding:10px 12px; border:1px solid var(--color-border); border-radius:9px; background:var(--color-panel); }
   .destination span { color:var(--color-text-soft); font-size:10px; }
   .destinationRow { display:flex; align-items:center; gap:8px; margin:0; }
  .methodControls { position: relative; z-index: 4; display: flex; width: 100%; max-width: none; min-width: 0; align-items: stretch; justify-content: flex-start; gap: 0; overflow: hidden; border: 1px solid var(--exchange-asset-border, var(--color-border)); border-radius: 5px; background: var(--exchange-asset-bg, var(--color-panel)); }
  .methodTrigger { display: flex; width: auto; min-width: 0; min-height: 44px; flex: 1 1 auto; align-items: center; gap: 7px; padding: 6px 8px 6px 6px; border: 0; border-radius: 0; background: transparent; text-align: left; }
  .methodTrigger:hover { background: color-mix(in srgb, var(--exchange-asset-bg, var(--color-panel)) 80%, var(--color-paper)); }
  .methodTrigger svg { margin-left: auto; }
  .methodTrigger:focus-visible, .networkButton:focus-visible { outline: var(--focus-ring-width) solid var(--color-focus); outline-offset: calc(-1 * var(--focus-ring-width)); }
  .methodAvatar { display: grid; width: 28px; height: 28px; flex: 0 0 auto; place-items: center; overflow: hidden; border-radius: 50%; }
  .methodAvatar img { display: block; width: 20px; height: 20px; object-fit: contain; border-radius: 50%; }
  .methodText { min-width: 0; }
  .methodText strong { color: var(--color-text); font-size: 14px; font-weight: 650; line-height: 1.2; }
  .methodTextAsset strong { font-weight: 850; }
  .networkControl { position: relative; z-index: 6; display: flex; min-width: 0; flex: 0 1 auto; align-items: stretch; margin-top: 0; border-left: 1px solid var(--exchange-asset-border, var(--color-border)); }
  .networkButton { display: inline-flex; min-width: 0; min-height: 44px; flex: 1 1 auto; align-items: center; gap: 7px; padding: 6px 8px; border: 0; border-radius: 0; background: transparent; color: var(--color-text-soft); text-align: left; }
  .networkButton:hover { background: transparent; }
  .networkDot { display: grid; width: 18px; height: 18px; flex: 0 0 auto; place-items: center; overflow: hidden; border-radius: 50%; }
  .networkDot img { display: block; width: 100%; height: 100%; object-fit: contain; }
  .networkCopy { display: flex; min-width: 0; align-items: center; gap: 4px; white-space: nowrap; }
  .networkName { overflow: hidden; font-size: 12px; font-weight: 600; line-height: 1; text-overflow: ellipsis; }
  .networkChevron { flex: 0 0 auto; color: var(--color-text-faint); }
  .destinationIcons { display:inline-flex; align-items:center; gap:4px; }
  .destinationIcons img { width:18px; height:18px; object-fit:contain; }
  .destinationRow code { min-width:0; flex:1 1 auto; overflow-wrap:anywhere; color:var(--color-text); font-family:var(--font-mono); font-size:10px; line-height:1.5; }
  .feeBox { display:grid; gap:8px; margin:14px 26px 0; padding:12px; border:1px solid var(--color-border); border-radius:10px; background:var(--color-panel); }
  .feeBox strong { font-size:11px; }
  .feeBox small { color:var(--color-text-faint); font-size:10px; line-height:1.45; }
  .feeBox code { overflow-wrap:anywhere; color:var(--color-text); font-family:var(--font-mono); font-size:10px; }
  .notice { margin:12px 26px 0; color:var(--color-text-soft); font-size:11px; line-height:1.45; text-align:center; }
  .error { margin:14px 26px 0; color:var(--color-danger); font-size:11px; line-height:1.45; text-align:center; }
  .action { margin-top:auto; padding:22px 26px 26px; }
  .routePicker,.routeQuote { display:grid; gap:10px; margin:18px 26px 0; padding:13px; border:1px solid var(--color-border); border-radius:12px; background:var(--color-panel); }
  .routePicker label { display:grid; gap:6px; color:var(--color-text-soft); font-size:11px; }
  .routePicker select,.routePicker input { width:100%; min-height:40px; padding:8px 10px; border:1px solid var(--color-border); border-radius:8px; background:var(--color-paper); color:var(--color-text); font:inherit; }
  .routeNote { margin:0; color:var(--color-text-faint); font-size:11px; line-height:1.45; }
  .routeActions { display:grid; gap:8px; }
  .routeQuote { overflow-wrap:anywhere; }
  .routeQuote strong { font-size:12px; }
  .routeQuote p { margin:0; font-family:var(--font-mono); font-size:11px; }
  .routeQuote small { color:var(--color-text-faint); font-size:10px; line-height:1.4; }
  .routeQuote code { color:var(--color-text); overflow-wrap:anywhere; }
  .routeQuote .depositAddress { margin-top:3px; }
  .confirmButton { display:flex; width:100%; min-height:46px; align-items:center; justify-content:center; gap:8px; border:1px solid var(--color-accent-strong); border-radius:11px; background:var(--color-accent); color:#152016; font-size:13px; font-weight:750; }
  .confirmButton:disabled { opacity:.45; cursor:default; }
  .confirmButton:focus-visible { outline:var(--focus-ring-width) solid var(--color-focus); outline-offset:2px; }
  .waitingAction { display:flex; min-height:46px; align-items:center; justify-content:center; gap:9px; margin:0; color:var(--color-text-soft); font-size:12px; line-height:1.45; text-align:left; }
  .statusText { display:grid; min-width:0; gap:2px; }
  .statusText strong { color:var(--color-text); font-size:12px; font-weight:700; }
  .statusText small { color:var(--color-text-faint); font-size:11px; }
  .statusRing { display:inline-flex; width:16px; height:16px; flex:0 0 auto; }
  .statusRing svg { overflow:visible; }
  .statusRingTrack, .statusRingFill { fill:none; stroke-width:2; }
  .statusRingTrack { stroke:var(--color-border-strong); }
  .statusRingFill { stroke:var(--color-good); stroke-dasharray:18 82; transform:rotate(-90deg); transform-origin:center; animation:ringSpin 1s linear infinite; }
  .statusRing.fill .statusRingFill { stroke-dasharray:100 0; animation-play-state:paused; transition:stroke-dasharray .45s ease; }
  @keyframes ringSpin { from { transform:rotate(-90deg); } to { transform:rotate(270deg); } }
  @media (prefers-reduced-motion:reduce) { .statusRingFill { animation:none; } .statusRing.fill .statusRingFill { transition:none; } }
  .quitButton { display:flex; width:100%; min-height:40px; align-items:center; justify-content:center; margin-top:10px; border:1px solid var(--color-border-strong); border-radius:11px; background:transparent; color:var(--color-text-soft); font-size:12px; font-weight:650; }
  .quitButton:hover:not(:disabled) { border-color:var(--color-danger); color:var(--color-danger); }
  .quitButton:disabled { opacity:.45; cursor:default; }
  .quitButton:focus-visible { outline:var(--focus-ring-width) solid var(--color-focus); outline-offset:2px; }
  .spinner { width:13px; height:13px; border:2px solid #15201655; border-top-color:#152016; border-radius:50%; animation:spin .8s linear infinite; }
  @keyframes spin { to { transform:rotate(360deg); } }
  @keyframes travel { 0%,100% { transform:translate(-50%,-50%); } 50% { transform:translate(calc(-50% + 13px),-50%); } }
  @media (max-width:900px) { .dealDialog.chatOpen .modalPanels { grid-template-columns:minmax(0,1fr); grid-template-rows:repeat(2,minmax(0,1fr)); } }
  @media (max-width:420px) { .people, .flow, .action { padding-right:18px; padding-left:18px; } .dealHead { padding-right:18px; padding-left:18px; } .notice, .dealMeta { margin-right:18px; margin-left:18px; } }
  @media (prefers-reduced-motion:reduce) { .spinner { animation:none; } }
</style>
