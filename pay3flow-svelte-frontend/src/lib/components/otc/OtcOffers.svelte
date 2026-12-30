<script lang="ts">
  import QrAddressInput from "../QrAddressInput.svelte";
  import { destinationKey } from "$lib/otc/destination-key";
  import { networkLabel } from "$lib/otc/network";
  import { onMount } from "svelte";
  import { locale } from "$lib/i18n";
  import { getBalances, request, sendAttempt, type Config, type Session, type Direction, type WalletBalance } from "$lib/otc/service";
  import { wallets } from "$lib/wallet-session";
  import { requestWalletConnection } from "$lib/wallet-dialog";
  import { sameWalletAddress } from "$lib/wallet-amount";
  import { isValidWalletAddress, paymentUsesWalletConnect } from "$lib/wallet-address";
  import { walletFamily } from "$lib/wallet-execution";
import { fetchMarketPrices } from "$lib/exchange";
import { otcNetworkAllowed } from "$lib/otc/p2p";
  import { saleRate, offerDecimal, offerTotal, offerEver, offerUnits, offerFloored, balanceUnits, offerShortfall, marketUsdtPerEver, marketUsdPerEver, walletNetworkBalance, MAX_OFFER_EVER_UNITS, MAX_OFFER_USDT_UNITS, type OfferFunding, type PublicOffer as Offer, type OfferHistoryPoint, type SaleTicketState, type Stablecoin } from "$lib/otc/public-offers";
  import { balanceInputValue, resolveWalletToken } from "$lib/token-catalog";
  import { readExtraTokenBalance } from "$lib/wallet-multichain";
  export let startOrderSession: () => Promise<void>;
  export let config: Config | null;
  export let onDirection: (side: Direction) => void;
  export let onVerifyPayer: () => void;
  export let session: Session | null;
  export let busy = false;
  export let onConnect: () => void;
  export let enabled = false;
  export let direction: Direction = "sell";
  export let posting = false;
  export let onPublished: (side: Direction) => void = () => {};
  let offers: Offer[] = [], mine: Offer[] = [], history: OfferHistoryPoint[] = [], error = "";
  let amountSource: "ever" | "usdt" = "ever";
  let stablecoin: Stablecoin = "USDT";
  let priceInput = "", priceMode = false, loadedDirection: Direction = "sell";
  let marketRate = "", marketUsdRate = "", marketPrice = true;
  let savedQr: { deposit: boolean; ever_address: string } | undefined;
  let refundDialog: HTMLDialogElement;
  let requestingSender = false;
  let refundAddress = "", refundValid = false;
  let savedWalletConnect = false;
  let everAmount = "", usdtAmount = "", savedAddress = "", key = "";
  let stablecoinNetwork = "ethereum";
  let stablecoinAssets: Array<{ asset: string; symbol: Stablecoin; network: string; asset_id: string }> = [];
  let swapMinimums: Record<string, { incoming: string; outgoing: string; fee?: { incoming: string; outgoing: string } }> = {};
  // Server-owned product floor: fees must not dominate a small deal.
  let minStablecoinAmount = "30";
  let mirrorId = "", fundingId = "", fundingState = "";
  export let depositPending = false;
  $: depositPending = !!fundingId && ["", "prepared", "submitted", "confirming"].includes(fundingState);
  $: background = !!config?.background_offers;
  $: qrFunding = background && !!config?.qr_funding;
  $: fundingKey = session ? `pay3flow.otc.funding.v1:${session.actor}` : "";
  let refreshError = "";
  let mounted = false, generation = 0, loadedActor = "";
  let marketAbort: AbortController | null = null;
  let balances: WalletBalance[] = [], balanceGeneration = 0;
  $: say = (en: string, ru: string) => $locale === "ru" ? ru : en;
  $: seller = session?.wallets?.find(wallet => wallet.chain === "everscale")?.address || "";
  $: draftKey = session ? `pay3flow.otc.sell-draft.v1:${session.actor}` : "";
  $: if (mounted && (session?.actor || "") !== loadedActor) {
    const previousActor = loadedActor;
    loadedActor = session?.actor || ""; loadedDirection = direction; mine = []; refreshError = error = "";
    fundingId = fundingState = "";
    if (previousActor || !loadedActor) { mirrorId = ""; everAmount = ""; usdtAmount = ""; stablecoin = "USDT"; savedAddress = ""; key = ""; priceInput = ""; priceMode = false; marketPrice = true; }
    try {
      fundingId = localStorage.getItem(fundingKey) || "";
      const draft = JSON.parse(localStorage.getItem(draftKey) || "null");
      if (!mirrorId && draft && (draft.direction || "sell") === direction && [draft.ever_amount, draft.usdt_amount, draft.usdt_address, draft.key].every(value => typeof value === "string")) {
        mirrorId = typeof draft.target_id === "string" ? draft.target_id : "";
        savedQr = draft.qr;
        savedWalletConnect = draft.payment_walletconnect === true;
        everAmount = draft.ever_amount; usdtAmount = draft.usdt_amount; savedAddress = draft.usdt_address; key = draft.key; priceMode = !!draft.price_mode; priceInput = typeof draft.price_input === "string" ? draft.price_input : ""; amountSource = draft.amount_source === "usdt" ? "usdt" : "ever";
        stablecoin = draft.stablecoin === "USDC" ? "USDC" : "USDT";
        const OTC_COMING_SOON = new Set(["avalanche-c", "polygon-pos", "aptos"]);
        const savedNetwork = typeof draft.stablecoin_network === "string" ? draft.stablecoin_network : "ethereum";
        stablecoinNetwork = OTC_COMING_SOON.has(savedNetwork) ? "ethereum" : savedNetwork;
        if (stablecoinNetwork !== savedNetwork || (!savedQr && !isValidWalletAddress(stablecoinNetwork, savedAddress))) key = "";
        if (typeof draft.market_price === "boolean") marketPrice = draft.market_price;
        else marketPrice = true;
      }
    } catch { /* An unreadable draft is not submitted. */ }
    if (marketPrice && marketRate) applyMarketRate(marketRate);
    void refresh();
    void refreshBalances();
  }
  $: askingRate = saleRate(everAmount,usdtAmount);
  // Conversion hints only — amounts stay independent of the price field.
  $: hintRate = (priceMode && offerDecimal(priceInput, 12)) ? priceInput : marketRate;
  $: usdtApprox = hintRate ? offerTotal(everAmount, hintRate)?.amount || "" : "";
  $: everApprox = hintRate ? offerEver(usdtAmount, hintRate)?.amount || "" : "";
  $: price = priceMode ? priceInput : askingRate === "—" ? "" : askingRate;
  $: roundingAsset = null;
  $: priceRounded = false;
  $: amountFloored = offerFloored(everAmount,9) ? "EVER" as const : offerFloored(usdtAmount,6) ? "USDT" as const : null;
  $: everUnits = offerUnits(everAmount,9);
  $: usdtUnits = offerUnits(usdtAmount,6);
  // The product floor is a server value; a total under it is called out in red
  // even before a wallet is connected, so the ticket never silently refuses.
  $: minStablecoinUnits = offerUnits(minStablecoinAmount,6) ?? 0;
  $: belowMinimum = usdtUnits !== null && usdtUnits < minStablecoinUnits;
  // The desk settles the other leg on Ethereum, so any other network needs a
  // NEAR Intents swap and cannot go below the measured route floor.
  $: swapMinimum = background || stablecoinNetwork === "ethereum"
    ? ""
    : (direction === "buy" ? swapMinimums[stablecoinNetwork]?.incoming : swapMinimums[stablecoinNetwork]?.outgoing) || "";
  $: swapFee = stablecoinNetwork === "ethereum"
    ? ""
    : (direction === "buy" ? swapMinimums[stablecoinNetwork]?.fee?.incoming : swapMinimums[stablecoinNetwork]?.fee?.outgoing) || "";
  // Payout preview for the offer review: what the receiving side gets on each
  // network at the same gross amount. Ethereum is a direct transfer, so its
  // row carries no swap fee.
  $: swapOptions = Object.entries(swapMinimums)
    // 1Click still quotes no route into TON, so promising a TON payout would be wrong.
    .filter(([network, entry]) => !!entry.outgoing && network !== "ton")
    .map(([network, entry]) => ({
      network,
      minimum: network === "ethereum" ? "0" : entry.outgoing,
      fee: network === "ethereum" ? "0" : entry.fee?.outgoing || "0",
    }));
  /** Only the leg the trader pays from their own wallet can be short: EVER when selling, the stablecoin when buying. */
  $: fundedLeg = direction === "sell" ? "ever" as const : "usdt" as const;
  $: ethereumWallet = session?.wallets.find(wallet => wallet.chain === "ethereum")?.address || "";
  // Every EVM network pays from the verified Ethereum account, so the backend
  // row of the selected network is that payer's own balance. A non-EVM payment
  // is signed by the booked address itself, so its balance is read from that
  // address on the selected chain, not from the Ethereum rows.
  $: stablecoinFamily = walletFamily(stablecoinNetwork);
  $: stablecoinPaysFromEthereum = stablecoinFamily === "evm";
  // An unresolved publication must retry the exact address associated with its key.
  $: connectedAddress = stablecoinFamily ? $wallets[stablecoinFamily]?.address ?? "" : "";
  // A retained proof can outlive the browser connection. Only live wallets
  // bypass the corresponding QR step.
  $: connectedEver = $wallets.everscale?.address || "";
  $: external = direction === "buy" ? !connectedAddress : !connectedEver;
  $: receivingAddress = key ? savedAddress : connectedAddress;
  $: qr = key ? savedQr : qrFunding && (!connectedEver || !connectedAddress || seller !== connectedEver || verifyPayer)
    ? { deposit: external, ever_address: connectedEver } : undefined;
  $: paymentWalletConnect = direction === "buy" && (key ? savedWalletConnect : paymentUsesWalletConnect(stablecoinNetwork, $wallets));
  $: verifyPayer = background && direction === "buy" && stablecoinPaysFromEthereum &&
    (!ethereumWallet || !sameWalletAddress("evm", receivingAddress, ethereumWallet));
  $: walletReady = isValidWalletAddress(stablecoinNetwork, receivingAddress);
  $: selectedNetworkBalance = walletNetworkBalance(balances, stablecoin, networkLabel(stablecoinNetwork));
  let payerBalance = "", payerBalanceKey = "";
  $: {
    const address = receivingAddress.trim();
    const extra = fundedLeg === "usdt"
      && !stablecoinPaysFromEthereum
      && !!address
      && isValidWalletAddress(stablecoinNetwork, address);
    const key = extra ? `${stablecoinNetwork}:${stablecoin}:${address}` : "";
    if (key !== payerBalanceKey) {
      payerBalanceKey = key;
      payerBalance = "";
      if (key) {
        const network = stablecoinNetwork, symbol = stablecoin;
        void (async () => {
          const token = await resolveWalletToken(network, symbol);
          if (!token?.contract_address || payerBalanceKey !== key) return;
          const balance = await readExtraTokenBalance(network, address, token.contract_address, token.decimals);
          if (payerBalanceKey === key) payerBalance = balanceInputValue(balance, token.decimals) || "";
        })();
      }
    }
  }
  $: fundedBalance = fundedLeg === "ever"
    ? balances.find(balance => balance.symbol === "EVER" && balance.state === "ok")?.amount || ""
    : stablecoinPaysFromEthereum
      ? !!ethereumWallet && sameWalletAddress("evm", receivingAddress.trim(), ethereumWallet)
        ? selectedNetworkBalance
        : ""
      : payerBalance;
  $: shortfall = offerShortfall(
    fundedLeg === "ever" ? everUnits : usdtUnits,
    balanceUnits(fundedBalance, fundedLeg === "ever" ? 9 : 6),
  ) ? fundedLeg : null;
  $: blockingReason = background && !config?.funding_available
    ? say("Order deposits are temporarily unavailable.", "Депозиты для ордеров временно недоступны.")
    : priceMode && !offerDecimal(priceInput,12)
    ? say("Enter a positive price.", "Укажите положительный курс.")
    : everUnits === null
    ? say("Enter a positive EVER amount.", "Укажите положительную сумму EVER.")
    : everUnits > MAX_OFFER_EVER_UNITS
    ? say("One offer can list at most 1,000,000,000,000 EVER.", "Одно предложение может содержать не более 1 000 000 000 000 EVER.")
    : usdtUnits === null
    ? say(`Enter a positive ${stablecoin} total.`, `Укажите положительную сумму ${stablecoin}.`)
    : usdtUnits > MAX_OFFER_USDT_UNITS
    ? say(`One offer can total at most 1,000,000 ${stablecoin}.`, `Общая сумма одного предложения не может превышать 1 000 000 ${stablecoin}.`)
    : belowMinimum
    ? say(`Minimum offer is ${minStablecoinAmount} ${stablecoin}.`, `Минимальная сумма предложения — ${minStablecoinAmount} ${stablecoin}.`)
    : swapMinimum && usdtUnits !== null && usdtUnits < (offerUnits(swapMinimum,6) ?? 0)
    ? say(`Minimum for the NEAR Intents swap is ${swapMinimum} ${stablecoin}.`, `Минимум для свопа через NEAR Intents — ${swapMinimum} ${stablecoin}.`)
    : "";
  $: valid = !blockingReason;
  $: if (direction !== loadedDirection) resetDirection(direction);
  function resetDirection(next: Direction) { clearMirror(); loadedDirection = next; amountSource = next === "buy" ? "usdt" : "ever"; stablecoinNetwork = "ethereum"; key = ""; }
  function edited() { key = ""; }
  function clearMirror() { mirrorId = ""; error = ""; edited(); }
  function fundingUpdated(state: string) {
    fundingState = state;
    if (state !== "prepared") error = "";
    void refresh();
  }
  function showFunding(id: string) {
    if (!depositPending && id !== fundingId) {
      fundingState = "";
      fundingId = id;
    }
    document.getElementById("otc-bridge-column")?.scrollIntoView({ block: "nearest" });
  }
  function mirror(offer: Offer) {
    if (posting || busy || depositPending) return;
    if (fundingId) closeFunding();
    const terms = offer.terms;
    loadedDirection = terms.direction === "buy" ? "sell" : "buy";
    onDirection(loadedDirection);
    mirrorId = offer.id;
    everAmount = terms.ever_amount;
    usdtAmount = terms.usdt_amount;
    stablecoin = terms.stablecoin ?? "USDT";
    stablecoinNetwork = terms.stablecoin_network || "ethereum";
    priceMode = marketPrice = false;
    priceInput = error = "";
    edited();
    document.getElementById("otc-bridge-column")?.scrollIntoView({ block: "nearest" });
  }
  function closeFunding() {
    localStorage.removeItem(fundingKey);
    localStorage.removeItem(draftKey);
    fundingId = fundingState = everAmount = usdtAmount = "";
    clearMirror();
    void refresh();
    void refreshBalances();
  }
  function showDialog(dialog: HTMLDialogElement) { dialog.showModal(); }
  function requestOffer() {
    if (posting || busy || fundingId) return;
    if (qrFunding && direction === "buy" && qr?.deposit && !receivingAddress && ["near", "ethereum", "solana"].includes(stablecoinNetwork)) {
      refundAddress = "";
      requestingSender = true;
    }
    else if (qrFunding) void createOrder();
    else if (!seller) onConnect();
    else if (!walletReady) requestWalletConnection(stablecoinNetwork);
    else if (verifyPayer) onVerifyPayer();
    else void publish();
  }
  async function refresh() {
    // Private history and cancellation remain available during a publication pause.
    if (!enabled && !session) return;
    const owner = session, revision = ++generation;
    try {
      const [publicOffers, privateOffers, publicationHistory] = await Promise.allSettled([
        enabled ? request<Offer[]>("/offers") : Promise.resolve([]),
        owner ? request<Offer[]>("/offers/mine", owner.token) : Promise.resolve([]),
        enabled ? request<OfferHistoryPoint[]>("/offers/history") : Promise.resolve([]),
      ]);
      if (!mounted || revision !== generation) return;
      if (publicOffers.status === "fulfilled") offers = publicOffers.value;
      if (privateOffers.status === "fulfilled" && session?.token === owner?.token && Array.isArray(privateOffers.value)) mine = privateOffers.value;
      if (publicationHistory.status === "fulfilled") history = publicationHistory.value;
      const failed = [publicOffers, privateOffers, publicationHistory].find(result => result.status === "rejected");
      refreshError = failed?.status === "rejected"
        ? (failed.reason instanceof Error ? failed.reason.message : "Request failed") : "";
    } catch (e) {
      if (mounted && revision === generation) { error = e instanceof Error ? e.message : "Request failed"; }
    }
  }
  /** Display-only warning feed: a wallet that cannot be read simply leaves nothing to warn about. */
  async function refreshBalances() {
    const owner = session, revision = ++balanceGeneration;
    if (!enabled || !owner) { balances = []; return; }
    try {
      const list = await getBalances(owner.token);
      if (!mounted || revision !== balanceGeneration || session?.token !== owner.token) return;
      balances = list;
    } catch (error) {
      if (revision !== balanceGeneration) return;
      balances = [];
      console.warn("Wallet balances unavailable", error);
    }
  }
  async function createOrder(payer = "") {
    if (!enabled || !valid) return;
    if (!session) {
      posting = true;
      try { await startOrderSession(); }
      catch (reason) { error = reason instanceof Error ? reason.message : "Request failed"; return; }
      finally { posting = false; }
    }
    if (mounted && !fundingId) await publish(payer);
  }
  async function publish(payer = "") {
    if (!enabled || !session || posting || busy || !valid || (!qrFunding && (!seller || !walletReady))) return;
    const selectedAsset = stablecoinAssets.find(item => item.symbol === stablecoin && item.network === stablecoinNetwork);
    if (stablecoinNetwork !== "ethereum" && !selectedAsset) {
      error = say("That network is no longer available. Select it again.", "Эта сеть больше недоступна. Выберите её снова.");
      return;
    }
    const body = { direction, stablecoin, ever_amount: offerDecimal(everAmount,9)!, usdt_amount: offerDecimal(usdtAmount,6)!, usdt_address: (payer || receivingAddress).trim(), stablecoin_network: stablecoinNetwork, stablecoin_asset_id: selectedAsset?.asset_id,
      ...(paymentWalletConnect ? { payment_walletconnect: true } : {}),
    };
    const publicationKey = key || crypto.randomUUID();
    try {
      localStorage.setItem(draftKey, JSON.stringify({ ...body, qr, target_id: mirrorId, key: publicationKey, price_mode: priceMode, price_input: priceInput, amount_source: amountSource, market_price: marketPrice }));
    } catch { error = say("Enable browser storage to publish and safely retry an offer.", "Разрешите хранение данных в браузере для безопасной публикации и повторной проверки."); return; }
    savedQr = qr;
    savedWalletConnect = paymentWalletConnect;
    savedAddress = body.usdt_address;
    key = publicationKey;
    posting = true; error = "";
    const owner = session;
    try {
      if (background || mirrorId) {
        const pendingAddress = qr && !(body.direction === "buy" ? qr.ever_address : body.usdt_address);
        const destination_key = pendingAddress ? await destinationKey(publicationKey) : undefined;
        const order = await request<OfferFunding>("/offers/funding", owner.token,
          { offer: body, qr, destination_key, target_id: mirrorId || null }, publicationKey);
        if (destination_key) localStorage.setItem(`pay3flow.otc.destination.${order.id}`, publicationKey);
        if (!mounted || session?.token !== owner.token) return;
        const pending = `pay3flow.otc.sending.${order.id}`;
        const reference = `pay3flow.otc.reference.${order.attempt.id}`;
        // Only a deliberate Create Order click may open a wallet. A reload,
        // an idempotent replay or a lost provider response only resumes tracking.
        if (!qr?.deposit && order.state === "prepared" && !localStorage.getItem(pending) && !sessionStorage.getItem(reference)) {
          try {
            await sendAttempt(owner.token, order.attempt, () => {
              if (!mounted || session?.token !== owner.token || localStorage.getItem(pending)) {
                throw new Error(say("Check the previous transfer.", "Проверьте предыдущий перевод."));
              }
              localStorage.setItem(fundingKey, order.id);
              localStorage.setItem(pending, "1");
            });
          } finally {
            if (mounted && session?.token === owner.token && localStorage.getItem(pending)) fundingId = order.id;
          }
        } else {
          localStorage.setItem(fundingKey, order.id);
          fundingId = order.id;
        }
        return;
      }
      const published = await request<Offer>("/offers", owner.token, body, publicationKey);
      if (session?.token !== owner.token) return;
      generation++;
      mine = [published, ...mine.filter(offer => offer.id !== published.id)];
      localStorage.removeItem(draftKey); key = "";
      if (published.state !== "open" || Date.parse(published.expires_at) <= Date.now()) {
        error = say("This saved offer is already cancelled or expired. You can publish a new offer.", "Сохранённое предложение уже отменено или истекло. Можно опубликовать новое.");
        await refresh();
        return;
      }
      offers = [published, ...offers.filter(offer => offer.id !== published.id)];
      onPublished(body.direction);
      await refresh();
    } catch (e) { if (session?.token === owner.token) error = e instanceof Error ? e.message : "Request failed"; }
    finally { posting = false; }
  }
  async function cancel(id: string) {
    if (!session || posting || busy) return;
    const owner = session; posting = true; error = "";
    try {
      const cancelled = await request<Offer>(`/offers/${id}/cancel`, owner.token, {});
      if (session?.token !== owner.token) return;
      generation++;
      offers = offers.filter(offer => offer.id !== id);
      mine = mine.map(offer => offer.id === id ? cancelled : offer);
      await refresh();
    }
    catch (e) { if (session?.token === owner.token) error = e instanceof Error ? e.message : "Request failed"; }
    finally { posting = false; }
  }
  async function refreshMarket(signal: AbortSignal) {
    try {
      const prices = await fetchMarketPrices(signal);
      if (signal.aborted) return;
      marketRate = marketUsdtPerEver(prices.prices.EVER, stablecoin === "USDC" ? (prices.prices.USDC ?? 1) : prices.prices.USDT) || "";
      marketUsdRate = marketUsdPerEver(prices.prices.EVER) || "";
      if (!marketRate) marketPrice = false;
      else if (marketPrice) applyMarketRate(marketRate);
    } catch (error) {
      if (signal.aborted) return;
      // A missing feed must not interrupt offer publication; the price stays editable.
      marketRate = "";
      marketUsdRate = "";
      marketPrice = false;
      console.warn("Market prices unavailable", error);
    }
  }
  function applyMarketRate(rate: string) {
    priceInput = rate;
    priceMode = true;
  }
  function useMarketPrice(checked: boolean) {
    marketPrice = checked;
    if (checked && marketRate) applyMarketRate(marketRate);
    else { priceInput = ""; priceMode = false; }
    edited();
  }
  onMount(() => {
    mounted = true;
    void request<{ destination_assets: typeof stablecoinAssets; swap_minimums?: typeof swapMinimums; min_stablecoin_amount?: string; custody?: { enabled?: boolean; readiness?: { networks?: Record<string, { ready?: boolean; reason?: string }> } } }>("/p2p/assets")
      .then(result => {
        stablecoinAssets = (result.destination_assets || []).filter(asset => otcNetworkAllowed(asset.network));
        swapMinimums = result.swap_minimums || {};
        minStablecoinAmount = result.min_stablecoin_amount || "30";
      })
      .catch(() => { stablecoinAssets = []; });
    const timer = setInterval(() => { if ((enabled || session) && !posting && !busy) void refresh(); }, 5000);
    const controller = new AbortController();
    marketAbort = controller;
    void refreshMarket(controller.signal);
    const marketTimer = setInterval(() => { if (enabled && !posting && !busy) void refreshMarket(controller.signal); }, 60_000);
    const balanceTimer = setInterval(() => { if (enabled && session && !posting && !busy) void refreshBalances(); }, 20_000);
    return () => { mounted = false; generation++; clearInterval(timer); clearInterval(marketTimer); clearInterval(balanceTimer); controller.abort(); marketAbort = null; };
  });

  let started = false;
  $: if (mounted && enabled && !started) { started = true; void refresh(); void refreshBalances(); }
  function changePrice(value: string) { priceInput = value; priceMode = true; edited(); }
  function changeEver(value: string) {
    everAmount = value; amountSource = "ever";
    if (!priceMode && marketPrice && marketRate) { priceInput = marketRate; priceMode = true; }
    edited();
  }
  function changeUsdt(value: string) {
    usdtAmount = value; amountSource = "usdt";
    if (!priceMode && marketPrice && marketRate) { priceInput = marketRate; priceMode = true; }
    edited();
  }
  function changeStablecoin(value: Stablecoin) { stablecoin = value; edited(); if (marketAbort) void refreshMarket(marketAbort.signal); }
  function changeStablecoinNetwork(value: string) {
    if (stablecoinNetwork === value) return;
    stablecoinNetwork = value;
    edited();
  }
  $: ticket = {
    background, qrFunding, mirrorId, clearMirror, verifyPayer, direction, stablecoin, price, priceRounded, roundingAsset, amountFloored, shortfall, fundedBalance, blockingReason, belowMinimum, everAmount, usdtAmount, walletReady, stablecoinNetwork, swapMinimum, swapFee, swapOptions, supportedStablecoinAssets: stablecoinAssets.filter(asset => !background || !config?.funding_networks || config.funding_networks.includes(asset.network)).map(({ symbol, network }) => ({ symbol, network })), seller, askingRate, valid,
    marketPrice, marketRate, marketUsdRate, usdtApprox, everApprox, error: error || refreshError,
    onPrice: changePrice,
    onEver: changeEver,
    onUsdt: changeUsdt,
    onStablecoin: changeStablecoin,
    onStablecoinNetwork: changeStablecoinNetwork,
    onMarketPrice: useMarketPrice,
    onRequest: requestOffer,
  } satisfies SaleTicketState;
