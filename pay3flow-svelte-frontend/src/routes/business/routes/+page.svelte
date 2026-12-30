<script lang="ts">
  import { onMount } from "svelte";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  type Route = {
    providers: string[];
    input_amount: string;
    output_amount: string;
    intermediate_asset: string | null;
    can_checkout: boolean;
    missing_costs: string[];
  };
  type Checkout = {
    url: string;
    quote: { input_amount: string; output_amount: string; provider: string };
  };

  let amount = $state("");
  let recipient = $state("");
  let refund = $state("");
  let routes = $state<Route[] | null>(null);
  let checkout = $state<Checkout | null>(null);
  let status = $state("");
  let busy = $state(false);
  let ready = $state(false);
  let submittedBody = "";
  let key = "";

  const names: Record<string, string> = { "near-intents": "NEAR Intents", relay: "Relay" };
  const displayProvider = (provider: string) => names[provider] ?? provider;
  onMount(() => { ready = true; });
  const quoteBody = () => ({
    env: data.routeEnv,
    input: { asset: "USDT", network: "tron" },
    output: { asset: "GRAM", network: "ton", amount: amount.trim() },
    recipient: recipient.trim(),
    refund_address: refund.trim(),
  });

  function resetResults() {
    routes = null;
    checkout = null;
    status = "";
  }

  async function send(path: "preview" | "checkout", body: string, idempotencyKey?: string) {
    const headers: Record<string, string> = { "Content-Type": "application/json" };
    if (idempotencyKey) headers["Idempotency-Key"] = idempotencyKey;
    const response = await fetch(`/business/api/routes/${path}`, { method: "POST", headers, body });
    const data = await response.json().catch(() => null);
    if (!response.ok || !data) {
      const message = data?.error ?? data?.message;
      throw new Error(typeof message === "string" && message !== "route_unavailable"
        ? message : "A payment route is unavailable. Try again shortly.");
    }
    return data;
  }

  async function compare(event: SubmitEvent) {
    event.preventDefault();
    if (busy) return;
    resetResults();
    busy = true;
    status = "Checking route prices…";
    const body = JSON.stringify(quoteBody());
    try {
      for (let attempt = 0; attempt < 25; attempt++) {
        const response = await send("preview", body);
        if (!response.pending) {
          routes = response.routes;
          status = routes?.length ? "" : "No quotes were returned for this amount.";
          return;
        }
        await new Promise(resolve => setTimeout(resolve, 750));
      }
      status = "The providers are still responding. Try comparing again.";
    } catch (error) {
      status = error instanceof Error ? error.message : "Could not compare routes.";
    } finally {
      busy = false;
    }
  }

  async function createCheckout() {
    if (busy || checkout || !routes?.some(route => route.can_checkout)) return;
    busy = true;
    status = "Confirming an executable quote…";
    const body = JSON.stringify(quoteBody());
    if (body !== submittedBody || !key) {
      submittedBody = body;
      key = crypto.randomUUID();
    }
    try {
      const created: Checkout = await send("checkout", body, key);
      const link = new URL(created.url);
      if (link.protocol !== "https:" || !/^\/pay\/[a-f0-9]{64}$/.test(link.pathname)) {
        throw new Error("Pay3Flow returned an invalid payment link.");
      }
      checkout = created;
      status = "";
    } catch (error) {
      status = error instanceof Error ? error.message : "Could not create a payment link.";
    } finally {
      busy = false;
    }
  }

  function startAnotherCheckout() {
    submittedBody = "";
    key = "";
    amount = "";
    resetResults();
  }
</script>

<svelte:head><title>Payment links · Pay3Flow B2B</title></svelte:head>

<h1>Payment links</h1>
<p>USDT on TRON → native TON · {data.routeEnv === "test" ? "Test" : "Live"}</p>

<form onsubmit={compare}>
  <fieldset disabled={!ready || busy}>
    <label for="amount">Amount to receive in TON</label>
    <input id="amount" type="text" inputmode="decimal" pattern={"[0-9]+([.][0-9]{1,9})?"} required bind:value={amount} oninput={resetResults}>

    <label for="recipient">Recipient address on TON</label>
    <input id="recipient" spellcheck="false" maxlength="128" required bind:value={recipient} oninput={resetResults}>

    <label for="refund">Refund address on TRON</label>
    <input id="refund" spellcheck="false" maxlength="34" required bind:value={refund} oninput={resetResults}>

    <button class="primary" type="submit">Compare routes</button>
  </fieldset>
</form>

{#if status}<p role="status">{status}</p>{/if}
{#if routes?.length}
  <section aria-labelledby="results-title">
    <h2 id="results-title">Route estimates</h2>
    <p>TRON wallet gas is paid separately.</p>
    <ul class="routes">
      {#each routes as route (route.providers.join("/"))}
        <li>
          <div>
            <strong>{route.providers.map(displayProvider).join(" → ")}</strong>
            {#if route.intermediate_asset}<span> via USDC on Base</span>{/if}
            <p>{route.input_amount} USDT → {route.output_amount} TON</p>
          </div>
          <span>{route.missing_costs.length ? "Base gas unpriced" : route.can_checkout ? "Checkout available" : "Estimate only"}</span>
        </li>
      {/each}
    </ul>
    {#if routes.some(route => route.can_checkout) && !checkout}
      <button class="primary" type="button" disabled={busy} onclick={createCheckout}>Create payment link</button>
    {/if}
  </section>
{/if}

{#if checkout}
  <section aria-labelledby="checkout-title">
    <h2 id="checkout-title">Payment link is ready</h2>
    <p>{checkout.quote.input_amount} USDT → {checkout.quote.output_amount} TON via {displayProvider(checkout.quote.provider)}</p>
    <a href={checkout.url} target="_blank" rel="noopener noreferrer">Open payment link</a>
    <button class="new-link" type="button" onclick={startAnotherCheckout}>Start another payment link</button>
  </section>
{/if}

<style>
  h1, h2 { margin: 0 0 8px; line-height: 1.2; }
  p { color: var(--color-text-soft); margin: 0 0 12px; }
  form, section { max-width: 640px; margin-block: 16px; padding: 20px; border: 1px solid var(--color-border); border-radius: var(--radius-panel); background: var(--color-paper); }
  fieldset { border: 0; display: grid; gap: 8px; min-width: 0; margin: 0; padding: 0; }
  label { font-weight: 650; }
  input, button { font: inherit; color: var(--color-text); border: 1px solid var(--color-border); border-radius: 8px; min-height: 44px; padding: 8px 12px; }
  input { width: 100%; background: var(--color-paper); margin-bottom: 8px; }
  .primary { justify-self: start; font-weight: 650; color: #152016; background: var(--color-accent); cursor: pointer; }
  button:disabled { opacity: .6; cursor: default; }
  .new-link { display: block; margin-top: 12px; background: var(--color-paper); cursor: pointer; }
  .routes { list-style: none; margin: 0 0 16px; padding: 0; }
  .routes li { display: flex; flex-wrap: wrap; justify-content: space-between; gap: 8px; border-top: 1px solid var(--color-border); padding: 12px 0; }
  .routes p { margin: 4px 0 0; }
  .routes span { font-size: .875rem; color: var(--color-text-soft); }
</style>
