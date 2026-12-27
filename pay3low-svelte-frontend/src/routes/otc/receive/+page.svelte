<script lang="ts">
  import { onMount } from "svelte";
  import WalletMenu from "$lib/components/WalletMenu.svelte";
  import { chooseWalletConnection } from "$lib/wallet-dialog";
  import QrAddressInput from "$lib/components/QrAddressInput.svelte";
  import { locale } from "$lib/i18n";
  import { networkLabel } from "$lib/otc/network";
  import { request } from "$lib/otc/service";
  import { walletFamilyForNetwork } from "$lib/wallet-address";

  let network = "", writer = "", address = "", connect = false;
  const controller = new AbortController();
  let valid = false, busy = false, sent = false, failed = false;
  $: say = (en: string, ru: string) => $locale === "ru" ? ru : en;

  onMount(() => {
    const match = /^#(connect\/)?([a-z0-9-]+)\/([a-f0-9]{8}-[a-f0-9]{4}-4[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12})$/.exec(location.hash);
    if (!match || !walletFamilyForNetwork(match[2])) {
      failed = true;
      return;
    }
    connect = !!match[1];
    network = match[2];
    writer = match[3];
    if (connect) void connectPhone();
    return () => controller.abort();
  });

  async function connectPhone() {
    if (busy) return;
    busy = true;
    // The normal provider prompt runs on the phone. Even a previously
    // authorized account needs explicit consent before sharing its address.
    const selection = await chooseWalletConnection([network], controller.signal);
    if (selection) {
      address = selection.wallet.address;
      valid = true;
    }
    busy = false;
  }

  async function send() {
    if (!valid || busy) return;
    busy = true;
    failed = false;
    try {
      await request("/wallet/qr", "", { action: "send", writer, network, address: address.trim() });
      sent = true;
    } catch { failed = true; }
    finally { busy = false; }
  }
</script>

<svelte:head><title>Pay3Flow · QR</title><meta name="robots" content="noindex" /></svelte:head>
<main data-no-scramble>
  <h1>Pay3Flow · {networkLabel(network)}</h1>
  {#if sent}
    <p role="status">{connect
      ? say("Wallet connected for payouts. Return to your other device.", "Кошелёк подключён для получения. Вернитесь на другое устройство.")
      : say("Check and confirm the address on your other device.", "Проверьте и подтвердите адрес на другом устройстве.")}</p>
  {:else if connect}
    <WalletMenu dialogOnly />
    {#if address}
      <p>{say("Share this wallet’s public address for payouts with the device showing the code?", "Передать публичный адрес этого кошелька для получения средств на устройство, где открыт код?")}</p>
      <code>{address}</code>
      <button type="button" disabled={busy} on:click={send}>{say("Confirm connection", "Подтвердить подключение")}</button>
    {:else if !busy}
      <button type="button" on:click={connectPhone}>{say("Connect wallet", "Подключить кошелёк")}</button>
    {/if}
  {:else if network}
    <p>{say("Share only your public address with the device showing this code.", "Передайте только публичный адрес на устройство, где открыт этот код.")}</p>
    <QrAddressInput autoScan {network} label={say("Your payout address", "Ваш адрес получения")} bind:value={address} bind:valid disabled={busy} />
    <button type="button" disabled={busy || !valid} on:click={send}>{say("Share address", "Передать адрес")}</button>
  {/if}
  {#if failed}<p role="alert">{say("Unable to share. Scan a new code on your other device.", "Не удалось передать адрес. Отсканируйте новый код на другом устройстве.")}</p>{/if}
</main>

<style>
  main { max-width: 400px; margin: 8dvh auto; padding: 24px; display: grid; gap: 16px; color: var(--color-text); }
  code { overflow-wrap: anywhere; }
  h1 { font-size: 22px; }
  p { margin: 0; line-height: 1.5; }
  button { padding: 14px; border: none; border-radius: 12px; background: var(--color-accent); color: #101010; cursor: pointer; }
  button:disabled { opacity: .5; cursor: default; }
</style>
