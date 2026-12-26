<script lang="ts">
  import { identiconDataUri } from "$lib/otc/identicon";
  import { p2pShortAddress } from "$lib/otc/p2p";

  export let address: string;
  export let avatar: string | undefined = undefined;
</script>

<span class="identity">
  <img class="obAvatar" src={avatar || identiconDataUri(address)} alt="" width="18" height="18" />
  <code title={address}>{p2pShortAddress(address)}</code>
</span>

<style>
  .identity { display:inline-flex; align-self:stretch; align-items:center; min-width:0; max-width:100%; gap:6px; }
  .obAvatar { flex:none; border-radius:5px; object-fit:cover; }
  code { min-width:0; overflow:hidden; text-overflow:ellipsis; white-space:nowrap; font:700 11px var(--font-mono); }
  :global(.obOwner) .identity { flex:1; }
  :global(.obOwner) code { flex:1; align-content:center; height:100%; border-left:1px solid var(--edge); padding-inline:3px; }
</style>
