<script lang="ts">
  import { authorizeDestination } from "$lib/otc/destination-key";
  import { onMount } from "svelte";
  import AddressQr from "../AddressQr.svelte";
  import QrAddressInput from "../QrAddressInput.svelte";
  import { networkLabel } from "$lib/otc/network";
  import { qrAddresses } from "$lib/wallet-dialog";
  import { locale } from "$lib/i18n";
  import { p2pFormatUnits } from "$lib/otc/p2p";
  import type { OfferFunding } from "$lib/otc/public-offers";
  import { recoverNearOtcReference, request, type Session } from "$lib/otc/service";

  export let id: string;
  export let session: Session;
  export let onClose: () => void;
  export let onUpdate: (state: string) => void;

  let order: OfferFunding | null = null;
  let active = false, busy = false, sent = false;
  let error = "", reference = "";
  $: say = (en: string, ru: string) => $locale === "ru" ? ru : en;
  $: statuses = new Map([
    ["prepared", say("Waiting for deposit", "Ожидаем депозит")],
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
  let dismissed = false, copied = false;
  let address = "", valid = false, sender = "", senderValid = false;
  $: instructions = order?.attempt.instructions;
  $: external = !!instructions?.qr_deposit;
  $: needsProof = external && (instructions?.leg.chain === "ton" || (instructions?.leg.chain === "near" && !instructions.leg.sender));
  $: deposit = external && order?.state === "prepared" && !sent;
  $: payout = !deposit && order?.destination_pending && ["prepared", "submitted", "confirming"].includes(order.state);
  $: destination = order?.terms.direction === "sell" ? order.terms.stablecoin_network || "ethereum" : "everscale";
  function open(node: HTMLDialogElement) {
    node.showModal();
    return { destroy: () => node.close() };
  }
  async function copyAddress(value: string) {
    try { await navigator.clipboard.writeText(value); copied = true; }
    catch { error = say("Copy the full address manually.", "Скопируйте полный адрес вручную.") + " " + value; }
  }
  async function bindAddress(network: string, value: string) {
    if (!instructions) throw new Error("Missing deposit instructions");
    const { leg } = instructions;
    const address = value.trim();
    const canonical = network === "solana" ? address : address.toLowerCase();
    const signature = network === leg.chain ? undefined : await authorizeDestination(id, leg.recipient, canonical);
    order = await request<OfferFunding>(`/offers/funding/${id}/address`, session.token, { network, address, signature });
  }
  async function proceed() {
    if (busy || !order || !instructions) return;
    busy = true;
    error = "";
    try {
      if (deposit) {
        if (needsProof) {
          if (!instructions.leg.sender) await bindAddress(instructions.leg.chain, sender);
          await request(instructions.submit_path!, session.token, { reference: reference.trim() });
        }
        // This only hides the payment prompt. Chain evidence controls publication.
        localStorage.setItem(pendingKey, "1");
        sent = true;
      } else if (payout && valid) {
        await bindAddress(destination, address);
      }
    } catch (reason) { report(reason); }
    finally { busy = false; }
  }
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
      if (!order && current.destination_pending) {
        const network = current.terms.direction === "sell" ? current.terms.stablecoin_network || "ethereum" : "everscale";
        address = $qrAddresses[network] || "";
      }
      order = current;
      sent = !!localStorage.getItem(pendingKey);
      const attempt = current.attempt;
      if (!attempt.instructions.qr_deposit && await recoverNearOtcReference(session.token, [attempt])) return;
      const hash = sessionStorage.getItem(`pay3flow.otc.reference.${attempt.id}`);
      if (current.state === "prepared" && hash && attempt.instructions.submit_path) {
        sent = true;
        await request(attempt.instructions.submit_path, session.token, { reference: hash });
      }
      if (current.state !== "prepared") localStorage.removeItem(pendingKey);
    } catch (reason) { report(reason); }
    finally { busy = false; }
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
    <div class="amount">
      <span>{leg.chain}</span>
      <b>{p2pFormatUnits(leg.transfer_amount, selling ? 9 : 6)} {selling ? "EVER" : token}</b>
    </div>
    <details>
      <summary>{say("Deposit details", "Детали депозита")}</summary>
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
      <span>{selling ? say("Temporary wallet", "Временный кошелёк") : say("Deposit address", "Адрес депозита")}</span>
      <code>{leg.recipient}</code>
    </details>
    {#if deposit || payout}
      {#if dismissed}
        <button on:click={() => dismissed = false}>{deposit ? say("Show deposit QR", "Показать QR депозита") : say("Enter payout address", "Указать адрес получения")}</button>
      {:else}
        <dialog use:open on:cancel={() => dismissed = true} aria-labelledby="qr-title" data-testid="otc-qr">
          <div class="content">
            <button class="close" aria-label={say("Close", "Закрыть")} on:click={() => dismissed = true}>×</button>
            {#if deposit}
              {@const asset = selling ? "EVER" : token}
              <span class="network">{networkLabel(leg.chain)} · {selling ? say("Temporary wallet", "Временный кошелёк") : say("Deposit address", "Адрес депозита")}</span>
              <h2 id="qr-title">{say("Send", "Отправьте")} {p2pFormatUnits(leg.transfer_amount, selling ? 9 : 6)} {asset}</h2>
              <AddressQr address={leg.recipient} network={leg.chain} token={asset} />
              <div class="address">
                <code title={leg.recipient}>{leg.recipient.slice(0, 9)}…{leg.recipient.slice(-7)}</code>
                <button data-testid="qr-copy" on:click={() => copyAddress(leg.recipient)}>{copied ? say("Copied", "Скопировано") : say("Copy", "Копировать")}</button>
              </div>
              <p>{say("Send the exact amount once from your own wallet. Refunds go to the sender.", "Отправьте точную сумму один раз со своего кошелька. Возврат поступит отправителю.")}
                {selling ? say(" Use a non-bounceable transfer.", " Отправляйте без отскока (bounce off).") : ""}
              </p>
              <p>{say("Send before", "Отправьте до")} <time datetime={order.expires_at}>{new Date(order.expires_at).toUTCString()}</time></p>
              {#if needsProof}
                {#if !leg.sender}
                  <QrAddressInput network={leg.chain} label={say("Sender address", "Адрес отправителя")} bind:value={sender} bind:valid={senderValid} disabled={busy} />
                {/if}
                <input bind:value={reference} placeholder={say("Transaction hash", "Хеш транзакции")} disabled={busy} />
              {/if}
              <button class="next" disabled={busy || (needsProof && (!reference.trim() || (!leg.sender && !senderValid)))} on:click={proceed}>{say("I’ve sent the transfer", "Я отправил перевод")}</button>
            {:else}
              <span class="network">{networkLabel(destination)}</span>
              <h2 id="qr-title">{say("Receive", "Получить")} {selling ? order.terms.usdt_amount : order.terms.ever_amount} {selling ? token : "EVER"}</h2>
              <QrAddressInput autoScan payout token={selling ? token : "EVER"} network={destination} label={say("Your payout address", "Ваш адрес получения")} bind:value={address} bind:valid disabled={busy} />
              <p>{say("Check the network and full address. You cannot change it after confirmation.", "Проверьте сеть и полный адрес. После подтверждения изменить его нельзя.")}</p>
              <button class="next" disabled={busy || !valid} on:click={proceed}>{say("Confirm address", "Подтвердить адрес")}</button>
            {/if}
            {#if error}<p role="alert">{error}</p>{/if}
          </div>
        </dialog>
      {/if}
    {:else if pending && external}
      <p>{say("Watching for the deposit. Do not send a second transfer.", "Проверяем поступление средств. Не отправляйте повторно.")}</p>
    {:else if pending}
      <p>{say("Do not send twice. If the wallet closed, enter the transaction hash to resume tracking.", "Не отправляйте повторно. Если кошелёк закрылся, укажите хеш транзакции для проверки.")}</p>
      <input bind:value={reference} placeholder={say("Transaction hash", "Хеш транзакции")} />
      <button disabled={busy || !reference.trim()} on:click={track}>{say("Track transfer", "Проверить перевод")}</button>
    {:else if !session.guest && ["open", "submitted", "confirming", "taken", "refunding"].includes(order.state)}
      <p>{say("You can close this page. Processing continues in the background.", "Страницу можно закрыть. Обработка продолжится в фоне.")}</p>
    {/if}
    {#if session.guest && ["prepared", "submitted", "confirming", "open", "taken"].includes(order.state)}
      <p>{say("Keep this tab open to manage your guest order.", "Оставьте вкладку открытой для управления гостевым ордером.")}</p>
    {/if}
    {#if !["submitted", "confirming"].includes(order.state) && !payout}
      <button disabled={busy} on:click={onClose}>{pending ? say("I did not send funds", "Я не отправлял средства") : order.state === "prepared" ? say("Back", "Назад") : say("New order", "Новый ордер")}</button>
    {/if}
  {:else}
    <p>{say("Checking deposit…", "Проверяем депозит…")}</p>
  {/if}
  {#if error}<p role="alert">{error}</p>{/if}
</section>

<style>
  dialog { position: fixed; width: min(400px, 94vw); max-height: 94dvh; margin: auto; padding: 0; box-sizing: border-box; border: 1px solid var(--color-border-strong); border-radius: 22px; background: var(--exchange-card-bg); color: var(--color-text); }
  dialog::backdrop { background: #060910a6; backdrop-filter: blur(4px); }
  .content { display: grid; gap: 14px; padding: 26px 22px 20px; text-align: center; }
  .network { padding: 0 23px; }
  h2 { margin: 0; font-size: 23px; line-height: 1.2; }
  .close { position: absolute; top: 11px; right: 12px; padding: 5px 10px; border: none; font-size: 22px; }
  .address { display: flex; gap: 10px; justify-content: space-between; align-items: center; padding-left: 12px; border-radius: 10px; background: var(--color-surface); border: 1px solid var(--color-border); }
  .address button { border: none; color: var(--color-accent-text); }
  .next { background: var(--color-accent); color: #152016; border: none; font-size: 15px; font-weight: 650; }
  .funding { display: grid; min-width: 0; gap: 8px; padding: 14px 18px; border: 1px solid var(--color-border-strong); border-radius: var(--otc-card-radius, 15px); background: var(--exchange-card-bg); font-size: 13px; overflow-wrap: anywhere; }
  .amount, .summary { display: grid; grid-template-columns: 1fr auto; gap: 10px; align-items: baseline; }
  b { text-align: right; font-family: var(--font-mono); font-weight: 500; }
  .summary { margin: 10px 0; }
  summary { cursor: pointer; }
  code { display: block; }
  strong { font-size: 18px; }
  p, span { margin: 0; color: var(--color-text-soft); line-height: 1.5; }
  p[role="alert"] { color: var(--color-danger); }
  button, input { min-width: 0; border-radius: 10px; padding: 12px; border: 1px solid var(--color-border); background: transparent; color: inherit; }
  button { cursor: pointer; }
  button:disabled { opacity: .6; cursor: default; }
</style>
