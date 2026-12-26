<script lang="ts">
  import { identiconDataUri } from "$lib/otc/identicon";
  import { p2pShortAddress } from "$lib/otc/p2p";

  export let address: string;
  export let avatar: string | undefined = undefined;
</script>

<span class="identity">
  <img class="obAvatar" src={avatar || identiconDataUri(address)} alt="" width="20" height="20" />
  <code title={address}>{p2pShortAddress(address)}</code>
</span>

<style>
  .identity { display:inline-flex; align-items:center; min-width:0; max-width:100%; gap:7px; }
  .obAvatar { flex:none; border-radius:5px; object-fit:cover; }
  code { min-width:0; overflow:hidden; text-overflow:ellipsis; white-space:nowrap; font:500 11px var(--font-mono); }
</style>
