<script lang="ts">
  import { tick } from "svelte";
  import ExchangeFlowBridge from "../ExchangeFlowBridge.svelte";
  import PaymentMethodPicker from "../PaymentMethodPicker.svelte";
  import { locale } from "$lib/i18n";
  import { networkIcon, assetIcon } from "$lib/icons";
  import type { CryptoNetwork } from "$lib/networks";
  import { otcCopy } from "$lib/otc/copy";
  import type { PaymentMethod } from "$lib/payment-methods";
  import { rate, type Direction, type Trade } from "$lib/otc/service";
  import { type SaleTicketState, type Stablecoin } from "$lib/otc/public-offers";
  import { everFromUsd, offerEver, offerTotal } from "$lib/otc/offer-amount";
  import { formatTokenMarketValue, formatUsdAmount, formatUsdMarketValue, sanitizeDecimalInput } from "$lib/usd-amount";
  import { walletFamily } from "$lib/wallet-execution";
  import { hotkey } from "$lib/shortcuts";
  export let sale: SaleTicketState | null = null;
  export let direction: Direction = "buy";
  export let input = "100";
  export let quote: Trade | null = null;
  export let disabled = false, busy = false;
  export let status = "";
  /** A booking whose outcome is unknown blocks new selections until it is reconciled. */
  export let pendingBooking = false, pendingBookingLocked = false;
  export let onDirection: (direction: Direction) => void;
  export let onEdit: () => void;
  export let onRequest: () => void;
  export let onReview: () => void;
  export let onReconcile: () => void = () => {};
  $: copy = otcCopy($locale);
  $: say = (en: string, ru: string) => $locale === "ru" ? ru : en;
  $: sendAsset = sale ? "EVER" : direction === "buy" ? "USDT" : "EVER";
  $: receiveAsset = sale ? sale.stablecoin : direction === "buy" ? "EVER" : "USDT";
  $: sendValue = sale ? sale.everAmount : input;
  $: receiveValue = sale ? sale.usdtAmount : quote?.terms.output || "";
  let usdMode = false, usdEntry = "", sendFocused = false;
  let touched = false;
  let prevDirection = direction;
  $: if (direction !== prevDirection) { touched = false; prevDirection = direction; }
  $: usdRate = Number(sale?.marketUsdRate || 0);
  $: usdAvailable = !!sale && Number.isFinite(usdRate) && usdRate > 0;
  $: mirrored = !!sale?.mirrorId;
  $: if (usdMode && (!usdAvailable || mirrored)) { usdMode = false; usdEntry = ""; }
  $: usdValue = sale && usdAvailable ? offerTotal(sale.everAmount, sale.marketUsdRate)?.amount || "" : "";
  $: displayedSendValue = sale && usdMode && usdAvailable
    ? sendFocused && usdEntry ? usdEntry : formatUsdAmount(Number(usdValue))
    : sendValue;
  $: sendShort = sale?.shortfall === "ever";
  $: receiveShort = sale?.shortfall === "usdt";
  // A total below the product floor is an error, not a balance warning: the
  // stablecoin amount and the reason are both shown in red right away.
  $: belowMinimum = !!sale?.belowMinimum;
  $: shortfallNote = (asset: "EVER" | "USDT" | "USDC") => {
    const available = sale?.fundedBalance ? say(` — available ${sale.fundedBalance} ${asset}`, ` — доступно ${sale.fundedBalance} ${asset}`) : "";
    return say(`Not enough ${asset} in your wallet${available}. You can still publish the offer.`, `Недостаточно ${asset} на кошельке${available}. Опубликовать предложение всё равно можно.`);
  };
  const stablecoinMethods: PaymentMethod[] = [
    { id: "otc-usdt", name: "Tether", country: "global", currency: "USDT", role: "recipient", kind: "wallet", color: "#26a17b", initials: "USDT", iconUrl: "/icons/assets/usdt.png", p2pQuery: "USDT" },
    { id: "otc-usdc", name: "USD Coin", country: "global", currency: "USDC", role: "recipient", kind: "wallet", color: "#2775ca", initials: "USDC", iconUrl: "/icons/assets/usdc.png", p2pQuery: "USDC" },
  ];
  /** Networks that are known but temporarily disabled for OTC trading. */
  const OTC_COMING_SOON_NETWORKS = new Set(["avalanche-c", "polygon-pos", "aptos"]);
  const networkNames: Record<string, string> = {
    ethereum: "Ethereum (ERC-20)",
    "avalanche-c": "Avalanche C-Chain",
    "polygon-pos": "Polygon PoS",
    "arbitrum-one": "Arbitrum One",
    "bnb-smart-chain": "BNB Smart Chain",
    near: "NEAR",
    solana: "Solana",
    ton: "TON",
    tron: "TRON",
    aptos: "Aptos",
    base: "Base",
    optimism: "Optimism",
    sei: "Sei",
  };
  function makeStablecoinNetworks(assets: SaleTicketState["supportedStablecoinAssets"] = []): CryptoNetwork[] {
    const networks = new Map<string, CryptoNetwork>([["ethereum", {
      id: "ethereum",
      name: networkNames.ethereum,
      currencies: ["USDT", "USDC"],
    }]]);
    for (const asset of assets) {
      const network = networks.get(asset.network) ?? {
        id: asset.network,
        name: networkNames[asset.network] ?? asset.network,
        currencies: [],
      };
      if (!network.currencies.includes(asset.symbol)) network.currencies.push(asset.symbol);
      networks.set(asset.network, network);
    }
    // Inject temporarily-disabled networks so they appear grayed-out in the picker
    // for both USDT and USDC.
    for (const [netId, netName] of [
      ["avalanche-c", networkNames["avalanche-c"]],
      ["polygon-pos", networkNames["polygon-pos"]],
      ["aptos", networkNames["aptos"]],
    ] as [string, string][]) {
      if (!networks.has(netId)) {
        networks.set(netId, { id: netId, name: netName, currencies: ["USDT", "USDC"], comingSoon: true });
      }
    }
    return [...networks.values()];
  }
  let stablecoinPickerOpen = false;
  let stablecoinPickerStage: "currency" | "detail" = "currency";
  $: stablecoinPickerNetworks = makeStablecoinNetworks(sale?.supportedStablecoinAssets);
  $: selectedStablecoinMethod = stablecoinMethods.find((method) => method.currency === sale?.stablecoin) ?? null;
  $: selectedStablecoinNetwork = stablecoinPickerNetworks.find((network) => network.id === sale?.stablecoinNetwork);
  function openStablecoinPicker(stage: "currency" | "detail") {
    if (mirrored && (direction === "sell" || stage === "currency")) return;
    stablecoinPickerStage = stage;
    stablecoinPickerOpen = true;
  }
  function selectStablecoin(method: PaymentMethod, network?: CryptoNetwork) {
    if (!sale || !network || (method.currency !== "USDT" && method.currency !== "USDC")) return;
    if (network.comingSoon || (mirrored && (direction === "sell" || method.currency !== sale.stablecoin))) return;
    const token: Stablecoin = method.currency;
    if (sale.stablecoin !== token) sale.onStablecoin(token);
    if (sale.stablecoinNetwork !== network.id) sale.onStablecoinNetwork(network.id);
    stablecoinPickerOpen = false;
  }
  function changeSend(value: string) {
    touched = true;
    if (sale && usdMode && usdAvailable) {
      const nextUsd = sanitizeDecimalInput(value);
      usdEntry = nextUsd;
      sale.onEver(everFromUsd(nextUsd, sale.marketUsdRate)?.amount || "");
      return;
    }
    if (sale) sale.onEver(value);
    else { input=value; onEdit(); }
  }
  function focusSend(event: FocusEvent) {
    sendFocused = true;
    (event.currentTarget as HTMLInputElement).select();
  }
  function blurSend() { sendFocused = false; usdEntry = ""; }
  function toggleUsd() {
    if (!usdAvailable) return;
    usdMode = !usdMode;
    usdEntry = "";
    void tick().then(() => document.getElementById("otc-input")?.focus());
  }
  // The two amount legs stay independent: the market insert buttons turn the
  // readonly conversion hint of the empty leg into its actual value.
  $: marketEverValue = sale && !sale.everAmount && !!sale.usdtAmount && sale.marketRate
    ? offerEver(sale.usdtAmount, sale.marketRate)?.amount || ""
    : "";
  $: marketUsdtValue = sale && !sale.usdtAmount && !!sale.everAmount && sale.marketRate
    ? offerTotal(sale.everAmount, sale.marketRate)?.amount || ""
    : "";
  function insertMarketEver() {
    if (!marketEverValue) return;
    touched = true;
    usdEntry = "";
    sale?.onEver(marketEverValue);
  }
  function insertMarketUsdt() {
    if (!marketUsdtValue) return;
    touched = true;
    sale?.onUsdt(marketUsdtValue);
  }
  $: maxBalance = Number(sale?.fundedBalance || 0) > 0 ? sale?.fundedBalance || "" : "";
  // The funded leg is the one the trader pays: EVER when selling, the
  // stablecoin total when buying.
  $: everMaxActive = !!maxBalance && direction === "sell" && Number(sale?.everAmount) === Number(maxBalance);
  $: stablecoinMaxActive = !!maxBalance && direction === "buy" && Number(sale?.usdtAmount) === Number(maxBalance);
  function applyMax() {
    touched = true;
    if (!sale || !maxBalance) return;
    usdEntry = "";
    const currentlyMax = direction === "sell" ? everMaxActive : stablecoinMaxActive;
    const value = currentlyMax ? "" : maxBalance;
    if (direction === "sell") {
      sale.onEver(value);
      // Keep the two legs in sync at the market rate, just like the ≈ buttons:
      // using the whole EVER balance also fills the USDT total it buys/sells.
      if (value && sale.marketRate) {
        const total = offerTotal(value, sale.marketRate)?.amount;
        if (total) sale.onUsdt(total);
      }
    } else {
      sale.onUsdt(value);
      if (value && sale.marketRate) {
        const ever = offerEver(value, sale.marketRate)?.amount;
        if (ever) sale.onEver(ever);
      }
    }
  }
  function changeReceive(value: string) { touched = true; sale?.onUsdt(value); }
  $: walletNetworkLabel = sale ? (networkNames[sale.stablecoinNetwork] ?? sale.stablecoinNetwork) : "";
  $: offerAction = !sale?.seller
    ? say("Connect EVER Wallet to publish", "Подключить EVER Wallet для публикации")
    : !sale.walletReady
      ? say(`Connect ${walletNetworkLabel} wallet`, `Подключить кошелёк ${walletNetworkLabel}`)
      : sale.verifyPayer ? say("Verify payment wallet", "Подтвердить кошелёк оплаты")
      : sale.background ? say("Review deposit", "Проверить депозит")
      : say("Publish offer", "Опубликовать предложение");
  $: everHint = sale && !sale.everAmount && !usdMode && sale.everApprox ? `≈ ${sale.everApprox}` : "";
  $: usdtHint = sale && !sale.usdtAmount && sale.usdtApprox ? `≈ ${sale.usdtApprox}` : "—";
  // Every cross-network offer has an Ethereum leg, so it is swapped inside by
  // NEAR Intents. Below the measured floor that swap cannot be built at all.

