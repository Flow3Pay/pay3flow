<script lang="ts">
  import { onMount } from "svelte";
  import { locale } from "$lib/i18n";
  import { OtcRequestError, request } from "$lib/otc/service";
  import AddressQr from "./AddressQr.svelte";

  export let network: string;
  export let token = "";
  export let connect = false;
  export let onAddress: (address: string) => void;

  let link = "", failed = false, closed = false, timer = 0;
  $: say = (en: string, ru: string) => $locale === "ru" ? ru : en;

  async function start() {
    failed = false;
    try {
      const { reader, writer } = await request<{ reader: string; writer: string }>("/wallet/qr", "", { action: "start", network });
      if (closed) return;
      // The fragment is not sent in the page request. Keep the reader in this tab.
      link = `${location.origin}/otc/receive#${connect ? "connect/" : ""}${network}/${writer}`;
      const expires = Date.now() + 300_000;
      async function poll() {
        if (closed) return;
        try {
          const { address } = await request<{ address: string | null }>("/wallet/qr", "", { action: "read", reader });
          if (closed) return;
          if (address) return onAddress(address);
        } catch (error) {
          if (error instanceof OtcRequestError && error.status === 404) failed = true;
        }
        if (closed) return;
        if (Date.now() >= expires) failed = true;
        if (!failed) timer = window.setTimeout(poll, 1800);
      }
      timer = window.setTimeout(poll, 1800);
    } catch { failed = true; }
  }

  onMount(() => {
    void start();
    return () => { closed = true; clearTimeout(timer); };
  });
</script>

<div class="pair" data-testid="phone-qr">
  {#if failed}
    <button type="button" on:click={() => { link = ""; void start(); }}>{say("Get a new QR code", "Получить новый QR-код")}</button>
  {:else if link}
    <AddressQr address={link} {network} {token} />
    {connect
      ? say("Scan with your phone to connect a wallet for payouts", "Отсканируйте телефоном, чтобы подключить кошелёк для получения")
      : say("Scan with your phone to share your address", "Отсканируйте телефоном, чтобы передать адрес")}
  {:else}
    {say("Preparing QR code…", "Подготовка QR-кода…")}
  {/if}
</div>

<style>
  .pair { display: grid; gap: 8px; justify-items: center; text-align: center; font-size: 13px; }
  button { color: inherit; background: transparent; border: 1px solid var(--color-border); padding: 10px; border-radius: 10px; cursor: pointer; }
</style>
