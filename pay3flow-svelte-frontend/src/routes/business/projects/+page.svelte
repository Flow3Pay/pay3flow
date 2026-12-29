<script lang="ts">
  import { onMount, tick } from "svelte";
  import { formatCount, formatTimestamp, limitMeter } from "$lib/business/activity";
  import WalletButton from "$lib/components/WalletButton.svelte";
  import type { WalletChallenge } from "$lib/otc/service";
  import { chooseWalletConnection } from "$lib/wallet-dialog";
  import type { PageData } from "./$types";

  export let data: PageData;

  type Project = { id: string; name: string };
  type Environment = "test" | "live";
  type TokenEnvironment = { env: Environment; can_issue: boolean };
  type Token = {
    id: string;
    name: string;
    env: string;
    prefix: string;
    status: string;
    scopes: string[];
    daily_request_limit: number;
    requests_today: number;
    last_used_at: string | null;
    created_at: string;
    revoked_at: string | null;
  };
  type Issued = { token: Token; secret: string };
  const permissions = [
    { value: "orders:write", label: "Create checkouts" },
    { value: "orders:read", label: "Read transfers" },
  ];
  let projects: Project[] = [];
  let current: Project | undefined;
  let tokens: Token[] = [];
  let issued: Issued | undefined;
  let copied = false;
  let loading = data.signedIn;
  let busy = false;
  let walletReady = false;
  let walletChains: string[] = [];
  let walletStatus = "";
  let pickingWallet = false;
  let connectButton: HTMLButtonElement | undefined;
  let walletAbort: AbortController;
  let message = "";
  let mode: "project" | "token" | undefined;
  let name = "";
  let scopes = permissions.map(({ value }) => value);
  // `0` means "no limit" and the merchant picks it on purpose (§5.3.1), so the
  // field starts empty and the form refuses to submit until it is filled in.
  let dailyLimit = "";
  let tokenEnvironment: TokenEnvironment | undefined;
  let environment: Environment = "test";
  let nameInput: HTMLInputElement;
  let secretInput: HTMLInputElement;
  let revokeTarget: Token | undefined;

  async function api<T>(resource: string, method = "GET", body?: object): Promise<T> {
    const response = await fetch(`/business/api/${resource}`, {
      method,
      ...(body && { headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) }),
    });
    if (!response.ok) {
      // The proxy answers with `error`; a SvelteKit failure inside it, such as
      // an unreachable backend, answers with `message`.
      const error = await response.json().catch(() => null);
      throw new Error(error?.error ?? error?.message ?? "Pay3Flow could not complete the request. Try again.");
    }
    return response.status === 204 ? undefined as T : response.json();
  }

  function failure(error: unknown) {
    message = error instanceof Error ? error.message : "Pay3Flow could not complete the request. Try again.";
  }

  async function signInWithWallet() {
    if (pickingWallet || !walletReady || !walletChains.length) return;
    pickingWallet = true;
    message = "";
    try {
      const selection = await chooseWalletConnection(walletChains, walletAbort.signal);
      if (!selection || walletAbort.signal.aborted) return;
      const { network: chain, wallet } = selection;
      const { walletProof } = await import("$lib/otc/service");
      walletStatus = "Preparing your sign-in message…";
      const challenge = await api<WalletChallenge & { origin: string; chain?: string }>(
        "wallet/challenge", "POST", { address: wallet.address, ...(chain === "ethereum" ? {} : { chain }) },
      );
      if (challenge.origin !== window.location.origin) {
        throw new Error(`Wallet sign-in is unavailable on this dashboard address. Pay3Flow signs in merchants on ${challenge.origin}.`);
      }
      if ((challenge.chain ?? "ethereum") !== chain) {
        throw new Error("The sign-in challenge is for a different wallet network.");
      }
      if (walletAbort.signal.aborted) return;
      walletStatus = "Confirm the sign-in message in your wallet…";
      const proof = await walletProof(wallet, challenge, chain);
      if (walletAbort.signal.aborted) return;
      await api("wallet/proof", "POST", proof);
      window.location.reload();
    } catch (error) {
      failure(error);
    } finally {
      pickingWallet = false;
      walletStatus = "";
      await tick();
      connectButton?.focus();
    }
  }

  async function select(project: Project) {
    current = project;
    tokens = [];
    mode = undefined;
    revokeTarget = undefined;
    loading = true;
    message = "";
    try { tokens = await api<Token[]>(`projects/${project.id}/tokens`); }
    catch (error) { failure(error); }
    finally { loading = false; }
  }

  async function loadProjects() {
    loading = true;
    message = "";
    try {
      [projects, tokenEnvironment] = await Promise.all([
        api<Project[]>("projects"), api<TokenEnvironment>("project-token-environment"),
      ]);
      if (projects[0]) await select(projects[0]);
    } catch (error) { failure(error); }
    finally { loading = false; }
  }

  onMount(() => {
    walletAbort = new AbortController();
    if (data.signedIn) void loadProjects();
    else void api<string[]>("wallet/chains").then(chains => {
      walletChains = chains;
      walletReady = true;
    }).catch(failure);
    return () => walletAbort.abort();
  });

  async function openForm(next: "project" | "token") {
    mode = next;
    name = "";
    scopes = permissions.map(({ value }) => value);
    environment = tokenEnvironment?.env ?? "test";
    dailyLimit = "";
    message = "";
    await tick();
    nameInput?.focus();
  }

  async function save() {
    if (!mode || busy) return;
    busy = true;
    message = "";
    try {
      if (mode === "project") {
        const project = await api<Project>("projects", "POST", { name });
        projects = [project, ...projects];
        await select(project);
      } else if (current) {
        if (!tokenEnvironment?.can_issue || environment !== tokenEnvironment.env) return;
        issued = await api<Issued>(`projects/${current.id}/tokens`, "POST", {
          name,
          env: environment,
          scopes,
          daily_request_limit: Number(dailyLimit),
        });
        tokens = [issued.token, ...tokens];
        copied = false;
        mode = undefined;
        await tick();
        secretInput?.focus();
      }
    } catch (error) { failure(error); }
    finally { busy = false; }
  }

  async function copy() {
    if (!issued) return;
    try {
      await navigator.clipboard.writeText(issued.secret);
      copied = true;
    } catch {
      secretInput.select();
      message = "Copy the selected token using your keyboard.";
    }
  }

  async function revoke() {
    if (!current || !revokeTarget || busy) return;
    const id = revokeTarget.id;
    busy = true;
    message = "";
    try {
      await api(`projects/${current.id}/tokens/${id}`, "DELETE");
      tokens = tokens.map(token =>
        token.id === id ? { ...token, status: "revoked", revoked_at: new Date().toISOString() } : token);
      revokeTarget = undefined;
    } catch (error) { failure(error); }
    finally { busy = false; }
  }
