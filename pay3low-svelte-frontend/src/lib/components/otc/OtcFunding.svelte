<script lang="ts">
  import { onMount } from "svelte";
  import { locale } from "$lib/i18n";
  import { p2pFormatUnits } from "$lib/otc/p2p";
  import type { OfferFunding } from "$lib/otc/public-offers";
  import { recoverNearOtcReference, request, sendAttempt, type Session } from "$lib/otc/service";

  export let id: string;
  export let session: Session;
  export let onClose: () => void;
  export let onUpdate: (state: string) => void;

  let order: OfferFunding | null = null;
  let active = false, busy = false, sent = false;
  let error = "", reference = "";
  $: say = (en: string, ru: string) => $locale === "ru" ? ru : en;
  $: statuses = new Map([
    ["prepared", say("Review deposit", "Проверьте депозит")],
    ["submitted", say("Waiting for confirmation", "Ожидаем подтверждения")],
    ["confirming", say("Waiting for confirmation", "Ожидаем подтверждения")],
    ["open", say("Order in the book", "Ордер в стакане")],
    ["taken", say("Matched · settling", "Пара найдена · идёт расчёт")],
    ["settled", say("Trade settled", "Сделка завершена")],
    ["refunding", say("Refund in progress", "Возвращаем средства")],
    ["refunded", say("Deposit returned", "Депозит возвращён")],
    ["expired", say("Deposit window closed", "Время депозита истекло")],
    ["failed", say("Transfer failed", "Перевод не прошёл")],
  ]);
  const pendingKey = `pay3flow.otc.sending.${id}`;
  function report(reason: unknown) {
    error = reason instanceof Error ? reason.message : String(reason);
  }
  async function refresh() {
    if (!active || busy) return;
    busy = true;
    try {
      const current = await request<OfferFunding>(`/offers/funding/${id}`, session.token);
      if (!active) return;
      if (current.state !== order?.state) {
        error = "";
        onUpdate(current.state);
      }
      order = current;
      sent = !!localStorage.getItem(pendingKey);
      const attempt = current.attempt;
      if (await recoverNearOtcReference(session.token, [attempt])) return;
      const hash = sessionStorage.getItem(`pay3flow.otc.reference.${attempt.id}`);
      if (current.state === "prepared" && hash && attempt.instructions.submit_path) {
        sent = true;
        await request(attempt.instructions.submit_path, session.token, { reference: hash });
      }
      if (current.state !== "prepared") localStorage.removeItem(pendingKey);
    } catch (reason) { report(reason); }
    finally { busy = false; }
  }

  async function send() {
    if (busy || !order || order.state !== "prepared" || sent) return;
    busy = true;
    error = "";
    try {
      // The order could have been funded in another tab since this review opened.
      const current = await request<OfferFunding>(`/offers/funding/${id}`, session.token);
      if (!active || current.state !== "prepared" || current.attempt.id !== order.attempt.id || localStorage.getItem(pendingKey)) return;
      await sendAttempt(session.token, current.attempt, () => {
        if (!active || localStorage.getItem(pendingKey)) throw new Error(say("Check the previous transfer.", "Проверьте предыдущий перевод."));
        // A provider can lose its response after broadcasting. Never auto-send again.
        localStorage.setItem(pendingKey, "1");
        sent = true;
      });
    } catch (reason) { report(reason); }
    finally { busy = false; void refresh(); }
  }

  async function track() {
    if (busy || !reference.trim() || !order?.attempt.instructions.submit_path) return;
    busy = true;
    try {
      await request(order.attempt.instructions.submit_path, session.token, { reference: reference.trim() });
    } catch (reason) { report(reason); }
    finally { busy = false; void refresh(); }
  }
  onMount(() => {
    active = true;
    void refresh();
    const timer = setInterval(() => {
      if (!order || !["settled", "refunded", "failed", "expired"].includes(order.state)) void refresh();
    }, 4000);
    return () => { active = false; clearInterval(timer); };
  });
</script>

