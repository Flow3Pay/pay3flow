<script lang="ts">
  import { qrcode } from "qrdx/svelte";
  import { assetIcon, networkIcon } from "$lib/icons";
  import { networkLabel } from "$lib/otc/network";

  export let address: string;
  export let network: string;
  export let token = "";
  $: chain = networkLabel(network);
</script>

<div class="code" data-testid="address-qr">
  <div use:qrcode={{ value: address, size: 288, level: "H", margin: 4,
    bodyPattern: "circle", cornerEyePattern: "extra-rounded", cornerEyeDotPattern: "rounded" }}></div>
  <div class="logo">
    {#if token}<img src={assetIcon(token)} alt={token} />{/if}
    <img class:badge={!!token} src={networkIcon(chain)} alt={chain} />
  </div>
</div>

<style>
  .code { position: relative; width: min(100%, 288px, 42dvh); margin: auto; background: white; border-radius: 18px; overflow: hidden; }
  .code :global(svg) { display: block; width: 100%; height: auto; }
  .logo { position: absolute; inset: 41%; border-radius: 50%; background: white; }
  img { width: 100%; height: 100%; object-fit: contain; border: 3px solid white; border-radius: 50%; box-sizing: border-box; }
  .badge { position: absolute; right: -8%; bottom: -5%; width: 51%; height: 51%; border-width: 2px; background: white; }
</style>
