<script lang="ts">
  import { locale } from "$lib/i18n";
  import { tradeRow } from "$lib/otc/market";
  import { terminalStates } from "$lib/otc/terminal";
  import { offerDirection, offerOwner, offerStablecoin, saleRate, type PublicOffer } from "$lib/otc/public-offers";
  import { p2pShortAddress, type P2pDeal } from "$lib/otc/p2p";
  import type { Direction, Trade } from "$lib/otc/service";
  export let trades: Trade[] = [];
  export let offers: PublicOffer[] = [];
  /** Live P2P deals; `null` keeps the column out of the history tab. */
  export let deals: P2pDeal[] | null = null;
  export let onDealSelect: (deal: P2pDeal) => void = () => {};
  export let selectedId = "";
  export let busy = false;
  export let onSelect: (id: string) => void;
  export let onOfferSelect: (offer: PublicOffer) => void = () => {};
  export let emptyTitle = "";
  export let emptyHint = "";
  type Item = {
    key: string;
    kind: "trade" | "offer";
    direction: Direction;
    time: number | null;
    price: string;
    amount: string;
    total: string;
    stablecoin: string;
    state: string;
    id: string;
    trade?: Trade;
    offer?: PublicOffer;
    owner?: string;
  };
  $: say = (en: string, ru: string) => $locale === "ru" ? ru : en;
  $: numberLocale = $locale === "ru" ? "ru-RU" : "en-US";
  $: tradeItems = trades.map(trade => {
    const row = tradeRow(trade);
    return { key: `trade:${trade.id}`, kind: "trade", direction: trade.terms.direction, time: row.time, price: row.price, amount: row.amount, total: row.total, stablecoin: "USDT", state: trade.state, id: trade.id, trade } as Item;
  });
  $: offerItems = offers.map(offer => ({
    key: `offer:${offer.id}`,
    kind: "offer",
    direction: offerDirection(offer),
    time: offer.created_at ? Date.parse(offer.created_at) : null,
    price: saleRate(offer.terms.ever_amount, offer.terms.usdt_amount),
    amount: offer.terms.ever_amount,
    total: offer.terms.usdt_amount,
    stablecoin: offerStablecoin(offer),
    state: offer.state,
    id: offer.id,
    offer,
    owner: offerOwner(offer),
  }) as Item);
  $: items = [...tradeItems, ...offerItems].sort((a, b) => (b.time ?? 0) - (a.time ?? 0));
  $: buys = items.filter(item => item.direction === "buy");
  $: sells = items.filter(item => item.direction === "sell");
  const labels: Record<string, string> = {
    open: "Open", quoted: "Open", booking_pending: "Booking pending", accepted: "Accepted", funded: "Funded",
    payment_confirming: "Confirming", payout_pending: "Payout pending", review: "Review",
    completed: "Filled", refunded: "Refunded", rejected: "Rejected", expired: "Expired", cancelled: "Cancelled",
  };
  function statusLabel(state: string) { return labels[state] ?? state.replaceAll("_", " "); }
  /** Risk-free wording for a row: which leg the deal is waiting on. */
  function dealStage(deal: P2pDeal) {
    const token = deal.terms.stablecoin || "USDT";
    return deal.state === "payment_pending" ? say(`Awaiting ${token}`, `Ждёт ${token}`) : say("Awaiting EVER", "Ждёт EVER");
  }
  function statusClass(state: string) {
    if (state === "completed") return "filled";
    if (["refunded", "rejected", "expired", "cancelled"].includes(state)) return "closed";
    if (state === "review") return "review";
    return terminalStates.has(state) ? "closed" : "open";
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
  function datePart(time: number | null) { return time === null ? "—" : new Date(time).toLocaleDateString($locale === "ru" ? "ru-RU" : "en-GB", { day: "2-digit", month: "short", year: "numeric", timeZone: "UTC" }); }
  function timePart(time: number | null) { return time === null ? "" : new Date(time).toLocaleTimeString($locale === "ru" ? "ru-RU" : "en-GB", { hour: "2-digit", minute: "2-digit", hour12: false, timeZone: "UTC" }); }
  function open(item: Item) {
    if (item.kind === "offer" && item.offer) onOfferSelect(item.offer);
    else onSelect(item.id);
  }
</script>

{#snippet sideTable(title: string, direction: Direction, side: "bids" | "asks", items: Item[])}
  <section class="obTable" data-side={side} aria-label={title}>
    <div class="tableScroll">
      <table>
        <thead><tr>
          <th>{title}</th>
          <th>{say("Price", "Цена")}<small><img src="/icons/assets/usdt.png" alt="" width="12" height="12" />USDT / <img src="/icons/assets/usdc.png" alt="" width="12" height="12" />USDC</small></th>
          <th>{say("Amount", "Объём")}<small><img src="/icons/assets/ever.svg" alt="" width="12" height="12" />EVER</small></th>
          <th>{say("Total", "Всего")}<small><img src="/icons/assets/usdt.png" alt="" width="12" height="12" />USDT / <img src="/icons/assets/usdc.png" alt="" width="12" height="12" />USDC</small></th>
        </tr></thead>
        <tbody>
          {#each items as item (item.key)}
            <tr class:selected={item.kind === "trade" && item.id === selectedId} data-kind={item.kind} data-testid="otc-order-row" title={item.kind === "offer" && item.owner ? item.owner : `${datePart(item.time)} ${timePart(item.time)}`} on:click={() => !busy && open(item)}>
              <td class="obWhen"><button type="button" class="rowOpen" aria-label={`${direction === "buy" ? say("Open buy", "Открыть покупку") : say("Open sell", "Открыть продажу")} ${item.kind === "offer" ? say("offer", "оффер") : "EVER"} ${item.id}`} on:click|stopPropagation={() => !busy && open(item)}><span class="status {statusClass(item.state)}"><i></i>{statusLabel(item.state)}</span><small>{datePart(item.time)} · {timePart(item.time)}</small></button></td>
              <td class="obPrice"><b>{formatPrice(item.price, numberLocale)}</b><small>{item.stablecoin}</small></td>
              <td class="obAmount">{formatEver(item.amount, numberLocale)}</td>
              <td class="obTotal">{formatEver(item.total, numberLocale)}<small>{item.stablecoin}</small></td>
            </tr>
          {:else}
            <tr class="emptyRow"><td colspan="4"><strong>{emptyTitle || (direction === "buy" ? say("No buy orders yet", "Покупок пока нет") : say("No sell orders yet", "Продаж пока нет"))}</strong>{#if emptyHint}<small>{emptyHint}</small>{/if}</td></tr>
          {/each}
        </tbody>
      </table>
    </div>
  </section>
{/snippet}

<div class="tradeTables" class:withDeals={!!deals}>
  <!-- Sellers come first so the list reads ask-then-bid; buyers take the left side, as in the book. -->
  {@render sideTable(say("Sell orders", "Ордера на продажу"), "sell", "asks", sells)}
  {@render sideTable(say("Buy orders", "Ордера на покупку"), "buy", "bids", buys)}
  {#if deals}
    <!-- Deals in flight read as one more order book column, each row opening the deal. -->
    <section class="obTable dealsTable" data-side="deals" aria-label={say("Active orders", "Активные ордера")}>
      <div class="tableScroll">
        <table>
          <thead><tr>
            <th>{say("Active orders", "Активные ордера")}</th>
            <th>{say("Price", "Цена")}<small><img src="/icons/assets/usdt.png" alt="" width="12" height="12" />USDT / <img src="/icons/assets/usdc.png" alt="" width="12" height="12" />USDC</small></th>
            <th>{say("Amount", "Объём")}<small><img src="/icons/assets/ever.svg" alt="" width="12" height="12" />EVER</small></th>
            <th>{say("Total", "Всего")}<small><img src="/icons/assets/usdt.png" alt="" width="12" height="12" />USDT / <img src="/icons/assets/usdc.png" alt="" width="12" height="12" />USDC</small></th>
          </tr></thead>
          <tbody>
            {#each deals as deal (deal.id)}
              <tr data-kind="deal" data-testid="otc-active-deal-row" data-direction={deal.terms.direction} title={`${say("Counterparty", "Контрагент")} ${p2pShortAddress(deal.counterparty_ever || deal.terms.ever_payer)} · ${datePart(Date.parse(deal.created_at))} ${timePart(Date.parse(deal.created_at))}`} on:click={() => !busy && onDealSelect(deal)}>
                <td class="obWhen"><button type="button" class="rowOpen" data-testid="otc-open-active-deal" aria-label={`${say("Open order", "Открыть ордер")} ${deal.terms.ever_amount} EVER`} on:click|stopPropagation={() => !busy && onDealSelect(deal)}><span class="status open"><i></i>{dealStage(deal)}</span><small class="openOrder">{say("Open order", "Открыть ордер")}</small></button></td>
                <td class="obPrice"><b>{formatPrice(saleRate(deal.terms.ever_amount, deal.terms.usdt_amount), numberLocale)}</b><small>{deal.terms.stablecoin || "USDT"}</small></td>
                <td class="obAmount">{formatEver(deal.terms.ever_amount, numberLocale)}</td>
                <td class="obTotal">{formatEver(deal.terms.usdt_amount, numberLocale)}<small>{deal.terms.stablecoin || "USDT"}</small></td>
              </tr>
            {:else}
              <tr class="emptyRow"><td colspan="4"><strong>{say("No active orders", "Активных ордеров нет")}</strong><small>{say("Accepted offers with a transfer in progress show up here.", "Принятые офферы с идущим переводом появятся здесь.")}</small></td></tr>
            {/each}
          </tbody>
        </table>
      </div>
    </section>
  {/if}
</div>

<style>
  .tradeTables { display:grid; grid-template-columns:minmax(0,1fr) minmax(0,1fr); gap:20px; padding:0 var(--otc-panel-padding,20px) 16px; }
  .tradeTables.withDeals { grid-template-columns:minmax(0,1fr) minmax(0,1fr) minmax(0,1.05fr); }
  .obTable { min-width:0; }
  .obTable[data-side="bids"] { order:-1; }
  .dealsTable { order:2; }
  .tableScroll { overflow-x:auto; }
  table { width:100%; min-width:340px; border-collapse:separate; border-spacing:0 4px; font-family:var(--font-mono); font-variant-numeric:tabular-nums; font-size:12px; }
  th { padding:0 12px 6px; color:var(--color-text-soft); font-size:11px; font-weight:500; line-height:1.35; text-align:right; white-space:nowrap; }
  th:first-child { width:34%; text-align:left; }
  th small { display:flex; align-items:center; justify-content:flex-end; gap:4px; color:var(--color-text-faint); font-size:9px; }
  th small img { width:12px; height:12px; flex:0 0 auto; border-radius:50%; object-fit:contain; }
  tbody td { padding:8px 12px; border-top:1px solid var(--color-border); border-bottom:1px solid var(--color-border); color:var(--color-text); text-align:right; white-space:nowrap; }
  tbody td:first-child { border-left:1px solid var(--color-border); border-radius:10px 0 0 10px; text-align:left; padding:0; }
  tbody td:last-child { border-right:1px solid var(--color-border); border-radius:0 10px 10px 0; }
  tbody tr { cursor:pointer; }
  tbody tr:hover td, tbody tr:focus-within td { background:var(--color-panel); }
  tbody tr.selected td { background:var(--color-accent-soft); }
  .rowOpen { display:grid; width:100%; height:100%; gap:2px; align-content:center; justify-content:start; justify-items:start; padding:8px 12px; border:0; background:transparent; color:inherit; font:inherit; text-align:left; cursor:pointer; }
  .rowOpen:focus-visible { outline:var(--focus-ring-width) solid var(--color-focus); outline-offset:-3px; }
  .obWhen small { color:var(--color-text-faint); font-size:9px; }
  .openOrder { display:inline-flex; align-items:center; padding:1px 6px; border:1px solid var(--color-accent-strong); border-radius:5px; background:var(--color-accent-soft); color:var(--color-text); font-family:var(--font-sans); font-size:9.5px; font-weight:650; }
  .obPrice { overflow:hidden; text-overflow:ellipsis; color:var(--color-text); }
  .obPrice i, .obTotal i { margin-left:.22em; font-style:normal; color:var(--color-text); opacity:.62; }
  .obPrice b { font-weight:650; }
  .obAmount,.obTotal { overflow:hidden; text-overflow:ellipsis; }
  .status { display:inline-flex; align-items:center; gap:5px; color:var(--color-text-soft); font-size:10px; }
  .status i { width:5px; height:5px; border-radius:50%; background:var(--color-text-faint); }
  .status.open, .status.filled { color:var(--color-good-ink); }
  .status.open i, .status.filled i { background:var(--otc-buy); }
  .status.closed { color:var(--color-text-soft); }
  .status.review { color:var(--color-warn); }
  .status.review i { background:var(--color-warn); }
  .emptyRow { cursor:default; }
  .emptyRow td { border-style:dashed; border-radius:10px; background:transparent; color:var(--color-text-faint); text-align:left; white-space:normal; }
  .emptyRow td:first-child { padding:8px 12px; }
  .emptyRow strong { display:block; color:var(--color-text-soft); font-size:12px; font-weight:600; }
  .emptyRow small { display:block; margin-top:5px; font-family:var(--font-sans); font-size:11px; line-height:1.5; }
  @media (max-width:1180px) { .tradeTables.withDeals { grid-template-columns:minmax(0,1fr) minmax(0,1fr); } }
  @media (max-width:900px) { .tradeTables, .tradeTables.withDeals { grid-template-columns:minmax(0,1fr); } }
  @media (max-width:520px) { .tradeTables { padding-right:12px; padding-left:12px; } table { font-size:10.5px; } th,tbody td { padding-right:8px; padding-left:8px; } .rowOpen { padding-right:8px; padding-left:8px; } .obAction { width:62px; } }
  @media (prefers-reduced-motion:reduce) { tbody td { transition:none; } }
</style>
