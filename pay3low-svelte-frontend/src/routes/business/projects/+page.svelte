<script lang="ts">
  import { onMount, tick } from "svelte";
  import Header from "$lib/components/Header.svelte";
  import type { ActionData, PageData } from "./$types";

  export let data: PageData;
  export let form: ActionData;

  type Project = { id: string; name: string };
  type Token = { id: string; name: string; env: string; prefix: string; scopes: string[]; revoked_at: string | null };
  type Issued = { token: Token; secret: string };
  type WalletChallenge = { id: string; message: string; origin: string };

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
  let walletStatus = "";
  let message = "";
  let mode: "project" | "token" | undefined;
  let name = "";
  let scopes = permissions.map(({ value }) => value);
  let nameInput: HTMLInputElement;
  let secretInput: HTMLInputElement;
  let revokeTarget: Token | undefined;

  async function api<T>(path = "", method = "GET", body?: object): Promise<T> {
    const response = await fetch(`/business/projects/api${path ? `/${path}` : ""}`, {
      method,
      ...(body && { headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) }),
    });
    if (!response.ok) {
      const error = await response.json().catch(() => null);
      throw new Error(error?.error ?? "Pay3Flow could not complete the request. Try again.");
    }
    return response.status === 204 ? undefined as T : response.json();
  }

  function failure(error: unknown) {
    message = error instanceof Error ? error.message : "Pay3Flow could not complete the request. Try again.";
  }

  async function signInWithWallet() {
    if (walletStatus) return;
    message = "";
    walletStatus = "Connecting to your wallet…";
    try {
      const { connectWallet } = await import("$lib/wallet-session");
      const wallet = await connectWallet("ethereum");
      if (wallet.family !== "evm" || wallet.chainId !== 1) {
        throw new Error("Switch your wallet to Ethereum and try again.");
      }
      const challenge = await api<WalletChallenge>("wallet/challenge", "POST", { address: wallet.address });
      if (challenge.origin !== window.location.origin) {
        throw new Error("Wallet sign-in is unavailable on this dashboard address.");
      }
      walletStatus = "Confirm the sign-in message in your wallet…";
      const { getWalletClient } = await import("@wagmi/core");
      const client = await getWalletClient(wallet.config as Parameters<typeof getWalletClient>[0], { chainId: 1 });
      const signature = await client.signMessage({ account: wallet.address, message: challenge.message })
        .catch(() => { throw new Error("The wallet didn’t sign the message. Try again when you’re ready."); });
      await api("wallet/proof", "POST", { challenge_id: challenge.id, signature });
      window.location.reload();
      return;
    } catch (error) {
      failure(error);
      walletStatus = "";
    }
  }

  async function select(project: Project) {
    current = project;
    tokens = [];
    mode = undefined;
    revokeTarget = undefined;
    loading = true;
    message = "";
    try { tokens = await api<Token[]>(`${project.id}/tokens`); }
    catch (error) { failure(error); }
    finally { loading = false; }
  }

  async function loadProjects() {
    loading = true;
    message = "";
    try {
      projects = await api<Project[]>();
      if (projects[0]) await select(projects[0]);
    } catch (error) { failure(error); }
    finally { loading = false; }
  }

  onMount(() => {
    walletReady = true;
    if (data.signedIn) void loadProjects();
  });

  async function openForm(next: "project" | "token") {
    mode = next;
    name = "";
    scopes = permissions.map(({ value }) => value);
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
        const project = await api<Project>("", "POST", { name });
        projects = [project, ...projects];
        await select(project);
      } else if (current) {
        issued = await api<Issued>(`${current.id}/tokens`, "POST", { name, scopes });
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
      await api(`${current.id}/tokens/${id}`, "DELETE");
      tokens = tokens.map(token => token.id === id ? { ...token, revoked_at: new Date().toISOString() } : token);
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
<Header activePage="b2b" />
<main class="workspace">
  <div class="workspace-heading">
    <div><p class="section-label">B2B</p><h1>Projects</h1></div>
    {#if data.signedIn}
      <form method="POST" action="?/signOut"><button class="button secondary">Sign out</button></form>
    {/if}
  </div>

  {#if !data.signedIn}
    <section class="panel sign-in" aria-labelledby="sign-in-title">
      <h2 id="sign-in-title">Sign in to B2B Projects</h2>
      <p>Use your Ethereum wallet to manage projects and create API tokens. You’ll sign a message to prove wallet ownership.</p>
      <button type="button" class="button primary" disabled={!walletReady || Boolean(walletStatus)} on:click={signInWithWallet}>Connect Ethereum wallet</button>
      {#if walletStatus}<p role="status">{walletStatus}</p>{/if}
      {#if message}<p class="error" role="alert">{message}</p>{/if}
      <details open={Boolean(form?.message)}>
        <summary>Use an existing Pay3Flow session</summary>
        <form class="form" method="POST" action="?/signIn">
          <label for="merchant-session">Pay3Flow session token</label>
          <input id="merchant-session" name="session" type="password" autocomplete="off" required maxlength="2048" />
          {#if form?.message}<p class="error" role="alert">{form.message}</p>{/if}
          <button class="button secondary">Sign in</button>
        </form>
      </details>
    </section>
  {:else}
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
            <p class="section-label">{current?.name ?? "B2B"}</p>
            <h2 id="tokens-title">API tokens</h2>
          </div>
          <span class="environment">Test environment</span>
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
              <fieldset>
                <legend>Permissions</legend>
                {#each permissions as permission}
                  <label class="choice"><input type="checkbox" bind:group={scopes} value={permission.value} disabled={busy} />{permission.label}</label>
                {/each}
              </fieldset>
            {/if}
            <div class="actions">
              <button class="button primary" disabled={busy || (mode === "token" && !scopes.length)}>{mode === "project" ? "Create project" : "Create API token"}</button>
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
          <ul class="token-list" aria-label="Project API tokens">
            {#each tokens as token (token.id)}
              <li>
                <div>
                  <strong>{token.name}</strong>
                  <p><code>{token.prefix}…</code> · {token.env === "test" ? "Test" : "Live"}</p>
                  <p>{token.scopes.map(scope => permissions.find(permission => permission.value === scope)?.label ?? scope).join(" · ")}</p>
                </div>
                {#if token.revoked_at}
                  <span class="token-status">Revoked</span>
                {:else}
                  <button type="button" class="button secondary" aria-label={`Revoke ${token.name}`} disabled={busy || Boolean(issued) || Boolean(mode) || Boolean(revokeTarget)} on:click={() => { revokeTarget = token; message = ""; }}>Revoke</button>
                {/if}
              </li>
            {/each}
          </ul>
        {:else if current && !loading && !mode && !issued && !message}
          <p class="empty">No API tokens yet.</p>
        {/if}
      </section>
    </div>
  {/if}
</main>

<style>
  .workspace { max-width: var(--layout-width); margin: 0 auto; padding: 32px var(--page-gutter) 64px; overflow-wrap: anywhere; }
  .workspace-heading, .panel-heading, .actions { display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap; }
  .workspace-heading { margin-bottom: 24px; }
  .section-label { color: var(--color-text-soft); font-size: .875rem; line-height: 1.25rem; }
  h1, h2, h3, p { margin: 0; }
  h1 { font-size: 2rem; line-height: 2.5rem; letter-spacing: -.04em; }
  h2 { font-size: 1.25rem; line-height: 1.75rem; }
  h3 { font-size: 1rem; line-height: 1.5rem; }
  p { color: var(--color-text-soft); text-wrap: pretty; }
  .panel { background: var(--color-paper); border: 1px solid var(--color-border); border-radius: var(--radius-panel); padding: 24px; min-width: 0; }
  .sign-in { max-width: 480px; display: grid; gap: 12px; }
  summary { cursor: pointer; color: var(--color-text-soft); }
  details > .form { margin-top: 12px; }
  .project-layout { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 3fr); gap: 16px; align-items: start; }
  .project-nav, .content, .form, .reveal { display: grid; gap: 12px; }
  .project-nav > button { border: 1px solid var(--color-border); border-radius: 8px; padding: 8px 12px; min-height: 44px; text-align: left; }
  .project-nav > button.active { background: var(--color-accent-soft); }
  .button { width: fit-content; min-height: 44px; padding: 8px 12px; border-radius: 8px; border: 1px solid var(--color-border); font-weight: 650; }
  .button.primary { background: var(--color-accent); color: var(--color-primary); border-color: transparent; }
  .button.secondary { background: var(--color-panel); color: var(--color-text); }
  .button.danger { background: var(--color-paper); color: var(--color-danger); border-color: var(--color-danger); }
  button:disabled { opacity: .65; cursor: default; }
  .environment, .token-status { color: var(--color-text-soft); font-size: .875rem; white-space: nowrap; }
  .form, .reveal { border: 1px solid var(--color-border); border-radius: var(--radius-panel); padding: 16px; }
  .form > input, .reveal > input { width: 100%; min-width: 0; min-height: 44px; padding: 8px 12px; border: 1px solid var(--color-border-strong); border-radius: 8px; background: var(--color-panel); color: var(--color-text); }
  fieldset { border: 0; padding: 0; margin: 0; }
  .choice { display: flex; gap: 8px; min-height: 44px; align-items: center; }
  .choice input { accent-color: var(--color-accent-strong); }
  .actions { justify-content: flex-start; }
  .token-list { padding: 0; margin: 0; list-style: none; }
  .token-list li { display: flex; justify-content: space-between; align-items: center; gap: 12px; padding: 12px 0; border-top: 1px solid var(--color-border); }
  .token-list p { font-size: .875rem; }
  .token, code { font-family: var(--font-mono); }
  .error { color: var(--color-danger); }
  @media (max-width: 680px) { .project-layout { grid-template-columns: minmax(0, 1fr); } .panel { padding: 16px; } }
</style>
