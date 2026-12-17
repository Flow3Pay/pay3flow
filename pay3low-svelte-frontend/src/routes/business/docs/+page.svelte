<script lang="ts">
  import { onMount } from "svelte";
  import { replaceState } from "$app/navigation";
  import ApiEndpoint from "$lib/components/business/ApiEndpoint.svelte";
  import TestCheckout from "$lib/components/business/TestCheckout.svelte";
  import { endpointGroups } from "$lib/business/api-reference";
  import type { PageData } from "./$types";

  export let data: PageData;

  let query = "";
  let selection = "";
  $: groups = endpointGroups(data.reference?.paths ?? {});
  $: terms = query.toLowerCase().trim().split(/\s+/).filter(Boolean);
  $: visibleGroups = groups.map(group => ({
    ...group,
    endpoints: group.endpoints.filter(endpoint => {
      const text = `${group.name} ${endpoint.method} ${endpoint.path} ${endpoint.summary}`.toLowerCase();
      return terms.every(term => text.includes(term));
    }),
  })).filter(group => group.endpoints.length);
  $: visibleEndpoints = visibleGroups.flatMap(group => group.endpoints);
  $: selected = visibleEndpoints.find(endpoint => endpoint.id === selection) ?? visibleEndpoints[0];

  function readHash() {
    selection = window.location.hash.slice(1);
  }
  onMount(readHash);

  function selectEndpoint(id: string) {
    selection = id;
    replaceState(`#${id}`, {});
  }
</script>

<svelte:head>
  <title>API documentation | Pay3Flow</title>
  <meta name="description" content="Endpoints, authentication and examples for the Pay3Flow B2B API." />
  <meta name="robots" content="noindex, nofollow" />
</svelte:head>
<svelte:window on:hashchange={readHash} />

