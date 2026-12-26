<script lang="ts">
  import { onMount, tick } from "svelte";
  import { locale } from "$lib/i18n";
  import { proposalDirection } from "$lib/otc/terminal";
  import { request, type Config, type Direction, type Proposal, type WalletBalance } from "$lib/otc/service";
  import { saleRate, compareOfferRates, offerDirection, offerOwner, offerStablecoin, p2pFeeSplit, balanceUnits, offerShortfall, type PublicOffer } from "$lib/otc/public-offers";
  import { identiconDataUri } from "$lib/otc/identicon";
  import { requestWalletConnection, walletDialogMode } from "$lib/wallet-dialog";
  import { paymentUsesWalletConnect, connectedWalletAddress, destinationAddressFor, isValidWalletAddress, preferredDestinationAsset } from "$lib/wallet-address";
  import type { ConnectedWallet, WalletFamily } from "$lib/wallet-execution";
  import WalletAml from "../WalletAml.svelte";
  import { networkLabel } from "$lib/otc/network";
  import { networkIcon } from "$lib/icons";
import { otcNetworkAllowed, p2pCompatibleSources } from "$lib/otc/p2p";
  import { isEverscaleAddress } from "$lib/everscale-wallet";
  export let publicOffers: PublicOffer[] = [], ownIds: string[] = [];
  export let depositPending = false;
  export let onMirror: (offer: PublicOffer) => void = () => {};
  export let onCancel: (id: string) => void = () => {};
  export let onAccept: (id: string, destination?: {
    stablecoin_network?: string;
    stablecoin_asset_id?: string | null;
    stablecoin_address?: string;
    /** Source the payer intends to spend; stored so a reload keeps the route. */
    payment_walletconnect?: boolean;
    payment_source?: string;
    payment_source_asset_id?: string;
    /** EVER address that receives a sell offer's payout. */
    taker_ever?: string;
  }, paymentSource?: string) => void = () => {};
  export let busy = false, compact = false, showEmpty = true;
  export let viewSide: "all" | "buy" | "sell" = "all";
  export let dialogOnly = false;
  export let testId = "otc-public-offer";
  export let config: Config | null;
  /** Display-only balance reads for the signed-in trader; a gap simply warns nothing. */
  export let balances: WalletBalance[] = [];
  /** The trader's verified EVM address, offered as the default stablecoin recipient. */
  export let evmAddress = "";
  /** The trader's verified EVER address, offered as the default sell-offer payout. */
  export let everAddress = "";
  /** Connected browser wallets, reused for the receiving network and address. */
  export let wallets: Partial<Record<WalletFamily, ConnectedWallet>> = {};
  export let listings: Proposal[] = [];
  export let selectedId = "";
  export let onSelect: (proposal: Proposal, direction: Direction) => void;
  let selectedOffer: PublicOffer | null = null;
  let dialog: HTMLDialogElement;
  let copied = "";
  type DestinationAsset = { symbol: "USDT" | "USDC"; network: string; asset_id: string };
  let buyDestinationAssets: DestinationAsset[] = [];
  let destinationAssets: DestinationAsset[] | undefined;
  type PaymentSource = { asset: string; symbol: "USDT" | "USDC"; network: string; asset_id: string; destination_asset_ids: string[] };
  let paymentSourceAssets: PaymentSource[] = [];
  let paymentSourceAsset = "";
  let destinationAssetId = "";
  $: offerToken = selectedOffer ? offerStablecoin(selectedOffer) : "USDT";
  $: buyDestinationNetworks = buyDestinations(selectedOffer, destinationAssets, paymentSourceAssets, buyDestinationAssets);
  $: selectedBuyDestination = buyDestinationNetworks.find(asset => asset.asset_id === destinationAssetId)
    || buyDestinationNetworks.find(asset => asset.network === "ethereum")
    || buyDestinationNetworks[0]
    || null;
  $: destinationNetwork = selectedBuyDestination?.network || "ethereum";
  let destinationAddress = "";
  let everPayoutAddress = "";
  let destinationAssetsError = "";
  // The balance check includes known fees. A cross-network route is priced at acceptance.
  $: takerSide = selectedOffer ? offerDirection(selectedOffer) : "sell";
  $: takerPaysToken = takerSide === "sell";
  $: takerSymbol = selectedOffer && takerPaysToken ? offerStablecoin(selectedOffer) : "EVER";
  $: takerAmount = selectedOffer ? (takerPaysToken ? takerFee?.basis ?? selectedOffer.terms.usdt_amount : selectedOffer.terms.ever_amount) : "";
  $: takerPrecision = takerPaysToken ? 6 : 9;
  // The taker of a sell offer pays the stablecoin leg, so it can come from any
  // source network the provider can route to the seller's receiving network.
  $: paymentDestinationId = selectedOffer
    ? selectedOffer.terms.stablecoin_asset_id
      || (destinationAssets || buyDestinationAssets).find(asset => asset.symbol === offerToken && asset.network === (selectedOffer?.terms.stablecoin_network || "ethereum"))?.asset_id
      || ""
    : "";
  $: paymentNetworks = selectedOffer && takerPaysToken
    ? p2pCompatibleSources(paymentSourceAssets, paymentDestinationId).filter(asset => asset.symbol === offerToken)
    : [];
  $: selectedPaymentSource = paymentNetworks.find(asset => asset.asset === paymentSourceAsset)
    || paymentNetworks.find(asset => asset.network === (selectedOffer?.terms.stablecoin_network || "ethereum"))
    || paymentNetworks[0]
    || null;
  $: crossNetwork = selectedOffer && (takerPaysToken ? selectedPaymentSource?.network || "ethereum" : destinationNetwork)
    !== (selectedOffer.terms.stablecoin_network || "ethereum");
  $: paymentWalletConnect = takerPaysToken && paymentUsesWalletConnect(selectedPaymentSource?.network || "ethereum", wallets, evmAddress);
  $: makerPolicy = selectedOffer?.terms.fee_policy;
  $: connectionFeeUnits = takerPaysToken
    ? (paymentWalletConnect ? config?.p2p_fee?.connection_fee_units : "0")
    : (makerPolicy?.payment_walletconnect ? makerPolicy.connection_fee_units : "0");
  $: takerFee = selectedOffer ? p2pFeeSplit(selectedOffer.terms.usdt_amount, connectionFeeUnits) : null;
  $: takerNetwork = takerPaysToken
    ? (selectedPaymentSource ? networkLabel(selectedPaymentSource.network) : "Ethereum")
    : "Everscale";
  $: takerAvailable = balances.find(balance => balance.symbol === takerSymbol && balance.state === "ok" && balance.network === takerNetwork)?.amount ?? null;
  $: takerShort = !!selectedOffer && offerShortfall(balanceUnits(takerAmount, takerPrecision), balanceUnits(takerAvailable, takerPrecision));
  /** Address of the connected wallet that can receive on this network, if any. */
  const connectedAddress = (network: string) => connectedWalletAddress(network, wallets);
  function buyDestinations(
    offer: PublicOffer | null,
    destinations: DestinationAsset[] | undefined,
    sources: PaymentSource[],
    legacyDestinations: DestinationAsset[],
  ): DestinationAsset[] {
    if (!offer || offerDirection(offer) !== "buy") return [];
    const symbol = offerStablecoin(offer);
    if (!destinations) return legacyDestinations.filter(asset => asset.symbol === symbol);
    const sourceId = offer.terms.stablecoin_asset_id;
    const source = sourceId
      ? sources.find(asset => asset.asset_id === sourceId)
      : sources.find(asset => asset.symbol === symbol && asset.network === (offer.terms.stablecoin_network || "ethereum"));
    return destinations.filter(asset => asset.symbol === symbol && source?.destination_asset_ids.includes(asset.asset_id));
  }
  function preferredDestination(offer: PublicOffer) {
    return preferredDestinationAsset(
      buyDestinations(offer, destinationAssets, paymentSourceAssets, buyDestinationAssets),
      offerStablecoin(offer),
      wallets,
    );
  }
  $: destinationValid = !!selectedBuyDestination && isValidWalletAddress(destinationNetwork, destinationAddress.trim());
  // The taker of a sell offer receives EVER without signing that leg, so a
  // typed address is enough when no EVER wallet is connected or verified.
  $: everPayoutValid = isEverscaleAddress(everPayoutAddress.trim());
  $: destinationAddress = destinationAddressFor(destinationNetwork, wallets, evmAddress);
  let choosingWallet = false;
  function chooseDestination(assetId: string, network: string) {
    destinationAssetId = assetId;
    if (!destinationAddressFor(network, wallets, evmAddress)) {
      // A native modal makes the portalled wallet picker inert.
      dialog.close();
      choosingWallet = true;
      requestWalletConnection(network);
    }
  }
  $: if (choosingWallet && !$walletDialogMode) {
    choosingWallet = false;
    if (selectedOffer && dialog && !dialog.open) dialog.showModal();
  }
  $: say = (en: string, ru: string) => $locale === "ru" ? ru : en;
  $: offers = listings.map(proposal => ({ proposal, direction: proposalDirection(proposal, config) })).filter(item => item.direction);
  $: sortedOffers = compact ? publicOffers : [...publicOffers].sort((a,b) => {
    const side = offerDirection(a);
    if (side !== offerDirection(b)) return side === "sell" ? -1 : 1;
    return compareOfferRates(a.terms.ever_amount,a.terms.usdt_amount,b.terms.ever_amount,b.terms.usdt_amount) * (side === "sell" ? 1 : -1);
  });
  $: maxBuy = Math.max(1, ...sortedOffers.filter(o => offerDirection(o) === "buy").map(o => Number(o.terms.usdt_amount) || 0));
  $: maxSell = Math.max(1, ...sortedOffers.filter(o => offerDirection(o) === "sell").map(o => Number(o.terms.usdt_amount) || 0));
  type BookLevel = { offer: PublicOffer; price: string; amount: string; total: string; own: boolean };
  $: numberLocale = $locale === "ru" ? "ru-RU" : "en-US";
  $: askLevels = buildLevels(publicOffers, "sell", ownIds);
  $: bidLevels = buildLevels(publicOffers, "buy", ownIds);
  const avatar = (offer: PublicOffer) => offer.seller_avatar || identiconDataUri(offerOwner(offer));
  function buildLevels(source: PublicOffer[], side: Direction, own: string[]): BookLevel[] {
    return source
      .filter(offer => offerDirection(offer) === side)
      .sort((a, b) => compareOfferRates(a.terms.ever_amount, a.terms.usdt_amount, b.terms.ever_amount, b.terms.usdt_amount) * (side === "sell" ? 1 : -1))
      .map(offer => ({
        offer,
        price: saleRate(offer.terms.ever_amount, offer.terms.usdt_amount),
        amount: offer.terms.ever_amount,
        total: offer.terms.usdt_amount,
        own: own.includes(offer.id),
      }));
  }
  function formatPrice(value: string, loc: string): string {
    const number = Number(value);
    if (!Number.isFinite(number)) return "—";
    return number.toLocaleString(loc, { maximumSignificantDigits: 8 });
  }
  function formatEver(value: string, loc: string): string {
    const [whole, fraction = ""] = value.split(".");
    const grouped = BigInt(whole || "0").toLocaleString(loc);
    const tail = fraction.replace(/0+$/, "");
    return tail ? `${grouped}.${tail}` : grouped;
  }

  async function showOffer(offer: PublicOffer) {
    if (offer.terms.background && !ownIds.includes(offer.id)) {
      if (!busy) onMirror(offer);
      return;
    }
    selectedOffer = offer;
    copied = "";
    paymentSourceAsset = "";
    const initialDestination = preferredDestination(offer);
    destinationAssetId = initialDestination?.asset_id || "";
    everPayoutAddress = connectedAddress("everscale") || everAddress;
    await tick();
    if (dialog && !dialog.open) dialog.showModal();
  }
  export function openOffer(offer: PublicOffer) { void showOffer(offer); }
  function closeOffer() {
    if (dialog?.open) dialog.close();
    selectedOffer = null; copied = "";
  }
  async function copyAddress(address: string, key: string) {
    try { await navigator.clipboard.writeText(address); copied = key; }
    catch { copied = ""; }
  }
  onMount(() => {
    void request<{ assets?: PaymentSource[]; destination_assets?: DestinationAsset[]; buy_destination_assets?: DestinationAsset[] }>("/p2p/assets")
      .then(result => {
        buyDestinationAssets = (result.buy_destination_assets || []).filter(asset => otcNetworkAllowed(asset.network));
        destinationAssets = result.destination_assets?.filter(asset => otcNetworkAllowed(asset.network));
        paymentSourceAssets = (result.assets || []).filter(asset => otcNetworkAllowed(asset.network));
        if (selectedOffer && !destinationAssetId) {
          const fallback = preferredDestination(selectedOffer);
          destinationAssetId = fallback?.asset_id || "";
        }
      })
      .catch(() => { destinationAssetsError = say("Receiving networks are temporarily unavailable.", "Сети получения временно недоступны."); });
    return () => { if (dialog?.open) dialog.close(); };
  });
