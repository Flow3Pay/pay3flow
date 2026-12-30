<script lang="ts">
  import { onDestroy, onMount, tick } from "svelte";
  import AddressQr from "./AddressQr.svelte";
  import PhoneQr from "./PhoneQr.svelte";
  import { locale } from "$lib/i18n";
  import { networkLabel } from "$lib/otc/network";
  import { isValidWalletAddress } from "$lib/wallet-address";

  export let network: string;
  export let value = "";
  export let valid = false;
  export let label: string;
  export let disabled = false;
  export let autoScan = false;
  export let payout = false;
  export let token = "";

  let video: HTMLVideoElement;
  let stream: MediaStream | undefined;
  let scanning = false, generation = 0, timer = 0, error = "";
  $: say = (en: string, ru: string) => $locale === "ru" ? ru : en;
  $: valid = network === "everscale"
    ? /^0:(?!0{64}$)[\da-f]{64}$/i.test(value.trim())
    : isValidWalletAddress(network, value.trim());

  function stop() {
    generation++;
    clearTimeout(timer);
    stream?.getTracks().forEach(track => track.stop());
    stream = undefined;
    scanning = false;
  }
  onMount(() => {
    // A saved address is ready for review. Never overwrite it with a camera frame.
    if (autoScan && !value.trim()) void scan();
  });
  onDestroy(stop);

  function fromPhone(address: string) {
    if (value.trim()) return;
    stop();
    error = "";
    value = address;
  }

  // No image or video data leaves the browser. Never follow URLs from a code.
  async function decode(source: CanvasImageSource, width: number, height: number, revision: number) {
    const { default: jsQR } = await import("jsqr");
    if (revision !== generation || !width || !height) return false;
    const canvas = document.createElement("canvas");
    const scale = Math.min(1, 960 / Math.max(width, height));
    canvas.width = Math.round(width * scale);
    canvas.height = Math.round(height * scale);
    const ctx = canvas.getContext("2d")!;
    ctx.drawImage(source, 0, 0, canvas.width, canvas.height);
    const pixels = ctx.getImageData(0, 0, canvas.width, canvas.height);
    const code = jsQR(pixels.data, pixels.width, pixels.height);
    if (!code) return false;
    value = code.data.trim();
    stop();
    return true;
  }

  async function scan() {
    stop();
    const revision = generation;
    scanning = true;
    error = "";
    try {
      const camera = await navigator.mediaDevices.getUserMedia({ video: { facingMode: { ideal: "environment" } } });
      if (generation !== revision) {
        camera.getTracks().forEach(track => track.stop());
        return;
      }
      stream = camera;
      await tick();
      if (generation !== revision) return;
      video.srcObject = camera;
      await video.play();
      const frame = async () => {
        if (revision !== generation) return;
        try {
          if (await decode(video, video.videoWidth, video.videoHeight, revision)) return;
          if (revision === generation) timer = window.setTimeout(frame, 300);
        } catch { failed(); }
      };
      await frame();
    } catch { failed(); }
    function failed() {
      if (generation !== revision) return;
      stop();
      error = say("Camera unavailable. Paste or type your address.", "Камера недоступна. Вставьте или введите адрес.");
    }
  }

  async function paste(event: ClipboardEvent) {
    const file = event.clipboardData?.files[0];
    if (!file?.type.startsWith("image/")) return;
    event.preventDefault();
    stop();
    error = "";
    const revision = generation;
    try {
      const bitmap = await createImageBitmap(file);
      try { if (await decode(bitmap, bitmap.width, bitmap.height, revision)) return; }
      finally { bitmap.close(); }
    } catch { /* Show the same fallback for unreadable files and missing codes. */ }
    if (revision === generation) error = say("Could not read a QR code.", "Не удалось прочитать QR-код.");
  }
</script>

<div class="entry">
  {#if payout}
    {#if valid}
      <AddressQr address={value.trim()} {network} {token} />
    {:else if !value.trim()}
      {#key network}<PhoneQr {network} {token} onAddress={fromPhone} />{/key}
    {/if}
  {/if}
  {#if scanning}
    <div class="scanner">
      <video bind:this={video} muted playsinline></video>
      {say("Point the camera at your wallet’s QR code", "Наведите камеру на QR-код вашего кошелька")}
    </div>
  {/if}
  <label>{label}
    <textarea rows="2" bind:value {disabled} autocomplete="off" spellcheck="false" placeholder={networkLabel(network)}
      on:paste={paste} on:input={() => { stop(); error = ""; }}></textarea>
  </label>
  <div class="actions">
    {#if scanning || !autoScan || (!valid && !error)}
      <button type="button" {disabled} on:click={scanning ? stop : scan}>
        {scanning ? say("Stop camera", "Остановить камеру") : autoScan ? say("Use camera", "Включить камеру") : say("Scan QR", "Сканировать QR")}
      </button>
    {/if}
  </div>
  {#if error || (value.trim() && !valid)}
    <span role="alert" class:hint={payout && !value.trim()}>{error || say(`Enter a valid ${networkLabel(network)} address.`, `Введите корректный адрес ${networkLabel(network)}.`)}</span>
  {/if}
</div>

<style>
  .entry, label { display: grid; gap: 10px; min-width: 0; text-align: left; }
  textarea { width: 100%; box-sizing: border-box; padding: 12px; border-radius: 10px; border: 1px solid var(--color-border-strong); font: 14px/1.5 var(--font-mono); background: transparent; color: inherit; overflow-wrap: anywhere; resize: vertical; }
  .actions { display: flex; gap: 8px; }
  .entry :global(.code) { width: min(100%, 228px, 28dvh); }
  button { flex: 1; position: relative; display: grid; place-items: center; border: 1px solid var(--color-border); border-radius: 10px; background: transparent; color: inherit; cursor: pointer; padding: 12px 4px; }
  .scanner { display: grid; justify-items: center; gap: 8px; text-align: center; }
  video { width: min(100%, 18dvh); aspect-ratio: 1; object-fit: cover; background: #060910; border-radius: 12px; }
  span { color: var(--color-danger); }
  .hint { color: var(--color-text-faint); font-size: 13px; }
</style>