<section class="funding" data-testid="otc-funding">
  {#if order}
    {@const leg = order.attempt.instructions.leg}
    {@const selling = order.terms.direction === "sell"}
    {@const token = order.terms.stablecoin ?? "USDT"}
    {@const policy = order.terms.fee_policy}
    {@const pending = order.state === "prepared" && sent}
    <strong role="status">{pending ? say("Checking transfer", "Проверяем перевод") : statuses.get(order.state)}</strong>
    <div class="summary">
      <span>{selling ? say("Sell EVER", "Продать EVER") : say("Buy EVER", "Купить EVER")}</span>
      <b>{order.terms.ever_amount} EVER</b>
      <span>{say("Seller receives", "Продавец получит")}</span><b>{order.terms.usdt_amount} {token}</b>
      {#if order.target_id}
        <span>{say("Mirror order", "Зеркальный ордер")}</span><b title={order.target_id}>#{order.target_id.slice(0,8)}</b>
      {/if}
      {#if !selling && policy}
        <span>{say("Service fee", "Комиссия сервиса")}</span><b>{p2pFormatUnits(policy.service_fee_units ?? policy.fee_units)} {token}</b>
        {#if policy.connection_fee_units && policy.connection_fee_units !== "0"}
          <span>WalletConnect</span><b>{p2pFormatUnits(policy.connection_fee_units)} {token}</b>
        {/if}
        {#if policy.route_cost_units && policy.route_cost_units !== "0"}
          <span>NEAR Intents</span><b>{p2pFormatUnits(policy.route_cost_units)} {token}</b>
        {/if}
      {:else if selling && leg.amount !== leg.transfer_amount}
        <span>{say("Network reserve", "Резерв сети")}</span><b>{p2pFormatUnits((BigInt(leg.transfer_amount) - BigInt(leg.amount)).toString(), 9)} EVER</b>
      {/if}
    </div>
    <div class="deposit">
      <span>{say("Deposit", "Депозит")} · {leg.chain}</span>
      <strong>{p2pFormatUnits(leg.transfer_amount, selling ? 9 : 6)} {selling ? "EVER" : token}</strong>
      <span>{say("Temporary wallet", "Временный кошелёк")}</span>
      <code>{leg.recipient}</code>
    </div>
    {#if order.state === "prepared" && !sent}
      <p>{order.target_id
        ? say("Only the selected order can match. If it is gone, your deposit will be returned.", "Сделка возможна только с выбранным ордером. Если он недоступен, депозит вернётся.")
        : say("Once confirmed, your order matches automatically or stays in the book.", "После подтверждения ордер исполнится автоматически или останется в стакане.")}</p>
      <button class="send" disabled={busy} on:click={send} data-testid="otc-send-deposit">{say("Send deposit", "Внести депозит")}</button>
    {:else if pending}
      <p>{say("Do not send twice. If the wallet closed, enter the transaction hash to resume tracking.", "Не отправляйте повторно. Если кошелёк закрылся, укажите хеш транзакции для проверки.")}</p>
      <input bind:value={reference} placeholder={say("Transaction hash", "Хеш транзакции")} />
      <button disabled={busy || !reference.trim()} on:click={track}>{say("Track transfer", "Проверить перевод")}</button>
    {:else if ["open", "submitted", "confirming", "taken", "refunding"].includes(order.state)}
      <p>{say("You can close this page. Processing continues in the background.", "Страницу можно закрыть. Обработка продолжится в фоне.")}</p>
    {/if}
    {#if !["submitted", "confirming"].includes(order.state)}
      <button disabled={busy} on:click={onClose}>{pending ? say("I did not send funds", "Я не отправлял средства") : order.state === "prepared" ? say("Back", "Назад") : say("New order", "Новый ордер")}</button>
    {/if}
  {:else}
    <p>{say("Checking deposit…", "Проверяем депозит…")}</p>
  {/if}
  {#if error}<p role="alert">{error}</p>{/if}
</section>

<style>
  .funding, .deposit { display: grid; min-width: 0; gap: 14px; padding: 18px; font-size: 13px; overflow-wrap: anywhere; }
  .summary { display: grid; grid-template-columns: 1fr auto; gap: 10px; align-items: baseline; }
  .summary b { text-align: right; font-family: var(--font-mono); font-weight: 500; }
  .deposit { border-radius: 12px; background: var(--color-panel); gap: 8px; }
  strong { font-size: 18px; }
  p, span { margin: 0; color: var(--color-text-soft); line-height: 1.5; }
  p[role="alert"] { color: var(--color-danger); }
  button, input { min-width: 0; border-radius: 10px; padding: 12px; border: 1px solid var(--color-border); background: transparent; color: inherit; }
  button { cursor: pointer; }
  button.send { background: var(--color-accent); color: #152016; font-weight: 600; }
  button:disabled { opacity: .6; cursor: default; }
</style>