<header class="heading">
  <div>
    <h1>API documentation</h1>
    <p>Integrate hosted checkouts and track transfers with the Pay3Flow B2B API.</p>
  </div>
  {#if groups.length}<a class="button" href="/business/docs/openapi.json" download>Download OpenAPI JSON</a>{/if}
</header>

{#if data.tidepoolCheckout}<TestCheckout />{/if}

{#if !data.reference}
  <section class="panel empty">
    <h2>API documentation is unavailable</h2>
    <p>The API reference could not be loaded.</p>
    <a class="button" href="/business/docs" data-sveltekit-reload>Try again</a>
  </section>
{:else if !groups.length}
  <section class="panel empty">
    <h2>No B2B endpoints available</h2>
    <p>This Pay3Flow instance does not publish B2B endpoints.</p>
  </section>
{:else}
  <section class="panel quickStart" aria-labelledby="quick-start">
    <div>
      <h2 id="quick-start">Get started</h2>
      <p>Use a project token from your Pay3Flow environment for hosted checkouts and transfer reads. Set <code>PAY3FLOW_API_URL</code> to your API base URL before running the examples.</p>
    </div>
    <a class="button" href="/business/projects">{data.signedIn ? "Manage API tokens" : "Sign in for API tokens"}</a>
  </section>

  <div class="reference">
    <div class="panel index">
      <label for="endpoint-search">Endpoints</label>
      <input id="endpoint-search" type="search" bind:value={query} placeholder="Search endpoints" aria-label="Search endpoints" />
      {#if visibleGroups.length}
        <nav class="desktopIndex" aria-label="API endpoints">
          {#each visibleGroups as group (group.name)}
            <section aria-label={group.name}>
              <h2>{group.name}</h2>
              <ul>
                {#each group.endpoints as endpoint (endpoint.id)}
                  <li>
                    <a href={`#${endpoint.id}`} aria-current={selected?.id === endpoint.id ? "true" : undefined}
                      on:click|preventDefault={() => selectEndpoint(endpoint.id)}>
                      <span class="method" data-method={endpoint.method}>{endpoint.method}</span>
                      <span>{endpoint.summary}</span>
                    </a>
                  </li>
                {/each}
              </ul>
            </section>
          {/each}
        </nav>
        <select class="mobileIndex" aria-label="Choose an endpoint" value={selected?.id}
          on:change={(event) => selectEndpoint(event.currentTarget.value)}>
          {#each visibleGroups as group (group.name)}
            <optgroup label={group.name}>
              {#each group.endpoints as endpoint (endpoint.id)}
                <option value={endpoint.id}>{endpoint.method} · {endpoint.summary}</option>
              {/each}
            </optgroup>
          {/each}
        </select>
      {/if}
    </div>

    {#if selected}
      {#key selected.id}
        <ApiEndpoint endpoint={selected} components={data.reference.components} />
      {/key}
    {:else}
      <section class="panel empty">
        <h2>No matching endpoints</h2>
        <button type="button" class="button" on:click={() => query = ""}>Clear search</button>
      </section>
    {/if}
  </div>
{/if}

<style>
  .heading, .quickStart { display: flex; justify-content: space-between; align-items: flex-start; gap: 12px 24px; flex-wrap: wrap; }
  .heading { margin-bottom: 20px; }
  h1 { margin: 0 0 4px; font-size: 2rem; line-height: 2.5rem; letter-spacing: -.04em; }
  h2 { margin: 0 0 4px; font-size: 1rem; line-height: 1.5rem; }
  p { color: var(--color-text-soft); margin: 0; line-height: 1.5; text-wrap: pretty; }
  code { font: .8125rem var(--font-mono); color: var(--color-text); overflow-wrap: anywhere; }
  .panel { min-width: 0; border: 1px solid var(--color-border); border-radius: var(--radius-panel); background: var(--color-paper); padding: 16px; }
  .quickStart { align-items: center; margin-bottom: 16px; }
  .quickStart p { max-width: 66ch; font-size: .875rem; }
  .button { display: inline-flex; align-items: center; min-height: 44px; padding: 8px 12px; border: 1px solid var(--color-border); border-radius: 8px; background: var(--color-panel); color: var(--color-text); font-size: .875rem; font-weight: 650; }
  .button:hover { background: var(--color-accent-soft); }
  .reference { display: grid; grid-template-columns: clamp(180px, 23%, 250px) minmax(0, 1fr); align-items: start; gap: 16px; }
  .index { position: sticky; top: 16px; }
  label { display: block; margin-bottom: 8px; font-weight: 650; }
  input, select { width: 100%; min-width: 0; min-height: 44px; padding: 8px; border: 1px solid var(--color-border-strong); border-radius: 8px; background: var(--color-panel); color: var(--color-text); font-size: 1rem; }
  .desktopIndex { margin-top: 12px; max-height: min(60vh, 550px); overflow-y: auto; overscroll-behavior: contain; }
  nav section + section { margin-top: 12px; }
  nav h2 { color: var(--color-text-soft); padding: 0 8px; font-size: .75rem; line-height: 1.25rem; }
  ul { margin: 0; padding: 0; list-style: none; }
  nav a { display: flex; align-items: center; gap: 8px; width: 100%; padding: 8px; min-height: 44px; border-radius: 8px; color: var(--color-text); font-size: .8125rem; line-height: 1.25rem; overflow-wrap: anywhere; }
  nav a:hover, nav a[aria-current="true"] { background: var(--color-accent-soft); }
  nav a[aria-current="true"] { font-weight: 650; }
  .method { flex: 0 0 6ch; color: var(--color-text-soft); font: 650 .6875rem var(--font-mono); }
  .method[data-method="DELETE"] { color: var(--color-danger); }
  .mobileIndex { display: none; }
  .empty { display: grid; justify-items: start; gap: 8px; }
  @media (max-width: 760px) {
    .reference { grid-template-columns: minmax(0, 1fr); }
    .index { position: static; }
    .desktopIndex { display: none; }
    .mobileIndex { display: block; margin-top: 8px; }
  }
</style>