</script>

<svelte:head>
  <title>B2B Projects | Pay3Flow</title>
  <meta name="robots" content="noindex, nofollow" />
</svelte:head>

<svelte:window on:pagehide={() => { issued = undefined; }} />
<div class="workspace">
  {#if !data.signedIn}
    <section class="panel sign-in" aria-labelledby="sign-in-title">
      <h1 id="sign-in-title">Sign in to B2B Projects</h1>
      <WalletButton label="Connect wallet" bind:button={connectButton}
        disabled={!walletReady || !walletChains.length || pickingWallet} onclick={signInWithWallet} />
      {#if walletStatus}<p role="status">{walletStatus}</p>{/if}
      {#if message}<p class="error" role="alert">{message}</p>{/if}
    </section>
  {:else}
    <h1 class="workspace-heading">Dashboard</h1>
    <div class="project-layout">
      <aside class="panel project-nav" aria-label="Projects">
        <h2>Projects</h2>
        {#each projects as project (project.id)}
          <button type="button" class:active={current?.id === project.id} aria-pressed={current?.id === project.id}
            disabled={busy || loading || Boolean(issued)} on:click={() => select(project)}>{project.name}</button>
        {/each}
        {#if projects.length}
          <button type="button" class="button secondary" disabled={busy || loading || Boolean(issued)} on:click={() => openForm("project")}>New project</button>
        {/if}
      </aside>

      <section class="panel content" aria-busy={loading || busy} aria-labelledby="tokens-title">
        <div class="panel-heading">
          <div>
            {#if current}<p class="section-label">{current.name}</p>{/if}
            <h2 id="tokens-title">API tokens</h2>
          </div>
          {#if tokenEnvironment}
            <span class="environment">{tokenEnvironment.env === "live" ? "Production environment" : "Test environment"}</span>
          {/if}
        </div>

        {#if message}<p role="alert" class="error">{message}</p>{/if}
        {#if issued}
          <section class="reveal" aria-label="New API token">
            <h3>Save your API token</h3>
            <p>Copy it now. The full token is shown only once.</p>
            <input aria-label="New API token" class="token" readonly value={issued.secret} bind:this={secretInput} />
            <div class="actions">
              <button type="button" class="button primary" on:click={copy}>Copy token</button>
              <button type="button" class="button secondary" on:click={() => { issued = undefined; message = ""; }}>I saved it</button>
              {#if copied}<span role="status">Copied</span>{/if}
            </div>
          </section>
        {:else if mode}
          <form class="form" on:submit|preventDefault={save}>
            <label for="resource-name">{mode === "project" ? "Project name" : "Token name"}</label>
            <input id="resource-name" bind:this={nameInput} bind:value={name} minlength="2" maxlength="64" required disabled={busy} />
            {#if mode === "token"}
              <label for="token-environment">Environment</label>
              <select id="token-environment" bind:value={environment} disabled={busy || !tokenEnvironment?.can_issue} aria-describedby="token-environment-hint">
                <option value="test" disabled={tokenEnvironment?.env !== "test"}>Test</option>
                <option value="live" disabled={tokenEnvironment?.env !== "live"}>Production</option>
              </select>
              <p id="token-environment-hint" class="hint">{tokenEnvironment?.env === "live" && !tokenEnvironment.can_issue
                ? "An active merchant account is required for production keys."
                : "Each key works in the environment that issued it."}</p>
              <label for="daily-limit">Requests per day</label>
              <input id="daily-limit" type="number" inputmode="numeric" min="0" max="10000000" step="1"
                bind:value={dailyLimit} required disabled={busy} aria-describedby="daily-limit-hint" />
              <p id="daily-limit-hint" class="hint">Enter <code>0</code> for no limit. Over the limit the API answers 429 until 00:00 UTC.</p>
              <fieldset>
                <legend>Permissions</legend>
                {#each permissions as permission}
                  <label class="choice"><input type="checkbox" bind:group={scopes} value={permission.value} disabled={busy} />{permission.label}</label>
                {/each}
              </fieldset>
            {/if}
            <div class="actions">
              <button class="button primary" disabled={busy || (mode === "token" && (!tokenEnvironment?.can_issue || !scopes.length || dailyLimit === ""))}>{mode === "project" ? "Create project" : "Create API token"}</button>
              <button type="button" class="button secondary" disabled={busy} on:click={() => { mode = undefined; message = ""; }}>Cancel</button>
            </div>
          </form>
        {:else if revokeTarget}
          <div class="reveal">
            <h3>Revoke {revokeTarget.name}?</h3>
            <p>Requests using this token will stop working.</p>
            <div class="actions">
              <button type="button" class="button danger" disabled={busy} on:click={revoke}>Revoke token</button>
              <button type="button" class="button secondary" disabled={busy} on:click={() => revokeTarget = undefined}>Cancel</button>
            </div>
          </div>
        {:else if loading}
          <p role="status">Loading…</p>
        {:else if current}
          <p>Give applications access to checkout and transfer status in this project.</p>
          <button type="button" class="button primary" on:click={() => openForm("token")}>Create API token</button>
        {:else if !message}
          <p>Create a project to group API tokens for an integration.</p>
          <button type="button" class="button primary" on:click={() => openForm("project")}>Create project</button>
        {:else}
          <button type="button" class="button secondary" on:click={loadProjects}>Try again</button>
        {/if}

        {#if current && !loading && tokens.length}
          <div class="scroller">
            <table aria-label="Project API tokens">
              <thead>
                <tr>
                  <th scope="col">Token</th><th scope="col">Env</th><th scope="col">Permissions</th>
                  <th scope="col">Daily limit</th><th scope="col">Used today</th>
                  <th scope="col">Last used</th><th scope="col">Status</th><th scope="col"><span class="sr-only">Actions</span></th>
                </tr>
              </thead>
              <tbody>
                {#each tokens as token (token.id)}
                  {@const meter = limitMeter(token)}
                  <tr class:revoked={token.status === "revoked"}>
                    <td>
                      <strong>{token.name}</strong>
                      <p class="mono">{token.prefix}…</p>
                    </td>
                    <td>{token.env === "test" ? "Test" : "Live"}</td>
                    <td class="scopes">{token.scopes.map(scope => permissions.find(permission => permission.value === scope)?.label ?? scope).join(" · ")}</td>
                    <td class="number">{token.daily_request_limit === 0 ? "No limit" : formatCount(token.daily_request_limit)}</td>
                    <td>
                      <span class="number">{formatCount(token.requests_today)}</span>
                      {#if meter.state !== "unlimited"}
                        <span class="meter {meter.state}" role="meter" aria-valuemin="0" aria-valuemax={meter.limit}
                          aria-valuenow={meter.used} aria-label={`${token.name} requests today`}><span style:width={`${meter.share * 100}%`}></span></span>
                      {/if}
                    </td>
                    <td class="number">{formatTimestamp(token.last_used_at)}</td>
                    <td>{token.status === "revoked" ? "Revoked" : "Active"}</td>
                    <td>
                      {#if token.status !== "revoked"}
                        <button type="button" class="button secondary small" aria-label={`Revoke ${token.name}`}
                          disabled={busy || Boolean(issued) || Boolean(mode) || Boolean(revokeTarget)}
                          on:click={() => { revokeTarget = token; message = ""; }}>Revoke</button>
                      {/if}
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
          <p class="hint">Usage counts authenticated requests per UTC day and is aggregated hourly.</p>
        {:else if current && !loading && !mode && !issued && !message}
          <p class="empty">No API tokens yet.</p>
        {/if}
      </section>
    </div>
  {/if}
</div>

<style>
  .workspace { overflow-wrap: anywhere; }
  .panel-heading, .actions { display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap; }
  .section-label { color: var(--color-text-soft); font-size: .875rem; line-height: 1.25rem; }
  h1, h2, h3, p { margin: 0; }
  .workspace-heading { margin-bottom: 24px; font-size: 2rem; line-height: 2.5rem; letter-spacing: -.04em; }
  h2, .sign-in h1 { font-size: 1.25rem; line-height: 1.75rem; }
  h3 { font-size: 1rem; line-height: 1.5rem; }
  p { color: var(--color-text-soft); text-wrap: pretty; }
  .panel { background: var(--color-paper); border: 1px solid var(--color-border); border-radius: var(--radius-panel); padding: 24px; min-width: 0; }
  .sign-in { max-width: 480px; margin-inline: auto; display: grid; justify-items: center; gap: 12px; text-align: center; }
  .sign-in h1 { text-wrap: balance; }
  .project-layout { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 3fr); gap: 16px; align-items: start; }
  .project-nav, .content, .form, .reveal { display: grid; gap: 12px; }
  .project-nav > button { border: 1px solid var(--color-border); border-radius: 8px; padding: 8px 12px; min-height: 44px; text-align: left; }
  .project-nav > button.active { background: var(--color-accent-soft); }
  .button { width: fit-content; min-height: 44px; padding: 8px 12px; border-radius: 8px; border: 1px solid var(--color-border); font-weight: 650; }
  .button.primary { background: var(--color-accent); color: var(--color-primary); border-color: transparent; }
  .button.secondary { background: var(--color-panel); color: var(--color-text); }
  .button.danger { background: var(--color-paper); color: var(--color-danger); border-color: var(--color-danger); }
  button:disabled { opacity: .65; cursor: default; }
  .environment { color: var(--color-text-soft); font-size: .875rem; white-space: nowrap; }
  .form, .reveal { border: 1px solid var(--color-border); border-radius: var(--radius-panel); padding: 16px; }
  .form > input, .form > select, .reveal > input { width: 100%; min-width: 0; min-height: 44px; padding: 8px 12px; border: 1px solid var(--color-border-strong); border-radius: 8px; background: var(--color-panel); color: var(--color-text); }
  fieldset { border: 0; padding: 0; margin: 0; }
  .choice { display: flex; gap: 8px; min-height: 44px; align-items: center; }
  .choice input { accent-color: var(--color-accent-strong); }
  .actions { justify-content: flex-start; }
  .scroller { overflow-x: auto; }
  table { width: 100%; border-collapse: collapse; font-size: .875rem; }
  th, td { text-align: left; padding: 8px 10px; border-top: 1px solid var(--color-border); vertical-align: top; }
  thead th { border-top: 0; border-bottom: 1px solid var(--color-border-strong); color: var(--color-text-soft); font-size: .75rem; font-weight: 700; text-transform: uppercase; letter-spacing: .04em; white-space: nowrap; }
  td p { margin: 2px 0 0; font-size: .8125rem; color: var(--color-text-soft); }
  td.number, .number { font-family: var(--font-mono); font-variant-numeric: tabular-nums; white-space: nowrap; }
  td.scopes { max-width: 26ch; }
  tr.revoked { color: var(--color-text-soft); }
  .meter { display: block; width: 110px; max-width: 100%; height: 6px; margin-top: 6px; border-radius: 3px; background: var(--color-panel-soft); overflow: hidden; }
  .meter > span { display: block; height: 100%; border-radius: 3px; background: var(--color-accent-strong); }
  .meter.near > span { background: var(--color-warn); }
  .meter.exhausted > span { background: var(--color-danger); }
  .button.small { min-height: 36px; padding: 6px 10px; font-size: .8125rem; }
  .hint { font-size: .8125rem; }
  .sr-only { position: absolute; width: 1px; height: 1px; padding: 0; margin: -1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
  .token, code { font-family: var(--font-mono); }
  .mono { font-family: var(--font-mono); }
  .error { color: var(--color-danger); }
  @media (max-width: 680px) { .project-layout { grid-template-columns: minmax(0, 1fr); } .panel { padding: 16px; } }
</style>