</script>


{#if requestingSender}
<dialog bind:this={refundDialog} use:showDialog on:close={() => requestingSender = false} aria-labelledby="refund-title" data-testid="otc-qr-refund">
  <form on:submit|preventDefault={() => {
    if (!refundValid) return;
    refundDialog.close();
    void createOrder(refundAddress);
  }}>
    <h2 id="refund-title">{networkLabel(stablecoinNetwork)} · {stablecoin}</h2>
    <p>{say("Enter the wallet you’ll send from. If you send less than requested, 1Click returns the payment here after network costs.", "Укажите кошелёк, с которого будете платить. При неполной оплате 1Click вернёт средства на этот адрес за вычетом сетевых расходов.")}</p>
    <QrAddressInput network={stablecoinNetwork} label={say("Sender address", "Адрес отправителя")} bind:value={refundAddress} bind:valid={refundValid} />
    <button type="submit" disabled={!refundValid}>{say("Show deposit QR", "Показать QR депозита")}</button>
    <button type="button" on:click={() => refundDialog.close()}>{say("Back", "Назад")}</button>
  </form>
</dialog>
{/if}

<slot {mirror} {fundingId} {closeFunding} {showFunding} {fundingUpdated} {depositPending} {ticket} {offers} {mine} {history} offerError={error || refreshError} onCancel={cancel} />

<style>
  dialog { position: fixed; width: min(400px, 94vw); max-height: 94dvh; margin: auto; padding: 0; box-sizing: border-box; border: 1px solid var(--color-border-strong); border-radius: 22px; background: var(--exchange-card-bg); color: var(--color-text); }
  dialog::backdrop { background: #060910a6; backdrop-filter: blur(4px); }
  form { display: grid; gap: 14px; padding: 26px 22px 20px; text-align: center; }
  h2 { margin: 0; font-size: 23px; }
  p { margin: 0; color: var(--color-text-soft); line-height: 1.5; }
  button { cursor: pointer; border-radius: 10px; padding: 12px; border: 1px solid var(--color-border); background: transparent; color: inherit; }
  button[type="submit"] { background: var(--color-accent); color: #152016; border: none; font-size: 15px; font-weight: 650; }
  button:disabled { opacity: .6; cursor: default; }
</style>