</script>

{#snippet assessments(offer: PublicOffer)}
  <span class="assessments">
    <WalletAml network="everscale" address={offerOwner(offer)} score={offer.ever_aml_score} />
    <WalletAml network={offer.terms.stablecoin_network || "ethereum"} address={offer.terms.usdt_address} score={offer.stablecoin_aml_score} />
  </span>
{/snippet}

{#snippet levelRow(level: BookLevel)}
  {@const taker = level.own ? "own" : offerDirection(level.offer) === "sell" ? "buy" : "sell"}
  {@const token = offerStablecoin(level.offer)}
  <div class="obRow" class:own={level.own} data-testid={testId} title={`${offerOwner(level.offer)} · ${formatEver(level.amount, numberLocale)} EVER → ${formatEver(level.offer.terms.usdt_amount, numberLocale)} ${token}`}>
    <span class="obOwner"><img class="obAvatar" src={avatar(level.offer)} alt="" width="18" height="18" /><code title={offerOwner(level.offer)}>{offerOwner(level.offer).slice(0, 9)}…</code>{@render assessments(level.offer)}{#if level.own}<span class="ownBadge">{say("You", "Вы")}</span>{/if}</span>
    <span class="obPrice"><b data-testid="otc-book-price">{formatPrice(level.price, numberLocale)}</b><small>{token}</small></span>
    <span class="obAmount">{formatEver(level.amount, numberLocale)}</span>
    <span class="obTotal">{formatEver(level.total, numberLocale)}<small>{token}</small></span>
    <button type="button" class="obTake" class:takeBuy={taker === "buy"} class:takeSell={taker === "sell"} data-testid="otc-offer-take" disabled={depositPending && !level.own} aria-label={`${level.own ? say("Your offer", "Ваш оффер") + ". " : ""}${say("Offer details", "Детали оффера")}: ${formatPrice(level.price, numberLocale)} ${token} / EVER`} on:click={() => showOffer(level.offer)}>{taker === "buy" ? say("Buy EVER", "Купить EVER") : taker === "sell" ? say("Sell EVER", "Продать EVER") : say("Details", "Детали")}</button>
  </div>
{/snippet}

{#snippet side(levels: BookLevel[], label: string, empty: string, key: string)}
  {#if viewSide === "all" || (viewSide === "sell" && key === "asks") || (viewSide === "buy" && key === "bids")}
  <section class="obTable" data-side={key} aria-label={label}>
    <div class="obHead"><span>{say("Offer", "Оффер")}</span><span>{say("Price", "Цена")}<small><img src="/icons/assets/usdt.png" alt="" width="12" height="12" />USDT / <img src="/icons/assets/usdc.png" alt="" width="12" height="12" />USDC</small></span><span>{say("Amount", "Объём")}<small><img src="/icons/assets/ever.svg" alt="" width="12" height="12" />EVER</small></span><span>{say("Total", "Сумма")}<small><img src="/icons/assets/usdt.png" alt="" width="12" height="12" />USDT / <img src="/icons/assets/usdc.png" alt="" width="12" height="12" />USDC</small></span><span class="obHeadAction">{say("Action", "Действие")}</span></div>
    {#each levels as level (level.offer.id)}
      {@render levelRow(level)}
    {:else}
      {#if showEmpty}<div class="obEmpty">{empty}</div>{/if}
    {/each}
  </section>
  {/if}
{/snippet}

{#if !dialogOnly}
  {#if compact}
    <div class="bookRows compact">
      {#each (viewSide === "all" ? sortedOffers : sortedOffers.filter(o => offerDirection(o) === (viewSide === "buy" ? "buy" : "sell"))) as offer (offer.id)}
        {@const offerSide = offerDirection(offer)}
        {@const token = offerStablecoin(offer)}
        {@const isOwn = ownIds.includes(offer.id)}
        {@const max = offerSide === "buy" ? maxBuy : maxSell}
        <div class="bookRow" class:sell={offerSide === "sell"} data-testid={testId}>
          <button type="button" class="bookAction" aria-label={`${say("Offer details", "Детали оффера")}: ${saleRate(offer.terms.ever_amount,offer.terms.usdt_amount)} ${token} / EVER`} on:click={() => showOffer(offer)}></button>
          <span class="depth" style={`--depth:${Math.max(4, Math.min(100, (Number(offer.terms.usdt_amount) || 0) / max * 100))}%`}></span>
          <span class="rowPrice" data-testid="otc-book-price">{saleRate(offer.terms.ever_amount,offer.terms.usdt_amount)}</span>
          <span class="rowAmount">{offer.terms.ever_amount}<small>EVER</small></span>
          <span class="rowTotal">{offer.terms.usdt_amount}<small>{token}</small></span>
          <span class="rowOwner"><img class="obAvatar" src={avatar(offer)} alt="" width="16" height="16" /><code title={offerOwner(offer)}>{offerOwner(offer).slice(0, 9)}…</code>{@render assessments(offer)}{#if isOwn}<span class="ownTag">{say("You", "Вы")}</span>{/if}</span>
          <svg class="rowChevron" width="14" height="14" viewBox="0 0 16 16" fill="none" aria-hidden="true"><path d="m6 3 5 5-5 5" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>
        </div>
      {/each}
      {#each offers as { proposal, direction }}
        <div class="proposalRow" class:sell={direction === "sell"} class:selected={proposal.id === selectedId}>
          <button type="button" class="proposalSelect" on:click={() => onSelect(proposal, direction!)}><span class="proposalSide">{direction === "buy" ? say("Buy EVER", "Купить EVER") : say("Sell EVER", "Продать EVER")}</span><span>{say("Desk quote", "Котировка деска")}</span><svg width="14" height="14" viewBox="0 0 16 16" fill="none" aria-hidden="true"><path d="m6 3 5 5-5 5" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg></button>
          <p>{direction === "buy" ? "USDT · Ethereum → EVER · Everscale" : "EVER · Everscale → USDT · Ethereum"}</p>
          <a href={proposal.id} target="_blank" rel="noreferrer">{proposal.name || say("Desk proposal", "Предложение деска")}</a>
        </div>
      {:else}
        {#if !publicOffers.length && showEmpty}<div class="empty"><span class="emptyIcon" aria-hidden="true"><svg width="20" height="20" viewBox="0 0 20 20" fill="none"><path d="M3 5.5h14M3 10h14M3 14.5h9" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg></span><strong>{config?.public_offers_available ? say("No open offers", "Пока нет офферов") : say("No desk offers", "Нет предложений деска")}</strong>{#if config?.public_offers_available}<p>{say("Be the first to post an offer.", "Опубликуйте первый оффер.")}</p>{/if}</div>{/if}
      {/each}
    </div>
  {:else}
    {#if config?.public_offers_available}
    <div class="orderbook">
      <div class="obTables">
        <!-- Selling EVER lands in the sellers' book, buying EVER in the buyers' book. -->
        {@render side(askLevels, say("Sellers · they sell EVER", "Продавцы · продают EVER"), say("Nobody is selling EVER yet", "Пока никто не продаёт EVER"), "asks")}
        {@render side(bidLevels, say("Buyers · they buy EVER", "Покупатели · покупают EVER"), say("Nobody is buying EVER yet", "Пока никто не покупает EVER"), "bids")}
      </div>
      {#if offers.length}
        <div class="deskQuotes">
          <div class="obSideHead"><span>{say("Desk quotes", "Котировки деска")}</span><span>{offers.length}</span></div>
          {#each offers as { proposal, direction }}
            <div class="proposalRow" class:sell={direction === "sell"} class:selected={proposal.id === selectedId}>
              <button type="button" class="proposalSelect" on:click={() => onSelect(proposal, direction!)}><span class="proposalSide">{direction === "buy" ? say("Buy EVER", "Купить EVER") : say("Sell EVER", "Продать EVER")}</span><span>{say("Desk quote", "Котировка деска")}</span><svg width="14" height="14" viewBox="0 0 16 16" fill="none" aria-hidden="true"><path d="m6 3 5 5-5 5" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg></button>
              <p>{direction === "buy" ? "USDT · Ethereum → EVER · Everscale" : "EVER · Everscale → USDT · Ethereum"}</p>
              <a href={proposal.id} target="_blank" rel="noreferrer">{proposal.name || say("Desk proposal", "Предложение деска")}</a>
            </div>
          {/each}
        </div>
      {/if}
    </div>
    {:else}
      <div class="bookRows">
        {#each offers as { proposal, direction }}
          <div class="proposalRow" class:sell={direction === "sell"} class:selected={proposal.id === selectedId}>
            <button type="button" class="proposalSelect" on:click={() => onSelect(proposal, direction!)}><span class="proposalSide">{direction === "buy" ? say("Buy EVER", "Купить EVER") : say("Sell EVER", "Продать EVER")}</span><span>{say("Desk quote", "Котировка деска")}</span><svg width="14" height="14" viewBox="0 0 16 16" fill="none" aria-hidden="true"><path d="m6 3 5 5-5 5" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg></button>
            <p>{direction === "buy" ? "USDT · Ethereum → EVER · Everscale" : "EVER · Everscale → USDT · Ethereum"}</p>
            <a href={proposal.id} target="_blank" rel="noreferrer">{proposal.name || say("Desk proposal", "Предложение деска")}</a>
          </div>
        {:else}
          {#if showEmpty}<div class="empty"><span class="emptyIcon" aria-hidden="true"><svg width="20" height="20" viewBox="0 0 20 20" fill="none"><path d="M3 5.5h14M3 10h14M3 14.5h9" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg></span><strong>{say("No desk offers", "Нет предложений деска")}</strong></div>{/if}
        {/each}
      </div>
    {/if}
    <p class="bookFooter">{config?.public_offers_available ? (config.background_offers ? say("Funded orders match automatically at the exact amounts shown.", "Заявки с депозитом исполняются автоматически при полном совпадении сумм.") : config.p2p_available ? say("Public offers · USDT or USDC / EVER · accept to settle wallet to wallet", "Публичные офферы · USDT или USDC / EVER · примите оффер для расчёта между кошельками") : config.available ? say("Public offers · USDT or USDC / EVER", "Публичные офферы · USDT или USDC / EVER") : say("Offers are public · settlement on this site is paused", "Офферы публичны · расчёты через сайт отключены")) : say("Desk quotes · USDT / EVER", "Котировки деска · USDT / EVER")}</p>
  {/if}
{/if}

{#if selectedOffer}
  {@const selected = selectedOffer}
  {@const side = offerDirection(selected)}
  {@const token = offerStablecoin(selected)}
  {@const fee = takerFee}
  {@const isOwn = ownIds.includes(selected.id)}
  {@const stablecoinNetwork = networkLabel(selected.terms.stablecoin_network || "ethereum")}
  {@const offerChain = selected.terms.ethereum_chain_id ?? 1}
  {@const wrongNetwork = !!config?.p2p_usdt_contract && offerChain !== (config.p2p_ethereum_chain_id ?? config.ethereum_chain_id)}
  {@const canAccept = !selected.terms.background && !!config?.p2p_available && !isOwn && !wrongNetwork && selected.state === "open" && Date.parse(selected.expires_at) > Date.now()}
  <dialog bind:this={dialog} class="offerDialog" aria-labelledby="otc-offer-details-title" on:cancel|preventDefault={closeOffer} on:click={(event) => { if (event.target === dialog) closeOffer(); }}>
    <div class="dialogHead"><div><span class="dialogEyebrow" class:sell={side === "sell"}>{side === "buy" ? say("BUY OFFER", "ОФФЕР НА ПОКУПКУ") : say("SELL OFFER", "ОФФЕР НА ПРОДАЖУ")}</span><h2 id="otc-offer-details-title">{say("Offer details", "Детали оффера")}</h2></div><button type="button" class="iconButton" aria-label={say("Close", "Закрыть")} on:click={closeOffer}><svg width="18" height="18" viewBox="0 0 20 20" fill="none" aria-hidden="true"><path d="m5 5 10 10M15 5 5 15" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/></svg></button></div>
    <div class="dialogSummary"><div><span>{say("Price", "Цена")}</span><strong>{saleRate(selected.terms.ever_amount,selected.terms.usdt_amount)} <small>{token} / EVER</small></strong></div><div><span>{say("Amount", "Количество")}</span><strong>{selected.terms.ever_amount} <small>EVER</small></strong></div><div><span>{say("Total", "Сумма")}</span><strong>{selected.terms.usdt_amount} <small>{token}</small></strong></div></div>
    {#if fee && !selected.terms.background}
      <p class="feeSummary">
        {say("Service fee", "Комиссия сервиса")}: {fee.serviceFee} USDT (3%){fee.connectionFee && fee.connectionFee !== "0" ? ` + WalletConnect ${fee.connectionFee} USDT` : ""}.
        {token === "USDC" ? say("Calculated at nominal 1:1 USDC/USDT parity.", "Рассчитана по номинальному курсу 1:1 USDC/USDT.") : ""}
        {say("Paid by the stablecoin sender.", "Оплачивает отправитель стейблкоина.")}
        {#if crossNetwork}
          {say("Subtotal before route costs", "Сумма без стоимости маршрута")} {fee.basis} {token}.
          {say("The payer can review the full amount before sending funds.", "Плательщик увидит итоговую сумму до отправки средств.")}
        {:else}
          {say("Total including fees", "Сумма с комиссией")} {fee.basis} {token}.
        {/if}
      </p>
    {/if}
    <div class="addressList">
      <div class="addressRow"><img src="/icons/assets/ever.svg" alt="" width="22" height="22"><div><span>{side === "buy" ? say("EVER receiving wallet", "Кошелёк получения EVER") : say("Seller EVER wallet", "EVER-кошелёк продавца")}</span><code>{offerOwner(selected)}</code></div><button class="copyButton" type="button" aria-label={say("Copy EVER address", "Копировать EVER-адрес")} on:click={() => copyAddress(offerOwner(selected), "ever")}>{#if copied === "ever"}<span>{say("Copied", "Скопировано")}</span>{:else}<svg width="16" height="16" viewBox="0 0 20 20" fill="none" aria-hidden="true"><rect x="7" y="7" width="9" height="10" rx="1.5" stroke="currentColor" stroke-width="1.5"/><path d="M12 7V4.5A1.5 1.5 0 0 0 10.5 3h-6A1.5 1.5 0 0 0 3 4.5v8A1.5 1.5 0 0 0 4.5 14H7" stroke="currentColor" stroke-width="1.5"/></svg>{/if}</button></div>      <div class="addressRow"><img src={token === "USDC" ? "/icons/assets/usdc.png" : "/icons/assets/usdt.png"} alt="" width="22" height="22"><div><span>{side === "buy" ? say(`${token} paying wallet · ${stablecoinNetwork}`, `Кошелёк оплаты ${token} · ${stablecoinNetwork}`) : say(`${token} receiving wallet · ${stablecoinNetwork}`, `Кошелёк получения ${token} · ${stablecoinNetwork}`)}</span><code>{selected.terms.usdt_address}</code></div><button class="copyButton" type="button" aria-label={say("Copy stablecoin address", "Копировать адрес стейблкоина")} on:click={() => copyAddress(selected.terms.usdt_address, "usdt")}>{#if copied === "usdt"}<span>{say("Copied", "Скопировано")}</span>{:else}<svg width="16" height="16" viewBox="0 0 20 20" fill="none" aria-hidden="true"><rect x="7" y="7" width="9" height="10" rx="1.5" stroke="currentColor" stroke-width="1.5"/><path d="M12 7V4.5A1.5 1.5 0 0 0 10.5 3h-6A1.5 1.5 0 0 0 3 4.5v8A1.5 1.5 0 0 0 4.5 14H7" stroke="currentColor" stroke-width="1.5"/></svg>{/if}</button></div>
    </div>
    <div class="dialogFoot"><span><svg width="15" height="15" viewBox="0 0 20 20" fill="none" aria-hidden="true"><circle cx="10" cy="10" r="7" stroke="currentColor" stroke-width="1.4"/><path d="M10 6v4l2.5 1.5" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/></svg>{say("Open until", "Действует до")} {new Date(selected.expires_at).toLocaleString($locale, { hour12: false })}</span>{#if isOwn && selected.state === "open"}<button type="button" class="cancelOffer" disabled={busy} on:click={() => { onCancel(selected.id); closeOffer(); }}>{say("Cancel offer", "Снять оффер")}</button>{/if}</div>
    {#if canAccept}
      <div class="acceptRow">
        <p>{say(`Two transfers settle this offer: one side sends ${token}, the other sends EVER. Verify both addresses before proceeding.`, `Для расчёта оффера нужны два перевода: одна сторона отправляет ${token}, другая — EVER. Проверьте оба адреса перед отправкой.`)}</p>
        {#if side === "buy"}
          <div class="buyDestination">
            <span class="destinationLabel">{say(`${token} receiving network`, `Сеть получения ${token}`)}</span>
            {#if buyDestinationNetworks.length}
              <div class="networkChoices" role="group" aria-label={say(`${token} receiving network`, `Сеть получения ${token}`)}>
                {#each buyDestinationNetworks as destination (destination.asset_id)}
                  <button type="button" class="networkChoice" aria-pressed={destination.asset_id === destinationAssetId} data-network={destination.network} data-testid="otc-buy-destination-network" disabled={busy} on:click={() => chooseDestination(destination.asset_id, destination.network)}>
                    <img src={networkIcon(destination.network)} alt="" width="18" height="18" aria-hidden="true" />
                    <span>{networkLabel(destination.network)}</span>
                  </button>
                {/each}
              </div>
            {:else}
              <p class="settlementNote">{destinationAssetsError || say("No supported receiving network is available for this token.", "Для этого токена нет доступной сети получения.")}</p>
            {/if}
          </div>
          {#if destinationAddress}
            <p class="walletSource" data-testid="otc-buy-destination-wallet-filled"><code>{destinationAddress}</code></p>
          {:else if selectedBuyDestination}
            <button type="button" class="walletSource" disabled={busy} on:click={() => chooseDestination(selectedBuyDestination!.asset_id, destinationNetwork)}>
              {say("Connect wallet", "Подключить кошелёк")}
            </button>
          {/if}
          {#if destinationAssetsError}<p class="settlementNote" role="alert">{destinationAssetsError}</p>{/if}
        {:else}
          <div class="buyDestination">
            <span class="destinationLabel">{say(`${token} payment network`, `Сеть оплаты ${token}`)}</span>
            {#if paymentNetworks.length}
              <div class="networkChoices" role="group" aria-label={say(`${token} payment network`, `Сеть оплаты ${token}`)}>
                {#each paymentNetworks as source (source.asset)}
                  <button type="button" class="networkChoice" aria-pressed={source.asset === selectedPaymentSource?.asset} data-network={source.network} data-testid="otc-pay-network" disabled={busy} on:click={() => paymentSourceAsset = source.asset}>
                    <img src={networkIcon(source.network)} alt="" width="18" height="18" aria-hidden="true" />
                    <span>{networkLabel(source.network)}</span>
                  </button>
                {/each}
              </div>
            {:else}
              <p class="settlementNote">{say("Payment networks are temporarily unavailable; the payment leg stays on Ethereum.", "Сети оплаты временно недоступны; оплата останется в Ethereum.")}</p>
            {/if}
          </div>
          <label class="buyDestination">{say("EVER receiving address", "EVER-адрес получения")}
            <input bind:value={everPayoutAddress} required autocomplete="off" spellcheck="false" placeholder="0:…" disabled={busy} data-testid="otc-ever-payout-address" />
          </label>
          {#if everPayoutAddress.trim() && !everPayoutValid}<p class="acceptError" role="alert">{say("Enter a valid Everscale address (0:…).", "Укажите корректный адрес Everscale (0:…).")}</p>{/if}
          <p class="settlementNote">{say("An EVER Wallet is not required: the seller sends EVER to this address.", "EVER Wallet не обязателен: продавец отправит EVER на этот адрес.")}</p>
        {/if}
        {#if takerShort}<p class="acceptWarning" role="status" data-testid="otc-accept-shortfall">{say(`Not enough ${takerSymbol} to settle this offer: ${takerAvailable || 0} ${takerSymbol} available on ${takerNetwork}, ${takerAmount} ${takerSymbol} needed. Top up that wallet and reopen the offer.`, `Недостаточно ${takerSymbol} для расчёта по этому офферу: доступно ${takerAvailable || 0} ${takerSymbol} в сети ${takerNetwork}, требуется ${takerAmount} ${takerSymbol}. Пополните кошелёк и откройте оффер заново.`)}</p>{/if}
        <button type="button" class="acceptOffer" disabled={busy || takerShort || (side === "buy" && !destinationValid) || (side === "sell" && !everPayoutValid)} data-testid="otc-accept-offer" on:click={() => {
          if (side === "buy" && selectedBuyDestination) {
            onAccept(selected.id, {
              stablecoin_network: selectedBuyDestination.network,
              stablecoin_asset_id: selectedBuyDestination.asset_id,
              stablecoin_address: destinationAddress.trim(),
            });
          } else {
            // The taker's payment source has to reach the backend, otherwise a
            // reloaded deal falls back to a direct transfer on the seller's
            // network instead of the NEAR Intents route the taker picked.
            onAccept(selected.id, {
              ...(paymentWalletConnect ? { payment_walletconnect: true } : {}),
              ...(selectedPaymentSource ? {
                payment_source: selectedPaymentSource.asset,
                payment_source_asset_id: selectedPaymentSource.asset_id,
              } : {}),
              taker_ever: everPayoutAddress.trim(),
            }, selectedPaymentSource?.asset);
          }
          closeOffer();
        }}>{say("Accept offer", "Принять оффер")}<span aria-hidden="true">↗</span></button>
      </div>
    {:else if wrongNetwork}<p class="settlementNote"><svg width="16" height="16" viewBox="0 0 20 20" fill="none" aria-hidden="true"><circle cx="10" cy="10" r="7" stroke="currentColor" stroke-width="1.4"/><path d="M10 9v4m0-6h.01" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/></svg>{say(`This offer was published for another Ethereum network (${offerChain}). It has to be reposted before it can be settled wallet to wallet.`, `Этот оффер опубликован для другой сети Ethereum (${offerChain}). Чтобы рассчитать его между кошельками, его нужно перепубликовать.`)}</p>
    {:else if config?.public_offers_available && !config.available}<p class="settlementNote"><svg width="16" height="16" viewBox="0 0 20 20" fill="none" aria-hidden="true"><circle cx="10" cy="10" r="7" stroke="currentColor" stroke-width="1.4"/><path d="M10 9v4m0-6h.01" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg>{say("Settlement through this site is currently unavailable. Verify addresses with the other party before sending funds.", "Расчёты через сайт сейчас недоступны. Перед переводом сверьте адреса с контрагентом.")}</p>{/if}
  </dialog>
{/if}

<style>
  .bookRows.compact { min-height:0; flex:0 0 auto; }
  .orderbook { display:flex; flex:1; min-height:0; flex-direction:column; overflow-y:auto; scrollbar-width:thin; padding:0 var(--otc-panel-padding,20px) 12px; gap:12px; }
  .bookTabs { display:none; gap:6px; margin:0 0 4px; }
  .bookTabs button { flex:1; min-height:34px; border:1px solid var(--color-border); border-radius:8px; background:var(--color-panel); color:var(--color-text-soft); font-size:11px; font-weight:650; }
  .bookTabs button.active { border-color:var(--color-accent-strong); background:var(--color-accent); color:#152016; }
  .obTables { display:flex; flex-wrap:wrap; align-items:flex-start; gap:20px; }
  .obTable { container-type:inline-size; display:flex; flex:1 1 480px; min-width:0; flex-direction:column; gap:6px; }
  .obHead,.obRow {
    display:grid;
    /* Price and Total each include both stablecoin icons and symbols. */
    grid-template-columns:minmax(152px,1.45fr) minmax(92px,.9fr) minmax(0,.9fr) minmax(92px,1fr) 96px;
    padding-inline:12px 8px;
    align-items:center;
    gap:8px;
    text-align:right;
  }
  .obHead { min-height:32px; border-inline:1px solid transparent; color:var(--color-text-soft); font-size:11px; line-height:1.35; }
  .obHead > span { min-width:0; white-space:nowrap; overflow:hidden; text-overflow:ellipsis; }
  .obHead > span:first-child { text-align:left; }
  .obHead small { display:flex; min-width:0; align-items:center; justify-content:flex-end; gap:4px; overflow:hidden; color:var(--color-text-faint); font-size:9px; white-space:nowrap; }
  .obHead small img { width:12px; height:12px; flex:0 0 auto; border-radius:50%; object-fit:contain; }
  .obSideHead { display:flex; min-height:24px; align-items:center; justify-content:space-between; gap:8px; padding:4px 12px; border-bottom:1px solid var(--color-border); color:var(--color-text-faint); font-size:9px; font-weight:650; letter-spacing:.08em; line-height:1.4; text-transform:uppercase; }
  .obSideHead > span:last-child { font-family:var(--font-mono); font-size:10px; font-weight:400; letter-spacing:0; }
  .obRow { width:100%; min-height:46px; padding-block:6px; border:1px solid var(--color-border); border-radius:10px; background:transparent; color:var(--color-text); font-family:var(--font-mono); font-size:12px; font-variant-numeric:tabular-nums; line-height:1.35; }
  .obRow:hover { border-color:var(--color-border-strong); background:var(--color-panel); }
  .obRow.own { border-style:dashed; }
  .ownBadge { flex:0 0 auto; padding:1px 5px; border-radius:4px; background:var(--color-panel); color:var(--color-text-soft); font-family:var(--font-sans,inherit); font-size:9px; font-weight:600; }
  .obTake { width:100%; min-height:32px; padding:4px 4px; border:1px solid var(--color-border); border-radius:7px; background:var(--color-panel); color:var(--color-text-soft); font-family:var(--font-sans,inherit); font-size:10.5px; font-weight:700; line-height:1.35; white-space:nowrap; cursor:pointer; transition:background .12s ease; }
  .obTake:hover { background:var(--color-border); }
  .obHeadAction { padding-right:4px; }
  .takeBuy { color:var(--color-good-ink); }
  .takeSell { color:var(--color-danger); }
  .assessments { display:inline-flex; flex:none; position:relative; gap:2px; z-index:1; }
  .obOwner { display:flex; max-width:100%; min-width:0; align-items:center; gap:6px; justify-self:start; text-align:left; }
  .obAvatar { width:18px; height:18px; flex:0 0 auto; border-radius:5px; object-fit:cover; }
  .obOwner code { overflow:hidden; text-overflow:ellipsis; white-space:nowrap; font-weight:700; letter-spacing:-.02em; }
  .obPrice { min-width:0; overflow:hidden; text-overflow:ellipsis; font-weight:650; color:var(--color-good-ink); }
  .obTable[data-side="asks"] .obPrice { color:var(--color-danger); }
  .obPrice i, .obTotal i { margin-left:.22em; font-style:normal; color:var(--color-text); opacity:.62; }
  .obPrice b { font-weight:650; }
  .obAmount,.obTotal { min-width:0; overflow:hidden; text-overflow:ellipsis; white-space:nowrap; }
  .obTotal { color:var(--color-text); }
  .obEmpty { display:flex; min-height:44px; align-items:center; padding:6px 12px; border:1px dashed var(--color-border); border-radius:10px; color:var(--color-text-faint); font-size:11px; }
                                                      .deskQuotes { margin-top:auto; border-top:1px solid var(--color-border-strong); }
  .deskQuotes > .obSideHead { background:var(--color-panel); color:var(--color-text-soft); }
  .bookSide { margin:0; padding:9px var(--otc-panel-padding,20px); border-bottom:1px solid var(--color-border); background:var(--otc-buy-soft); color:var(--color-good-ink); font-size:11px; font-weight:700; letter-spacing:.045em; text-transform:uppercase; }
  .bookSide.sell { color:var(--otc-sell); background:var(--otc-sell-soft); }
  .bookHeader, .bookRow { display:grid; grid-template-columns:minmax(0,1fr) minmax(0,.8fr) minmax(0,.8fr) 14px; gap:8px; align-items:center; }
  .bookHeader { min-height:44px; padding:8px var(--otc-panel-padding,20px); border-bottom:1px solid var(--color-border); color:var(--color-text-soft); font-size:11px; line-height:1.4; text-align:right; }
  .bookHeader > span { min-width:0; white-space:nowrap; overflow:hidden; text-overflow:ellipsis; }
  .bookHeader > span:first-child { text-align:left; }
  .bookHeader small { display:block; color:var(--color-text-faint); font-size:10px; white-space:nowrap; overflow:hidden; text-overflow:ellipsis; }
  .bookRows { display:flex; flex:1; flex-direction:column; min-height:240px; }
  .bookRow { position:relative; isolation:isolate; width:100%; min-height:52px; padding:8px var(--otc-panel-padding,20px); border-bottom:1px solid var(--color-border); background:transparent; color:var(--color-text); font-family:var(--font-mono); font-size:12px; font-variant-numeric:tabular-nums; text-align:right; cursor:pointer; }
  .bookRow:hover { background:var(--color-panel); }
  .depth { position:absolute; z-index:-1; inset:3px 0 3px auto; width:var(--depth); border-radius:5px 0 0 5px; background:var(--otc-buy-soft); pointer-events:none; }
  .bookRow.sell .depth { background:var(--otc-sell-soft); }
  .rowPrice { justify-self:start; color:var(--color-good-ink); font-weight:650; }
  .bookRow.sell .rowPrice { color:var(--otc-sell); }
  .rowAmount,.rowTotal { overflow:hidden; text-overflow:ellipsis; white-space:nowrap; }
  .rowAmount small,.rowTotal small { margin-left:4px; color:var(--color-text-faint); font-family:var(--font-sans,inherit); font-size:9px; }
  .rowOwner { display:flex; grid-column:1/4; align-items:center; gap:6px; color:var(--color-text-soft); text-align:left; }
  .rowOwner .obAvatar { width:16px; height:16px; border-radius:4px; }
  .rowOwner code { overflow:hidden; text-overflow:ellipsis; white-space:nowrap; font-size:10px; }
  .ownTag { padding:2px 5px; border-radius:4px; background:var(--color-panel); color:var(--color-text-soft); font-family:var(--font-sans,inherit); font-size:9px; }
  .rowChevron { color:var(--color-text-faint); }
  .bookAction { position:absolute; inset:0; padding:0; background:transparent; border:0; cursor:pointer; z-index:1; }
  .bookAction:focus-visible,.obTake:focus-visible,.proposalSelect:focus-visible,.copyButton:focus-visible,.iconButton:focus-visible,.cancelOffer:focus-visible { outline:var(--focus-ring-width) solid var(--color-focus); outline-offset:2px; }
  .proposalRow { padding:10px var(--otc-panel-padding,20px); border-bottom:1px solid var(--color-border); }
  .proposalRow.selected { background:var(--otc-buy-soft); }
  .proposalSelect { display:flex; width:100%; min-width:0; min-height:38px; align-items:center; gap:8px; text-align:left; font-size:12px; }
  .proposalSelect > span:nth-child(2) { margin-left:auto; color:var(--color-text-soft); font-size:11px; }
  .proposalSide { color:var(--color-good-ink); font-weight:650; }
  .proposalRow.sell .proposalSide { color:var(--otc-sell); }
  .proposalRow p { margin:4px 0; color:var(--color-text-soft); font-size:11px; }
  .proposalRow a { color:var(--color-text-soft); font-size:11px; text-decoration:underline; text-underline-offset:3px; }
  .empty { display:grid; flex:1; min-height:240px; align-content:center; justify-items:center; gap:7px; padding:24px var(--otc-panel-padding,20px); text-align:center; }
  .emptyIcon { display:grid; width:38px; height:38px; place-items:center; margin-bottom:2px; border:1px solid var(--color-border); border-radius:10px; background:var(--color-panel); color:var(--color-text-soft); }
  .empty strong { font-size:13px; font-weight:650; }
  .empty p { margin:0; color:var(--color-text-soft); font-size:12px; }
  .bookFooter { display:flex; flex:0 0 auto; min-height:42px; align-items:center; padding:9px var(--otc-panel-padding,20px); border-top:1px solid var(--color-border); color:var(--color-text-soft); font-size:10px; line-height:1.45; }
  .offerDialog { position:fixed; top:0; right:0; bottom:0; left:0; margin:auto; width:min(460px,calc(100% - 32px)); height:fit-content; max-height:min(86dvh,720px); padding:0; overflow:auto; border:1px solid var(--color-border-strong); border-radius:14px; background:var(--color-paper); color:var(--color-text); box-shadow:0 24px 80px #0005; }
  .offerDialog::backdrop { background:#10151bcc; backdrop-filter:blur(4px); }
  .dialogHead { display:flex; align-items:flex-start; justify-content:space-between; gap:16px; padding:20px 22px 16px; border-bottom:1px solid var(--color-border); }
  .dialogEyebrow { color:var(--color-good-ink); font-family:var(--font-mono); font-size:10px; font-weight:700; letter-spacing:.08em; }
  .dialogEyebrow.sell { color:var(--otc-sell); }
  .dialogHead h2 { margin:5px 0 0; font-size:19px; letter-spacing:-.03em; }
  .iconButton { display:grid; width:36px; height:36px; flex:0 0 auto; place-items:center; border:1px solid var(--color-border); border-radius:9px; color:var(--color-text-soft); }
  .dialogSummary { display:grid; grid-template-columns:repeat(3,minmax(0,1fr)); gap:12px; padding:18px 22px; border-bottom:1px solid var(--color-border); }
  .dialogSummary > div { display:grid; min-width:0; gap:6px; }
  .dialogSummary span,.addressRow > div > span { color:var(--color-text-soft); font-size:11px; }
  .dialogSummary strong { overflow-wrap:anywhere; font-family:var(--font-mono); font-size:14px; font-weight:600; }
  .dialogSummary small { display:block; margin-top:3px; color:var(--color-text-faint); font-family:var(--font-sans,inherit); font-size:10px; font-weight:400; }
  .feeSummary { margin:0; padding:0 22px 14px; color:var(--color-text-soft); font-size:11px; line-height:1.55; }
  .addressList { display:grid; padding:4px 22px; }
  .addressRow { display:grid; grid-template-columns:22px minmax(0,1fr) 36px; align-items:center; gap:10px; min-width:0; padding:13px 0; border-bottom:1px solid var(--color-border); }
  .addressRow > div { display:grid; min-width:0; gap:5px; }
  .addressRow code { overflow-wrap:anywhere; color:var(--color-text); font-family:var(--font-mono); font-size:11px; line-height:1.5; }
  .copyButton { display:grid; min-width:36px; min-height:36px; place-items:center; border:1px solid var(--color-border); border-radius:8px; color:var(--color-text-soft); font-size:10px; }
  .dialogFoot { display:flex; align-items:center; justify-content:space-between; gap:12px; padding:14px 22px; color:var(--color-text-soft); font-size:11px; }
  .dialogFoot > span { display:flex; align-items:center; gap:6px; }
  .cancelOffer { flex:0 0 auto; min-height:36px; padding:7px 10px; border:1px solid var(--color-border); border-radius:8px; color:var(--color-text); font-size:11px; }
  .cancelOffer:disabled { opacity:.5; cursor:default; }
  .settlementNote { display:flex; align-items:flex-start; gap:8px; margin:0; padding:12px 22px 18px; color:var(--color-text-soft); font-size:11px; line-height:1.55; }
  .settlementNote svg { flex:0 0 auto; color:var(--color-accent-strong); }
  .acceptRow { display:grid; gap:12px; margin:0; padding:14px 22px 18px; border-top:1px solid var(--color-border); }
  .acceptRow p { margin:0; color:var(--color-text-soft); font-size:11px; line-height:1.55; }
  .buyDestination { display:grid; gap:7px; color:var(--color-text-soft); font-size:11px; }
  .destinationLabel { font-weight:600; }
  .networkChoices { display:grid; gap:5px; grid-template-columns:repeat(auto-fit,minmax(120px,1fr)); }
  .networkChoice { display:flex; min-height:36px; align-items:center; gap:7px; padding:6px 10px; border:1px solid var(--color-border); border-radius:8px; background:var(--color-panel); color:var(--color-text); font-size:12px; text-align:left; overflow:hidden; }
  .networkChoice span { overflow:hidden; text-overflow:ellipsis; white-space:nowrap; }
  .networkChoice img { flex:0 0 auto; border-radius:50%; object-fit:contain; }
  .networkChoice:hover { border-color:var(--color-border-strong); }
  .networkChoice[aria-pressed="true"] { border-color:var(--color-accent-strong); background:var(--color-accent-soft); font-weight:600; }
  .networkChoice:focus-visible { outline:var(--focus-ring-width) solid var(--color-focus); outline-offset:2px; }
  .networkChoice:disabled { opacity:.55; cursor:default; }
  .buyDestination input { width:100%; min-width:0; min-height:38px; padding:8px 10px; border:1px solid var(--color-border); border-radius:8px; background:var(--color-panel); color:var(--color-text); font:inherit; }
  .walletSource { display:flex; width:100%; min-width:0; align-items:center; justify-content:space-between; gap:8px; margin:0; padding:7px 10px; border:1px solid var(--color-border); border-radius:8px; background:transparent; color:var(--color-text-soft); font-size:11px; line-height:1.45; text-align:left; }
  .walletSource code { overflow:hidden; color:var(--color-text); font-family:var(--font-mono); font-size:10.5px; text-overflow:ellipsis; white-space:nowrap; }
  button.walletSource:hover { border-color:var(--color-border-strong); color:var(--color-text); }
  .acceptError { margin:0; color:var(--color-danger); font-size:11px; line-height:1.5; }
  .acceptWarning { margin:0; padding:8px 10px; border:1px solid var(--color-danger); border-radius:8px; background:var(--color-panel); color:var(--color-danger); font-size:11px; line-height:1.5; }
  .acceptOffer { display:flex; min-height:44px; align-items:center; justify-content:space-between; gap:10px; padding:10px 14px; border:1px solid var(--color-accent-strong); border-radius:8px; background:var(--color-accent); color:#152016; font-size:13px; font-weight:750; }
  .acceptOffer:disabled { opacity:.45; cursor:default; }
  .acceptOffer:focus-visible { outline:var(--focus-ring-width) solid var(--color-focus); outline-offset:2px; }
  @media (max-width:760px) { .obTables { flex-direction:column; gap:16px; } .obTable { flex:1 1 auto; width:100%; } }
  @container (max-width:560px) {
    .obHead,.obRow,.obSideHead,.obEmpty { padding-inline:8px; }
    .obHead,.obRow { grid-template-columns:minmax(0,1fr) minmax(0,.7fr) minmax(0,1fr); gap:5px; font-size:10.5px; }
    .obHead small { gap:2px; }
    .obHead > span:first-child,.obHeadAction { display:none; }
    .obOwner { grid-row:2; grid-column:1 / 3; }
    .obTake { grid-row:2; grid-column:3; font-size:10px; }
  }
  @media (max-width:520px) {
    .bookHeader,.bookRow { grid-template-columns:minmax(0,1fr) minmax(0,.8fr) minmax(0,.75fr) 12px; gap:5px; }
    .rowOwner code { max-width:5ch; }
    .bookHeader,.bookRow { padding-right:12px; padding-left:12px; }
    .rowAmount small,.rowTotal small { display:none; }
    .orderbook { padding-right:12px; padding-left:12px; }
    .dialogHead,.dialogSummary,.addressList { padding-right:16px; padding-left:16px; }
    .settlementNote { padding-right:16px; padding-left:16px; }
    .acceptRow { padding-right:16px; padding-left:16px; }
    .dialogFoot { align-items:flex-start; padding-right:16px; padding-left:16px; }
  }
  @media (prefers-reduced-motion:reduce) { .bookRow,.obRow,.proposalSelect,.copyButton { transition:none; } }
</style>
