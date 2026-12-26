<script lang="ts">
  import { assetIcon } from "$lib/icons";
  import { locale } from "$lib/i18n";

  export let token: string;
  export let value: string;
  export let price = false;

  function formatAmount(amount: string, loc: string) {
    const [whole, fraction = ""] = amount.split(".");
    const grouped = BigInt(whole || "0").toLocaleString(loc);
    const tail = fraction.replace(/0+$/, "");
    return tail ? `${grouped}.${tail}` : grouped;
  }

  $: loc = $locale === "ru" ? "ru-RU" : "en-US";
  $: display = price
    ? Number.isFinite(Number(value)) ? Number(value).toLocaleString(loc, { maximumSignificantDigits: 8 }) : "—"
    : formatAmount(value, loc);
</script>

<span class="orderValue" title={`${value} ${token}`}>
  <img src={assetIcon(token)} alt={token} width="16" height="16" />
  <b data-testid={price ? "otc-book-price" : undefined}>{display}</b>
</span>

<style>
  .orderValue { display:flex; align-items:center; justify-content:center; min-width:0; gap:5px; }
  img { flex:none; border-radius:50%; object-fit:contain; }
  b { min-width:0; font-weight:500; text-align:center; white-space:normal; overflow-wrap:anywhere; }
  @container (max-width:400px) {
    .orderValue { gap:3px; }
    img { width:14px; height:14px; }
  }
</style>
