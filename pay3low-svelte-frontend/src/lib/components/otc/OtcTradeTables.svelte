<script lang="ts">
  import { locale } from "$lib/i18n";
  import { tradeRow } from "$lib/otc/market";
  import { terminalStates } from "$lib/otc/terminal";
  import { offerDirection, offerOwner, offerStablecoin, saleRate, type PublicOffer } from "$lib/otc/public-offers";
  import type { P2pDeal } from "$lib/otc/p2p";
  import OtcOrderOwner from "./OtcOrderOwner.svelte";
  import OtcOrderValue from "./OtcOrderValue.svelte";
  import type { Direction, Trade } from "$lib/otc/service";
  export let trades: Trade[] = [];
  export let offers: PublicOffer[] = [];
  /** Live P2P deals; `null` keeps the column out of the history tab. */
  export let deals: P2pDeal[] | null = null;
  export let onDealSelect: (deal: P2pDeal) => void = () => {};
  export let selectedId = "";
  export let busy = false;
  export let walletDealId = "";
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
    offer?: PublicOffer;
    owner?: string;
  };
  $: say = (en: string, ru: string) => $locale === "ru" ? ru : en;
  $: listTitle = deals === null ? say("History", "История") : say("Open orders", "Открытые ордера");
  $: tradeItems = trades.map(trade => {
    const row = tradeRow(trade);
    return { key: `trade:${trade.id}`, kind: "trade", direction: trade.terms.direction, time: row.time, price: row.price, amount: row.amount, total: row.total, stablecoin: "USDT", state: trade.state, id: trade.id, owner: trade.terms.customer_ever || trade.terms.customer_usdt } as Item;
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
  // One list for both sides: the direction is a tag on each row, not a column.
  $: items = [...tradeItems, ...offerItems].sort((a, b) => (b.time ?? 0) - (a.time ?? 0));
  $: dealItems = deals ? [...deals].sort((a, b) => Date.parse(b.created_at || "") - Date.parse(a.created_at || "")) : [];
  const PAGE_SIZE = 10;
  let visibleCount = PAGE_SIZE;
  $: {
    // History starts paginated at PAGE_SIZE rows; each press reveals PAGE_SIZE more.
    const count = items.length;
    if (visibleCount > count && visibleCount > PAGE_SIZE) visibleCount = PAGE_SIZE;
  }
  $: visibleItems = deals === null ? items.slice(0, visibleCount) : items;
  $: hasMore = deals === null && visibleItems.length < items.length;
  const labels: Record<string, string> = {
    open: "Open", quoted: "Open", booking_pending: "Booking pending", accepted: "Accepted", funded: "Funded",
    payment_confirming: "Confirming", payout_pending: "Payout pending", review: "Review",
    completed: "Filled", refunded: "Refunded", rejected: "Rejected", expired: "Expired", cancelled: "Cancelled",
  };
  function statusLabel(state: string) { return labels[state] ?? state.replaceAll("_", " "); }
  /** Risk-free wording for a row: which leg the deal is waiting on. */
  function dealStage(deal: P2pDeal) {
    if (deal.terms.background) return say("Settling", "Идёт расчёт");
    const token = deal.terms.stablecoin || "USDT";
    return deal.state === "payment_pending" ? say(`Awaiting ${token}`, `Ждёт ${token}`) : say("Awaiting EVER", "Ждёт EVER");
  }
  function statusClass(state: string) {
    if (state === "completed") return "filled";
    if (["refunded", "rejected", "expired", "cancelled"].includes(state)) return "closed";
    if (state === "review") return "review";
    return terminalStates.has(state) ? "closed" : "open";
  }
  function datePart(time: number | null) { return time === null ? "—" : new Date(time).toLocaleDateString($locale === "ru" ? "ru-RU" : "en-GB", { day: "2-digit", month: "short", year: "numeric", timeZone: "UTC" }); }
  function timePart(time: number | null) { return time === null ? "" : new Date(time).toLocaleTimeString($locale === "ru" ? "ru-RU" : "en-GB", { hour: "2-digit", minute: "2-digit", hour12: false, timeZone: "UTC" }); }
  function open(item: Item) {
    if (item.kind === "offer" && item.offer) onOfferSelect(item.offer);
    else onSelect(item.id);
  }
  function sideLabel(direction: Direction) { return direction === "buy" ? say("Buy", "Покупка") : say("Sell", "Продажа"); }
  function loadMore() { visibleCount += PAGE_SIZE; }
</script>

{#snippet columns(title: string, count: number)}
  <thead><tr>
    <th>{title}</th>
    {#if count}
      <th>{say("Price", "Цена")}</th>
      <th>{say("Amount", "Объём")}</th>
      <th>{say("Total", "Всего")}</th>
      <th>{say("Action", "Действие")}</th>
    {/if}
  </tr></thead>
{/snippet}

{#snippet values(token: string, price: string, amount: string, total: string)}
  <td><OtcOrderValue {token} value={price} price /></td>
  <td><OtcOrderValue token="EVER" value={amount} /></td>
  <td><OtcOrderValue {token} value={total} /></td>
{/snippet}

{#snippet orderInfo(address: string | undefined, avatar: string | undefined, side: Direction, state: string, label: string, time: number | null)}
  <td class="obWhen">
    {#if address}<OtcOrderOwner {address} {avatar} />{/if}
    <span class="rowHead">
      <span class="side {side}">{sideLabel(side)}</span>
      <span class="status {statusClass(state)}"><i></i>{label}</span>
    </span>
    <small>{datePart(time)} · {timePart(time)}</small>
  </td>
{/snippet}

{#snippet orderTable(rows: Item[])}
  <section class="obTable" data-side="orders" aria-label={listTitle}>
    <div class="tableScroll">
      <table>
        {@render columns(listTitle, rows.length)}
        <tbody>
          {#each rows as item (item.key)}
            <tr class:selected={item.kind === "trade" && item.id === selectedId} data-kind={item.kind} data-testid="otc-order-row" title={item.kind === "offer" && item.owner ? item.owner : `${datePart(item.time)} ${timePart(item.time)}`} on:click={() => !busy && open(item)}>
              {@render orderInfo(item.owner, item.offer?.seller_avatar, item.direction, item.state, statusLabel(item.state), item.time)}
              {@render values(item.stablecoin, item.price, item.amount, item.total)}
              <td class="obAction">
                <button type="button" class="openButton" disabled={busy} on:click|stopPropagation={() => open(item)}
                  aria-label={`${say("Details", "Детали")} · ${sideLabel(item.direction)} ${item.amount} EVER · ${item.id}`}>
                  {say("Details", "Детали")}
                </button>
              </td>
            </tr>
          {:else}
            <tr class="emptyRow"><td colspan="5"><strong>{emptyTitle || say("No open orders yet", "Открытых ордеров пока нет")}</strong>{#if emptyHint}<small>{emptyHint}</small>{/if}</td></tr>
          {/each}
          {#if hasMore}
            <tr class="moreRow"><td colspan="5"><button type="button" class="moreButton" data-testid="otc-history-load-more" aria-label={say("Show 10 more orders", "Показать ещё 10 ордеров")} on:click={loadMore}><svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="M18.0699 14.4297L11.9999 20.4997L5.92993 14.4297" stroke="currentColor" stroke-width="1.5" stroke-miterlimit="10" stroke-linecap="round" stroke-linejoin="round" /><path d="M12 3.5V20.33" stroke="currentColor" stroke-width="1.5" stroke-miterlimit="10" stroke-linecap="round" stroke-linejoin="round" /></svg><span>{say("Show 10 more", "Показать ещё 10")}</span></button></td></tr>
          {/if}
        </tbody>
      </table>
    </div>
  </section>
{/snippet}

<div class="tradeTables" class:withDeals={!!deals}>
  <!-- Both sides share one list; direction is a tag per row. -->
  {@render orderTable(visibleItems)}
  {#if deals}
    <!-- Deals in flight read as the second column, each row with its own open button. -->
    <section class="obTable dealsTable" data-side="deals" aria-label={say("Active orders", "Активные ордера")}>
      <div class="tableScroll">
        <table>
          {@render columns(say("Active orders", "Активные ордера"), dealItems.length)}
          <tbody>
            {#each dealItems as deal (deal.id)}
              {@const side = deal.terms.background && deal.role === "taker" ? "buy" : deal.terms.direction}
              {@const canOpen = !busy || deal.id === walletDealId}
              {@const sellsEver = deal.role === "owner" ? deal.terms.direction === "sell" : deal.terms.direction === "buy"}
              {@const counterparty = deal.counterparty_ever || (sellsEver ? deal.terms.ever_payee : deal.terms.ever_payer)}
              <tr data-kind="deal" data-testid="otc-active-deal-row" data-direction={side} title={`${say("Counterparty", "Контрагент")} ${counterparty}`} on:click={() => canOpen && onDealSelect(deal)}>
                {@render orderInfo(counterparty, deal.counterparty_avatar, side, "open", dealStage(deal), Date.parse(deal.created_at))}
                {@render values(deal.terms.stablecoin || "USDT", saleRate(deal.terms.ever_amount, deal.terms.usdt_amount), deal.terms.ever_amount, deal.terms.usdt_amount)}
                <td class="obAction"><button type="button" class="openButton" data-testid="otc-open-active-deal" disabled={!canOpen} on:click|stopPropagation={() => canOpen && onDealSelect(deal)}>{say("Open", "Открыть")}</button></td>
              </tr>
            {:else}
              <tr class="emptyRow"><td colspan="5"><strong>{say("No active orders", "Активных ордеров нет")}</strong><small>{say("Accepted offers with a transfer in progress show up here.", "Принятые офферы с идущим переводом появятся здесь.")}</small></td></tr>
            {/each}
          </tbody>
        </table>
      </div>
    </section>
  {/if}
</div>

<style>
  .tradeTables { display:grid; grid-template-columns:minmax(0,1fr); gap:20px; padding:0 var(--otc-panel-padding,20px) 16px; }
  .tradeTables.withDeals { grid-template-columns:minmax(0,1.25fr) minmax(0,1fr); }
  .obTable { min-width:0; container-type:inline-size; }
  table, thead, tbody { display:block; }
  table { width:100%; font-family:var(--font-mono); font-variant-numeric:tabular-nums; font-size:12px; }
  tr { display:grid; grid-template-columns:minmax(150px,1.65fr) repeat(3,minmax(0,1fr)) 76px; align-items:center; padding:7px 8px; border:1px solid transparent; text-align:center; }
  th { color:var(--color-text-soft); font-size:11px; font-weight:500; line-height:1.35; }
  th:first-child { text-align:left; }
  tbody tr { margin-top:5px; border-color:var(--color-border); border-radius:8px; background:var(--color-panel-soft); cursor:pointer; }
  tbody tr:hover, tbody tr:focus-within { background:var(--color-panel); }
  tbody tr.selected { background:var(--color-accent-soft); }
  td { min-width:0; padding:0; }
  tr[data-kind] td:not(.obWhen, .obAction) { padding:6px 4px; border-left:1px solid var(--color-border); }
  .obWhen { display:flex; flex-wrap:wrap; align-items:center; gap:3px 8px; text-align:left; }
  .obWhen small { color:var(--color-text-faint); font-size:9px; }
  .rowHead { display:flex; align-items:center; gap:6px; flex-wrap:wrap; }
  .side { padding:0 5px; border-radius:4px; font-family:var(--font-sans); font-size:9px; font-weight:700; letter-spacing:.04em; text-transform:uppercase; background:var(--color-panel); color:var(--color-text-soft); }
  .side.buy { background:var(--otc-buy-soft); color:var(--color-good-ink); }
  .side.sell { background:var(--otc-sell-soft); color:var(--otc-sell); }
  .openButton { width:100%; min-height:32px; padding:4px; border:1px solid var(--color-border-strong); border-radius:6px; background:var(--color-paper); color:var(--color-text); font-family:var(--font-sans); font-size:10.5px; font-weight:650; white-space:nowrap; }
  .openButton:hover:not(:disabled) { border-color:var(--color-accent-strong); background:var(--color-accent-soft); }
  .openButton:disabled { opacity:.45; cursor:default; }
  .openButton:focus-visible { outline:var(--focus-ring-width) solid var(--color-focus); outline-offset:2px; }
  .status { display:inline-flex; align-items:center; gap:5px; color:var(--color-text-soft); font-size:10px; }
  .status i { width:5px; height:5px; border-radius:50%; background:var(--color-text-faint); }
  .status.open, .status.filled { color:var(--color-good-ink); }
  .status.open i, .status.filled i { background:var(--otc-buy); }
  .status.closed { color:var(--color-text-soft); }
  .status.review { color:var(--color-warn); }
  .status.review i { background:var(--color-warn); }
  .emptyRow, .moreRow { display:block; cursor:default; border-style:dashed; background:transparent; }
  .emptyRow td { display:block; color:var(--color-text-faint); text-align:left; }
  .emptyRow strong { display:block; color:var(--color-text-soft); font-size:12px; font-weight:600; }
  .emptyRow small { display:block; margin-top:5px; font-family:var(--font-sans); font-size:11px; line-height:1.5; }
  .moreRow td { display:block; }
  .moreButton { display:inline-flex; align-items:center; gap:6px; padding:6px 14px 6px 10px; border:1px solid var(--color-border-strong); border-radius:8px; background:var(--color-paper); color:var(--color-text); font-family:var(--font-sans); font-size:11px; font-weight:650; white-space:nowrap; }
  .moreButton svg { width:18px; height:18px; flex:0 0 auto; }
  .moreButton:hover { border-color:var(--color-accent-strong); background:var(--color-accent-soft); }
  .moreButton:focus-visible { outline:var(--focus-ring-width) solid var(--color-focus); outline-offset:2px; }
  @media (max-width:1180px) { .tradeTables.withDeals { grid-template-columns:minmax(0,1fr); } }
  @media (max-width:520px) { .tradeTables { padding-inline:12px; } }
  @container (max-width:460px) {
    tr { grid-template-columns:repeat(3,minmax(0,1fr)); row-gap:8px; font-size:11px; }
    th:first-child { grid-column:1 / -1; }
    th:last-child:not(:first-child) { display:none; }
    tr[data-kind] td:nth-child(2) { border-left:0; }
    .obWhen { grid-column:1 / 3; grid-row:2; }
    .obAction { grid-column:3; grid-row:2; }
  }
</style>
