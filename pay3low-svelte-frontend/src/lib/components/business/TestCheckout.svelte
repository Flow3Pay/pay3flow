<script lang="ts">
  import { onMount } from "svelte";
  import { injectedProviderAdapter } from "$lib/injected-provider";

  type Project = { id: string; name: string };
  type Token = { id: string; name: string; prefix: string; env: string; status: string; scopes: string[] };
  type Checkout = { url: string; quote: { input_amount: string; output_amount: string; expires_at: string } };

  const networks = { base: "Base Sepolia", ethereum: "Ethereum Sepolia" };
  const addressPattern = "0x[0-9a-fA-F]{40}";
  let project = $state("");
  let projects = $state<Project[]>([]);
  let token = $state("");
  let tokens = $state<Token[]>([]);
  let source = $state<keyof typeof networks>("base");
  let destination: keyof typeof networks = $derived(source === "base" ? "ethereum" : "base");
  let amount = $state("2");
  let recipient = $state("");
  let refund = $state("");
  let loading = $state(true);
  let busy = $state(false);
  let readingWallet = $state(false);
  let status = $state("");
  let checkout = $state<Checkout | null>(null);
  let previousRequest = "";
  let idempotencyKey = "";
  let wallet = $state<ReturnType<typeof injectedProviderAdapter>>();

  async function api<T>(path: string, request?: RequestInit): Promise<T> {
    const response = await fetch(`/business/api/${path}`, request);
    const result = await response.json().catch(() => null);
    if (!response.ok || !result) {
      const error = result?.error ?? result?.message;
      throw new Error(typeof error === "string" && error !== "route_unavailable"
        ? error : "The test checkout is unavailable. Try again shortly.");
    }
    return result;
  }

  function showError(error: unknown) {
    status = error instanceof Error ? error.message : "Could not complete the test checkout.";
  }

  function clearResult() {
    checkout = null;
    status = "";
  }

  async function selectProject(id: string) {
    project = id;
    token = "";
    tokens = [];
    clearResult();
    loading = true;
    try {
      if (id) {
        const available = await api<Token[]>(`projects/${id}/tokens`);
        tokens = available.filter(key => key.env === "test" && key.status === "active" && key.scopes.includes("orders:write"));
        if (tokens.length === 1) token = tokens[0].id;
      }
    } catch (error) {
      showError(error);
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    wallet = injectedProviderAdapter((window as Window & { ethereum?: unknown }).ethereum, "browser", "Browser wallet");
    void api<Project[]>("projects").then(available => {
      projects = available;
      return selectProject(available[0]?.id ?? "");
    }).catch(error => { showError(error); loading = false; });
  });

  async function fillRefund() {
    if (!wallet || readingWallet) return;
    readingWallet = true;
    try {
      const [address] = await wallet.provider.request({ method: "eth_requestAccounts" });
      if (!/^0x[0-9a-f]{40}$/i.test(address)) throw new Error("Enter the sender’s test wallet address.");
      clearResult();
      refund = address;
    } catch {
      status = "Could not read the wallet address. Enter the sender’s test wallet address.";
    } finally {
      readingWallet = false;
    }
  }

  async function create(event: SubmitEvent) {
    event.preventDefault();
    if (busy || !token || !project || checkout) return;
    busy = true;
    status = "Requesting a Tidepool quote…";
    const path = `projects/${project}/tokens/${token}/test-checkout`;
    const body = JSON.stringify({ source, amount: amount.trim(), recipient: recipient.trim(), refund_address: refund.trim() });
    const attempt = path + body;
    if (attempt !== previousRequest) {
      idempotencyKey = crypto.randomUUID();
      previousRequest = attempt;
    }
    try {
      const result = await api<Checkout>(path, {
        method: "POST", headers: { "Content-Type": "application/json", "Idempotency-Key": idempotencyKey }, body,
      });
      const url = new URL(result.url);
      if (url.origin !== window.location.origin || !/^\/pay\/[a-f0-9]{64}$/.test(url.pathname)) {
        throw new Error("Pay3Flow returned an invalid payment link.");
      }
      const expires = Date.parse(result.quote.expires_at);
      if (!Number.isFinite(expires) || expires <= Date.now()) {
        previousRequest = "";
        throw new Error("The quote expired. Create a fresh payment link.");
      }
      checkout = result;
      status = "";
    } catch (error) {
      showError(error);
    } finally {
      busy = false;
    }
  }
</script>