</script>
{#snippet asset(asset: string)}
  {@const networkName = asset === "EVER" ? "Everscale" : "Ethereum"}
  <div class="assetIdentity">
    <span class="assetMain"><span class="assetAvatar" aria-hidden="true"><img src={asset === "EVER" ? "/icons/assets/ever.svg" : "/icons/assets/usdt.png"} alt="" width="28" height="28" /></span><span class="assetText"><strong>{asset}</strong></span></span>
    <span class="assetNetwork"><span class="assetDot" aria-hidden="true"><img src={networkIcon(networkName)} alt="" width="18" height="18" /></span><span class="assetCopy"><strong>{networkName}</strong></span></span>
  </div>
{/snippet}
{#snippet shortfallMark(asset: "EVER" | "USDT" | "USDC")}
  <button type="button" class="shortfallMark" data-testid="otc-shortfall-warning" data-tooltip={shortfallNote(asset)} aria-label={shortfallNote(asset)}>
    <svg width="20" height="20" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path d="M12 9V14" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" />
      <path d="M12.0001 21.4093H5.94005C2.47005 21.4093 1.02005 18.9293 2.70005 15.8993L5.82006 10.2793L8.76006 4.9993C10.5401 1.7893 13.4601 1.7893 15.2401 4.9993L18.1801 10.2893L21.3001 15.9093C22.9801 18.9393 21.5201 21.4193 18.0601 21.4193H12.0001V21.4093Z" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" />
      <path d="M11.9945 17H12.0035" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" />
    </svg>
  </button>
{/snippet}
<svelte:window on:keydown={() => {}} />
<form class="bridgeForm" on:submit|preventDefault={() => sale ? sale.onRequest() : quote ? onReview() : onRequest()}>
  <div class="ticketHead">
    <div class="sideTabs" class:selling={direction === "sell"} role="group" aria-label="Trade direction"><button type="button" disabled={busy} class:active={direction === "buy"} aria-pressed={direction === "buy"} use:hotkey={{ keys: "shift+b", allowInInputs: true }} on:click={() => { onDirection("buy"); }}>{say("Buy EVER", "Купить EVER")}</button><button type="button" disabled={busy} class:active={direction === "sell"} aria-pressed={direction === "sell"} use:hotkey={{ keys: "shift+s", allowInInputs: true }} on:click={() => { onDirection("sell"); }}>{say("Sell EVER", "Продать EVER")}</button></div>
  </div>
  {#if sale?.mirrorId}
    <div class="mirror" data-testid="otc-mirror">
      <span title={sale.mirrorId}>{say("Mirror order", "Зеркальный ордер")} · #{sale.mirrorId.slice(0,8)}</span>
      <button type="button" disabled={busy} on:click={sale.clearMirror}>{say("Clear", "Отвязать")}</button>
    </div>
  {/if}
  <div class="moneyStack">
  <div class="moneyPanel exchangeMoneyPanel"><div class="panelTop">{@render asset(sendAsset)}</div><div class="panelCopy"><label for="otc-input">{sale ? direction === "buy" ? say(usdMode ? "Buy amount · USD" : "Buy amount · EVER", usdMode ? "Количество к покупке · USD" : "Количество к покупке · EVER") : say(usdMode ? "Sell amount · USD" : "Sell amount · EVER", usdMode ? "Количество к продаже · USD" : "Количество к продаже · EVER") : say(`You send · ${sendAsset} on ${sendAsset === "EVER" ? "Everscale" : "Ethereum"}`, `Вы отправляете · ${sendAsset} · ${sendAsset === "EVER" ? "Everscale" : "Ethereum"}`)}</label><div class="amountRow"><input id="otc-input" class="amountInput" class:shortfall={sendShort} type="text" inputmode="decimal" autocomplete="off" spellcheck="false" readonly={mirrored} value={displayedSendValue} placeholder={everHint} data-testid={sale ? "otc-offer-ever" : undefined} disabled={busy} on:input={(event) => changeSend(event.currentTarget.value)} on:focus={focusSend} on:blur={blurSend} />{#if sendShort}{@render shortfallMark("EVER")}{/if}</div>{#if sale}<div class="marketMeta"><span class="marketValue" data-testid="otc-market-value" aria-label={usdMode && usdAvailable ? say("Approximate EVER amount", "Примерная сумма в EVER") : say("Approximate USD market value", "Примерная рыночная стоимость в долларах")}>{usdMode && usdAvailable ? formatTokenMarketValue(Number(sale.everAmount), "EVER") : formatUsdMarketValue(Number(usdValue))}</span><button type="button" class="usdToggle marketInsert" data-testid="otc-market-insert-ever" disabled={!marketEverValue || busy} title={say("Insert EVER for the total entered below at the market price", "Подставить EVER по рыночному курсу к сумме ниже")} aria-label={say("Insert EVER at the market price", "Подставить EVER по рыночному курсу")} on:click={insertMarketEver}>≈ EVER</button><button type="button" class="usdToggle" class:usdToggleActive={usdMode} aria-pressed={usdMode} disabled={mirrored || !usdAvailable || busy} title={say("Switch amount between USD and EVER", "Переключить сумму между USD и EVER")} aria-label={say("Switch amount between USD and EVER", "Переключить сумму между USD и EVER")} use:hotkey={{ keys: "shift+$", allowInInputs: true }} on:click={toggleUsd}>USD</button>{#if !mirrored && maxBalance && direction === "sell"}<button type="button" class="usdToggle" class:usdToggleActive={everMaxActive} data-testid="otc-amount-max" aria-pressed={everMaxActive} disabled={busy} title={everMaxActive ? say("Clear the amount", "Сбросить сумму") : say("Use the whole available balance", "Внести весь доступный баланс")} aria-label={everMaxActive ? say("Clear the amount", "Сбросить сумму") : say("Use the whole available balance", "Внести весь доступный баланс")} use:hotkey={{ keys: "shift+*", allowInInputs: true }} on:click={applyMax}>{say("Max", "Макс")}</button>{/if}</div>{/if}</div></div>
  <ExchangeFlowBridge overlay reversed={direction === "sell"} onSwap={() => { if (!busy) onDirection(direction === "buy" ? "sell" : "buy"); }} label={`${copy.buy} / ${copy.sell}`} />
  <div class="moneyPanel exchangeMoneyPanel"><div class="panelTop">{#if sale}<div class="methodControls">
    <button type="button" class="methodTrigger" disabled={mirrored} data-tooltip={`${sale.stablecoin} · ${selectedStablecoinMethod?.name ?? sale.stablecoin}`} aria-haspopup="dialog" aria-label={say(`Select recipient asset: ${sale.stablecoin}`, `Выбрать актив получения: ${sale.stablecoin}`)} use:hotkey={{ keys: "shift+t", allowInInputs: true }} on:click={() => openStablecoinPicker("currency")}>
      <span class="methodAvatar" aria-hidden="true"><img src={sale.stablecoin === "USDC" ? "/icons/assets/usdc.png" : "/icons/assets/usdt.png"} alt="" width="28" height="28" /></span>
      <span class="methodText methodTextAsset"><strong>{sale.stablecoin}</strong></span>
      <svg width="15" height="15" viewBox="0 0 16 16" fill="none" aria-hidden="true"><path d="m4 6 4 4 4-4" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" /></svg>
    </button>
    <div class="networkControl"><button type="button" class="networkButton" disabled={mirrored && direction === "sell"} aria-haspopup="dialog" aria-label={say(`Select recipient network: ${selectedStablecoinNetwork?.name ?? sale.stablecoinNetwork}`, `Выбрать сеть получения: ${selectedStablecoinNetwork?.name ?? sale.stablecoinNetwork}`)} title={selectedStablecoinNetwork?.name ?? sale.stablecoinNetwork} use:hotkey={{ keys: "shift+c", allowInInputs: true }} on:click={() => openStablecoinPicker("detail")}>
      <span class="networkDot" aria-hidden="true"><img src={networkIcon(selectedStablecoinNetwork?.name ?? sale.stablecoinNetwork)} alt="" width="18" height="18" loading="lazy" decoding="async" /></span>
      <span class="networkCopy"><span class="networkName">{selectedStablecoinNetwork?.name ?? sale.stablecoinNetwork}</span></span>
      <svg class="networkChevron" width="14" height="14" viewBox="0 0 16 16" fill="none" aria-hidden="true"><path d="m4 6 4 4 4-4" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" /></svg>
    </button></div>
  </div>{:else}{@render asset(receiveAsset)}{/if}</div><div class="panelCopy"><label for="otc-receive">{sale ? direction === "buy" ? say(`Total to pay · ${sale.stablecoin}`, `Всего к оплате · ${sale.stablecoin}`) : say(`Total to receive · ${sale.stablecoin}`, `Всего к получению · ${sale.stablecoin}`) : say(`You receive · ${receiveAsset} on ${receiveAsset === "EVER" ? "Everscale" : "Ethereum"}`, `Вы получаете · ${receiveAsset} · ${receiveAsset === "EVER" ? "Everscale" : "Ethereum"}`)}</label><div class="amountRow"><input id="otc-receive" class="amountInput amountOutput" class:shortfall={receiveShort} class:blocked={belowMinimum} readonly={!sale || mirrored} value={receiveValue} data-testid={sale ? "otc-offer-usdt" : undefined} disabled={busy} inputmode="decimal" autocomplete="off" on:input={(event) => changeReceive(event.currentTarget.value)} placeholder={usdtHint} />{#if receiveShort}{@render shortfallMark(sale?.stablecoin || "USDT")}{/if}</div>{#if sale}<div class="marketMeta marketMetaEnd">{#if !mirrored && maxBalance && direction === "buy"}<button type="button" class="usdToggle" class:usdToggleActive={stablecoinMaxActive} data-testid="otc-stablecoin-max" aria-pressed={stablecoinMaxActive} disabled={busy} title={stablecoinMaxActive ? say("Clear the amount", "Сбросить сумму") : say("Use the whole available balance", "Внести весь доступный баланс")} aria-label={stablecoinMaxActive ? say("Clear the amount", "Сбросить сумму") : say("Use the whole available balance", "Внести весь доступный баланс")} use:hotkey={{ keys: "shift+*", allowInInputs: true }} on:click={applyMax}>{say("Max", "Макс")}</button>{/if}<button type="button" class="usdToggle marketInsert" data-testid="otc-market-insert-usdt" disabled={!marketUsdtValue || busy} title={say(`Insert ${sale.stablecoin} for the EVER amount above at the market price`, `Подставить ${sale.stablecoin} по рыночному курсу к сумме EVER выше`)} aria-label={say(`Insert ${sale.stablecoin} at the market price`, `Подставить ${sale.stablecoin} по рыночному курсу`)} on:click={insertMarketUsdt}>≈ {sale.stablecoin}</button></div>{/if}</div></div>
  </div>
  <div class="moneyPanel exchangeMoneyPanel pricePanel">
    <div class="panelTop">
      <div class="assetIdentity">
        <span class="assetMain">
          <span class="assetAvatar" aria-hidden="true"><img src={assetIcon(sale?.stablecoin || "USDT")} alt="" width="28" height="28" /></span>
          <span class="assetText"><strong>{sale?.stablecoin || "USDT"}</strong></span>
        </span>
        {#if sale}
          <button type="button" class="marketPriceToggle" aria-pressed={sale.marketPrice} disabled={busy || mirrored || !sale.marketRate} title={say("Market price", "Рыночная цена")} aria-label={say("Market price", "Рыночная цена")} on:click={() => sale.onMarketPrice(!sale.marketPrice)}>
            <span class="marketPriceLabel">{say("Market price", "Рыночная цена")}</span>
            <span class="iosSwitch" class:iosSwitchOn={sale.marketPrice} aria-hidden="true"><i></i></span>
          </button>
        {/if}
      </div>
    </div>
    <div class="panelCopy">
      <label for="otc-offer-price">{copy.price} · {sale?.stablecoin || "USDT"} / EVER</label>
      <div class="amountRow">
        <input id="otc-offer-price" class="amountInput" aria-label={copy.price} readonly={!sale || mirrored || sale.marketPrice} value={sale ? sale.price : quote ? rate(quote.terms) : "—"} data-testid={sale ? "otc-offer-price" : undefined} disabled={busy} inputmode="decimal" autocomplete="off" spellcheck="false" placeholder="—" on:input={(event) => sale?.onPrice(event.currentTarget.value)} />
      </div>
    </div>
  </div>
  {#if sale}
    {#if sale.priceRounded}<p class="priceHint">{sale.roundingAsset === "EVER" ? say("The EVER amount is rounded down to 9 decimals. Review the exact amounts before publishing.", "Сумма EVER округлена вниз до 9 знаков. Проверьте точные суммы перед публикацией.") : say(`The total is rounded down to 6 ${sale.stablecoin} decimal places. Review the exact amount before publishing.`, `Общая сумма округлена вниз до 6 знаков ${sale.stablecoin}. Проверьте точную сумму перед публикацией.`)}</p>{/if}
    {#if sale.amountFloored}<p class="priceHint">{sale.amountFloored === "EVER" ? say("EVER has 9 decimals, so the extra digits you typed were dropped. Review the exact amount before publishing.", "У EVER 9 знаков после запятой, лишние введённые цифры отброшены. Проверьте точную сумму перед публикацией.") : say(`${sale.stablecoin} has 6 decimals, so the extra digits you typed were dropped. Review the exact amount before publishing.`, `У ${sale.stablecoin} 6 знаков после запятой, лишние введённые цифры отброшены. Проверьте точную сумму перед публикацией.`)}</p>{/if}
  {/if}
  {#if quote}<p class="priceHint">{say("Quote expires", "Котировка истекает")}: {quote.terms.quote_by}</p>{/if}
  {#if status}<p class="priceHint" id="otc-ticket-status" role="status">{status}</p>{/if}
  {#if sale && sale.blockingReason && touched && (sale.seller || sale.belowMinimum)}<p class="priceHint blockingHint" role="alert" data-testid="otc-offer-blocked">{sale.blockingReason}</p>{/if}
  {#if pendingBooking}<p class="priceHint" role="status">{say("The original booking is awaiting its decision. Another selection is blocked.", "Ожидается решение по исходной сделке. Другое бронирование заблокировано.")}</p><button type="button" class="reconcileButton" disabled={busy || pendingBookingLocked} on:click={onReconcile}>{say("Reconcile original booking", "Проверить исходное бронирование")}</button>{/if}
  <button aria-describedby={status ? "otc-ticket-status" : undefined} class="cta" type="submit" use:hotkey={{ keys: "shift+enter", allowInInputs: true }} disabled={busy || (sale ? !!sale.seller && sale.walletReady && !sale.valid : disabled)} data-testid={sale ? sale.seller && sale.walletReady ? "otc-publish-offer" : "otc-connect-offer" : "otc-review"}>{sale ? offerAction : quote ? say("Review fixed quote", "Проверить котировку") : say("Request exact quote", "Запросить котировку")}<span aria-hidden="true">↗</span></button>
</form>
{#if sale}<PaymentMethodPicker open={stablecoinPickerOpen} title={stablecoinPickerStage === "detail" ? say(`Choose ${sale.stablecoin} network`, `Выберите сеть для ${sale.stablecoin}`) : say("Choose token", "Выберите токен")} role="recipient" networks={stablecoinPickerNetworks} paymentMethods={stablecoinMethods} selected={selectedStablecoinMethod} selectedNetwork={selectedStablecoinNetwork} initialStage={stablecoinPickerStage} initialCurrency={sale.stablecoin} onClose={() => stablecoinPickerOpen = false} onSelect={selectStablecoin} />{/if}

<style>
  .mirror { display: flex; align-items: center; justify-content: space-between; padding: 8px 12px; background: var(--color-panel); border-radius: 10px; font-size: 13px; }
  .mirror button { color: var(--color-accent-text); background: transparent; border: 0; cursor: pointer; }

  .reconcileButton { width:100%; min-height:44px; margin:8px 0 12px; padding:8px 12px; border:1px solid var(--color-border); border-radius:8px; background:var(--color-panel); color:inherit; font-size:13px; }
  .reconcileButton:disabled { opacity:.45; cursor:default; }
  .bridgeForm { display: flex; flex: 1; flex-direction: column; min-width: 0; padding: 0 var(--otc-panel-padding, 20px) 16px; }
  .ticketHead { position: relative; display: flex; align-items: center; gap: 8px; margin-bottom: 12px; padding-top: 2px; }
  .sideTabs { --side-buy: var(--otc-buy, var(--color-accent-strong)); --side-sell: var(--otc-sell, var(--color-danger)); position: relative; isolation: isolate; display: flex; flex: 1; min-width: 0; gap: 4px; padding: 4px; border-radius: 12px; background: var(--color-panel); }
  .sideTabs::before { position: absolute; z-index: -1; inset: 4px auto 4px 4px; width: calc(50% - 6px); border-radius: 9px; background-image: linear-gradient(90deg, var(--side-buy) 0 40%, #e6d94c 46%, #f0a34d 52%, var(--side-sell) 58% 100%); background-position: 0% 50%; background-size: 300% 100%; content: ""; transition: transform .32s cubic-bezier(.22, 1, .36, 1), background-position .5s ease; }
  .sideTabs.selling::before { background-position: 100% 50%; transform: translateX(calc(100% + 4px)); }
  .sideTabs button { flex: 1; min-width: 0; min-height: 40px; padding: 8px 4px; border-radius: 9px; color: var(--color-text-soft); font-size: 13px; font-weight: 650; line-height: 1.5; transition: color .2s ease; }
  .sideTabs button.active { color: #152016; }
  .sideTabs.selling button.active { color: var(--color-text-invert); }
  .pricePanel { margin-top: 6px; }
  .priceToken { flex: 0 0 auto; font-family: var(--font-mono); font-size: 12px; }
  .marketPriceToggle { display: inline-flex; align-items: center; gap: 8px; min-height: 30px; padding: 4px 8px; border: 0; border-radius: 8px; background: transparent; color: var(--color-text-soft); font-size: 11px; font-weight: 650; white-space: nowrap; }
  .marketPriceToggle:disabled { opacity: .5; cursor: default; }
  .marketPriceLabel { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .iosSwitch { display: inline-flex; width: 34px; height: 20px; flex: 0 0 34px; align-items: center; padding: 2px; border-radius: 999px; background: #a5a5a5; transition: background 180ms ease; }
  .iosSwitch i { width: 16px; height: 16px; border-radius: 50%; background: white; box-shadow: 0 1px 3px rgba(0, 0, 0, 0.22); transition: transform 180ms ease; }
  .iosSwitchOn { background: var(--color-accent); }
  .iosSwitchOn i { transform: translateX(14px); }
  .moneyPanel .amountInput::placeholder { color: var(--color-text-soft); font-size: 20px; letter-spacing: -.02em; opacity: .55; }
  .priceHint { margin: 6px 0 12px; color: var(--color-text-soft); font-size: 12px; line-height: 1.6; overflow-wrap: anywhere; }
  .intentLabel { margin: 0 0 8px; color: var(--color-text-soft); font-family: var(--font-mono); font-size: 12px; font-weight: 400; letter-spacing: .04em; text-transform: uppercase; }
  .intentLabel span::before { display: inline-block; width: 5px; height: 5px; margin-right: 8px; border-radius: 50%; background: var(--color-danger); content: ""; vertical-align: 2px; }
  .receiveLabel span::before { background: var(--color-accent-strong); }
  .moneyStack { position: relative; display: flex; flex-direction: column; gap: 6px; }
  .moneyPanel { display: grid; flex: 0 0 auto; grid-template-columns: minmax(0, 1fr); min-height: 0; gap: 6px; padding: 10px; border: 1px solid var(--exchange-field-border); border-radius: 7px; background: var(--exchange-field-bg); }
  .panelTop { display: flex; width: 100%; align-items: stretch; justify-content: space-between; gap: 12px; }
  .panelTop > :first-child { flex: 1 1 auto; width: 100%; min-width: 0; }
  .moneyPanel:focus-within { border-width: 1px; border-color: var(--exchange-field-border); outline: none; }
  .moneyPanel .panelCopy { display: grid; flex: none; width: 100%; grid-template-rows: 34px; gap: 2px; }
  .moneyPanel .amountInput { min-height: 34px; height: 34px; padding: 0; font-size: 28px; line-height: 1.15; letter-spacing: -.04em; }
  .moneyPanel .amountRow { display: flex; min-width: 0; align-items: center; gap: 6px; }
  .marketMetaEnd { justify-content: flex-end; }
  .marketInsert { letter-spacing: .01em; }
  .moneyPanel .amountRow .amountInput { width: auto; flex: 1 1 auto; min-width: 0; }
  .moneyPanel .amountInput.shortfall { color: var(--color-warn); }
  .moneyPanel .amountInput.blocked { color: var(--color-danger); }
  .shortfallMark { display: grid; width: 20px; height: 20px; flex: 0 0 auto; place-items: center; border: 0; padding: 0; background: transparent; color: var(--color-warn); }
  .assetIdentity { display: flex; width: 100%; min-width: 0; align-items: center; justify-content: space-between; gap: 8px; padding: 4px 8px; overflow: hidden; border: 1px solid var(--exchange-asset-border); border-radius: 5px; background: var(--exchange-asset-bg); }
  .assetMain { display: flex; min-width: 0; flex: 1 1 auto; align-items: center; gap: 7px; min-height: 40px; padding: 5px 7px 5px 6px; }
  .assetAvatar { display: grid; flex: 0 0 auto; width: 28px; height: 28px; place-items: center; overflow: hidden; border-radius: 50%; }
  .assetAvatar img { display: block; width: 20px; height: 20px; border-radius: 50%; object-fit: contain; }
  .assetText { min-width: 0; }
  .assetText strong { color: var(--color-text); font-size: 14px; font-weight: 650; line-height: 1.2; }
  .assetNetwork { display: flex; flex: 0 0 auto; align-items: center; gap: 7px; min-height: 40px; padding: 5px 7px; border-left: 1px solid var(--exchange-asset-border); }
  .assetDot { display: grid; flex: 0 0 auto; width: 18px; height: 18px; place-items: center; overflow: hidden; border-radius: 50%; }
  .assetDot img { display: block; width: 100%; height: 100%; object-fit: contain; }
  .assetCopy { min-width: 0; }
  .assetCopy strong { color: #344235; font-size: 12px; font-weight: 700; line-height: 1; }
  :global(html[data-theme="dark"]) .assetCopy strong { color: var(--color-text); }
  .blockingHint { color: var(--color-danger); }
  .methodControls { position: relative; z-index: 4; display: flex; width: 100%; max-width: none; min-width: 0; align-items: stretch; justify-content: flex-start; gap: 0; overflow: hidden; border: 1px solid var(--exchange-asset-border); border-radius: 5px; background: var(--exchange-asset-bg); }
  .exchangeMoneyPanel .methodControls { width: 100%; max-width: none; justify-content: flex-start; }
  .methodTrigger { display: flex; width: auto; min-width: 0; min-height: 44px; flex: 1 1 auto; align-items: center; gap: 7px; padding: 6px 8px 6px 6px; border: 0; border-radius: 0; background: transparent; text-align: left; }
  .methodTrigger:hover { background: color-mix(in srgb, var(--exchange-asset-bg) 80%, var(--color-paper)); }
  .methodTrigger:focus-visible, .networkButton:focus-visible { outline: var(--focus-ring-width) solid var(--color-focus); outline-offset: calc(-1 * var(--focus-ring-width)); }
  .methodAvatar { display: grid; width: 28px; height: 28px; flex: 0 0 auto; place-items: center; overflow: hidden; border-radius: 50%; }
  .methodAvatar img { display: block; width: 20px; height: 20px; object-fit: contain; border-radius: 50%; }
  .methodText { min-width: 0; }
  .methodText strong { color: var(--color-text); font-size: 14px; font-weight: 650; line-height: 1.2; }
  .methodTextAsset strong { font-weight: 850; }
  .networkControl { position: relative; z-index: 6; display: flex; min-width: 0; flex: 0 1 auto; align-items: stretch; margin-top: 0; border-left: 1px solid var(--exchange-asset-border); }
  .networkButton { display: inline-flex; min-width: 0; min-height: 44px; flex: 1 1 auto; align-items: center; gap: 7px; padding: 6px 8px; border: 0; border-radius: 0; background: transparent; color: var(--color-text-soft); text-align: left; }
  .networkButton:hover { background: transparent; }
  .networkDot { display: grid; width: 18px; height: 18px; flex: 0 0 auto; place-items: center; overflow: hidden; border-radius: 50%; }
  .networkDot img { display: block; width: 100%; height: 100%; object-fit: contain; }
  .networkCopy { display: flex; min-width: 0; align-items: center; gap: 4px; white-space: nowrap; }
  .networkName { overflow: hidden; font-size: 12px; font-weight: 600; line-height: 1; text-overflow: ellipsis; }
  .networkChevron { flex: 0 0 auto; color: var(--color-text-faint); }
  .cta { display: flex; width: 100%; min-height: 50px; align-items: center; justify-content: space-between; gap: 12px; margin-top: 20px; padding: 12px 16px; border: 1px solid var(--color-accent-strong); border-radius: 5px; background: var(--color-accent); color: #152016; font-size: 13px; font-weight: 750; line-height: 1.5; text-align: left; transition: background .18s ease, opacity .18s ease; }
  .cta:hover:not(:disabled) { background: color-mix(in srgb, var(--color-accent) 82%, #fff); }
  .cta span { flex: 0 0 auto; font-size: 18px; }
  .cta:disabled { opacity: .45; cursor: default; }
  button:focus-visible, .priceFieldRow:focus-within { outline: var(--focus-ring-width) solid var(--color-focus); outline-offset: 2px; }
  @media (max-width: 640px) { .moneyPanel .amountInput { font-size: 28px; } .sideTabs button { min-height: 44px; } }
  /* On the desktop grid the ticket card is stretched to the chart height, so the
     call to action sits at the bottom instead of floating under the fields. */
  @media (prefers-reduced-motion: reduce) { .sideTabs::before, .sideTabs button, .cta { transition: none; } }
</style>