<section class="panel" id="test-checkout" aria-labelledby="test-checkout-title">
  <h2 id="test-checkout-title">Test a payment</h2>
  <p>Send Tidepool test USDC and receive test USDT on the other Sepolia network.</p>

  {#if loading && !projects.length}
    <p role="status">Loading projects…</p>
  {:else if !projects.length && !status}
    <p><a href="/business/projects">Create a project and a test key</a> to start.</p>
  {:else if projects.length}
    <form onsubmit={create}>
      <fieldset disabled={busy || readingWallet}>
        <div class="pair">
          <label>Project
            <select value={project} disabled={loading} onchange={(event) => selectProject(event.currentTarget.value)}>
              {#each projects as item (item.id)}<option value={item.id}>{item.name}</option>{/each}
            </select>
          </label>
          <label>Test API key
            <select bind:value={token} required disabled={loading || !tokens.length} onchange={clearResult}>
              <option value="" disabled>{loading ? "Loading keys…" : "Select a test key"}</option>
              {#each tokens as item (item.id)}<option value={item.id}>{item.name} ({item.prefix}…)</option>{/each}
            </select>
          </label>
        </div>
        {#if !loading && !tokens.length && !status}
          <p><a href="/business/projects">Create a test key</a> with the Create checkouts permission.</p>
        {/if}
        <div class="pair">
          <label>Testnet route
            <select bind:value={source} onchange={clearResult}>
              <option value="base">Base Sepolia → Ethereum Sepolia</option>
              <option value="ethereum">Ethereum Sepolia → Base Sepolia</option>
            </select>
          </label>
          <label>Amount to receive in test USDT
            <input type="text" inputmode="decimal" pattern={"[0-9]+([.][0-9]{1,6})?"} bind:value={amount} oninput={clearResult} required />
          </label>
        </div>
        <label for="test-recipient">Recipient address on {networks[destination]}</label>
        <input id="test-recipient" placeholder="0x…" pattern={addressPattern} spellcheck="false" bind:value={recipient} oninput={clearResult} required />
        <label for="test-refund">Refund address on {networks[source]}</label>
        <div class="wallet-field">
          <input id="test-refund" placeholder="0x…" pattern={addressPattern} spellcheck="false" bind:value={refund} oninput={clearResult} required />
          {#if wallet}
            <button type="button" title="Use wallet address" aria-label="Use wallet address" onclick={fillRefund}>
              <svg aria-hidden="true" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7"><path d="M20 8V6a2 2 0 0 0-2-2H5a2 2 0 0 0 0 4h15a2 2 0 0 1 2 2v3m-19-7v12a2 2 0 0 0 2 2h15a2 2 0 0 0 2-2v-3m0-2h-5a2 2 0 0 0 0 4h5z" /></svg>
            </button>
          {/if}
        </div>
        <button class="primary" type="submit" disabled={loading || !token || Boolean(checkout)}>Create test payment link</button>
      </fieldset>
    </form>
  {/if}

  {#if status}<p role="status">{status}</p>{/if}
  {#if checkout}
    <div class="result" aria-live="polite">
      <p>Send {checkout.quote.input_amount} test USDC on {networks[source]} to deliver {checkout.quote.output_amount} test USDT on {networks[destination]}.</p>
      <a href={checkout.url} target="_blank" rel="noopener noreferrer">Open checkout</a>
    </div>
  {/if}
</section>

<style>
  .panel { scroll-margin-block: 16px; margin-bottom: 16px; padding: 16px; background: var(--color-paper); border: 1px solid var(--color-border); border-radius: var(--radius-panel); }
  h2 { margin: 0 0 4px; font-size: 1rem; line-height: 1.5rem; }
  p { color: var(--color-text-soft); margin: 0; line-height: 1.5; }
  form, .result, p[role="status"] { margin-top: 12px; }
  fieldset { display: grid; gap: 8px; padding: 0; margin: 0; border: 0; min-width: 0; }
  .pair { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 12px; }
  label { display: grid; gap: 4px; font-size: .875rem; font-weight: 650; }
  input, select, button { min-height: 44px; padding: 8px 12px; border: 1px solid var(--color-border-strong); border-radius: 8px; background: var(--color-panel); color: var(--color-text); font: inherit; }
  input, select { width: 100%; min-width: 0; }
  .wallet-field { display: flex; gap: 8px; }
  .wallet-field button { display: grid; place-items: center; }
  .primary { justify-self: start; font-weight: 650; background: var(--color-accent); color: #152016; margin-top: 4px; }
  button:disabled { opacity: .6; }
  a { text-decoration: underline; text-underline-offset: .15em; }
  @media (max-width: 680px) { .pair { grid-template-columns: minmax(0, 1fr); gap: 8px; } }
</style>
