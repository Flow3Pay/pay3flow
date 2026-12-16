<script lang="ts">
  import { onMount } from "svelte";
  import { apiExample, curlExample, schemaType, type ApiEndpoint, type ApiReference } from "$lib/business/api-reference";
  import ApiSchemaFields from "./ApiSchemaFields.svelte";

  export let endpoint: ApiEndpoint;
  export let components: ApiReference["components"];

  const authLabels: Record<string, string> = {
    bearerAuth: "Pay3Flow user JWT",
    b2bTestToken: "Project test token",
    b2bWalletSession: "B2B wallet session",
  };
  let copyStatus = "";
  let copyReady = false;
  onMount(() => { copyReady = true; });
  $: schemas = components.schemas;
  $: requestBody = endpoint.requestBody?.content?.["application/json"]?.schema;
  $: credentialNames = [...new Set((endpoint.security ?? []).flatMap(requirement => Object.keys(requirement)))];
  $: responses = Object.entries(endpoint.responses).sort(([first], [second]) => first.localeCompare(second));
  $: success = responses.find(([status]) => status.startsWith("2"))?.[1];
  $: responseExample = apiExample(success?.content?.["application/json"], schemas);
  $: command = curlExample(endpoint, schemas);

  async function copyCommand() {
    if (!command) return;
    try {
      await navigator.clipboard.writeText(command);
      copyStatus = "Copied";
    } catch {
      copyStatus = "Select the example to copy it.";
    }
  }
</script>

{#snippet inline(text: string)}
  {#each text.split(/(`[^`]+`)/g) as segment}
    {#if segment.startsWith("`") && segment.endsWith("`")}<code>{segment.slice(1, -1)}</code>{:else}{segment}{/if}
  {/each}
{/snippet}

<article id={endpoint.id} aria-labelledby="endpoint-title">
  <header class="endpointHead">
    <div class="operation"><span class="method" data-method={endpoint.method}>{endpoint.method}</span><code>{endpoint.path}</code></div>
    <h2 id="endpoint-title">{endpoint.summary}</h2>
    {#if endpoint.description}<p>{@render inline(endpoint.description)}</p>{/if}
  </header>

  <div class="details" class:withExamples={command !== null || responseExample !== undefined}>
    {#if command !== null || responseExample !== undefined}
      <aside class="examples" aria-label="Examples">
        {#if command !== null}
          <section class="example">
            <header><h3>cURL example</h3><button type="button" disabled={!copyReady} on:click={copyCommand}>Copy cURL</button></header>
            <pre><code>{command}</code></pre>
            {#if copyStatus}<p class="copyStatus" role="status">{copyStatus}</p>{/if}
          </section>
        {/if}
        {#if responseExample !== undefined}
          <section class="example">
            <header><h3>Response example</h3></header>
            <pre><code>{JSON.stringify(responseExample, null, 2)}</code></pre>
          </section>
        {/if}
      </aside>
    {/if}

    <div class="sections">
      {#if credentialNames.length}
        <section>
          <h3>Authentication</h3>
          <ul class="credentials">
            {#each credentialNames as name}
              <li><strong>{authLabels[name] ?? name}</strong>{#if components.securitySchemes[name]?.description}<p>{@render inline(components.securitySchemes[name].description ?? "")}</p>{/if}</li>
            {/each}
          </ul>
        </section>
      {/if}

      {#if endpoint.parameters?.length}
        <section>
          <h3>Parameters</h3>
          <dl class="parameters">
            {#each endpoint.parameters as parameter}
              <div>
                <dt><code>{parameter.name}</code><span>{parameter.in} · {schemaType(parameter.schema)}{parameter.required ? " · required" : ""}</span></dt>
                {#if parameter.description}<dd>{@render inline(parameter.description)}</dd>{/if}
                {#if parameter.schema?.enum}<dd>{#each parameter.schema.enum as value}<code>{String(value)}</code>{" "}{/each}</dd>{/if}
              </div>
            {/each}
          </dl>
        </section>
      {/if}

      {#if requestBody}
        <section>
          <h3>Request body</h3>
          <ApiSchemaFields schema={requestBody} {schemas} />
        </section>
      {/if}

      <section>
        <h3>Responses</h3>
        <div class="responses">
          {#each responses as [status, response] (status)}
            {@const schema = response.content?.["application/json"]?.schema}
            {#if schema}
              <details>
                <summary><code>{status}</code><span>{@render inline(response.description)}</span></summary>
                <div class="responseSchema"><ApiSchemaFields {schema} {schemas} /></div>
              </details>
            {:else}
              <p class="response"><code>{status}</code><span>{@render inline(response.description)}</span></p>
            {/if}
          {/each}
        </div>
      </section>
    </div>
  </div>
</article>

<style>
  article { container-type: inline-size; min-width: 0; border: 1px solid var(--color-border); border-radius: var(--radius-panel); background: var(--color-paper); }
  .endpointHead { padding: 24px; border-bottom: 1px solid var(--color-border); }
  .operation { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
  .operation > code { color: var(--color-text); font-size: .875rem; min-width: 0; overflow-wrap: anywhere; }
  .method { border-radius: 6px; padding: 4px 8px; background: var(--color-panel-soft); font: 700 .75rem var(--font-mono); color: var(--color-text); }
  .method[data-method="GET"] { background: var(--color-accent-soft); color: var(--color-text); }
  .method[data-method="DELETE"] { color: var(--color-danger); }
  h2 { margin: 12px 0 4px; font-size: 1.5rem; line-height: 2rem; }
  h3 { margin: 0 0 8px; font-size: 1rem; line-height: 1.5rem; }
  p, dd { margin: 0; color: var(--color-text-soft); font-size: .875rem; line-height: 1.45; overflow-wrap: anywhere; }
  code { font-family: var(--font-mono); }
  .details, .sections, .examples { display: grid; min-width: 0; gap: 24px; align-content: start; }
  .details { padding: 24px; }
  .details.withExamples { grid-template-areas: "examples" "sections"; }
  .withExamples .sections { grid-area: sections; }
  .examples { grid-area: examples; gap: 12px; }
  .credentials { display: grid; gap: 8px; margin: 0; padding: 0; list-style: none; }
  .credentials strong { font-size: .875rem; font-weight: 650; }
  .parameters { margin: 0; border-top: 1px solid var(--color-border); }
  .parameters > div { padding: 8px 0; border-bottom: 1px solid var(--color-border); }
  dt { display: flex; flex-wrap: wrap; align-items: baseline; gap: 8px; font-size: .8125rem; }
  dt span { color: var(--color-text-soft); }
  dd { margin-top: 4px; }
  .responses { border: 1px solid var(--color-border); border-radius: 8px; overflow: hidden; }
  .responses > * + * { border-top: 1px solid var(--color-border); }
  summary, .response { padding: 8px 12px; font-size: .8125rem; overflow-wrap: anywhere; }
  summary { cursor: pointer; }
  summary code, .response code { margin-right: 8px; color: var(--color-text); }
  .responseSchema { padding: 0 12px 12px; }
  .example { min-width: 0; overflow: hidden; border: 1px solid var(--color-border); border-radius: 8px; background: var(--color-panel); }
  .example header { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 8px 12px; border-bottom: 1px solid var(--color-border); flex-wrap: wrap; }
  .example h3 { margin: 0; font-size: .875rem; }
  .example button { min-height: 44px; padding: 4px 8px; border-radius: 8px; border: 1px solid var(--color-border); background: var(--color-paper); color: var(--color-text); font-size: .75rem; font-weight: 650; }
  .example button:hover:not(:disabled) { background: var(--color-accent-soft); }
  .example button:disabled { opacity: .65; }
  pre { margin: 0; padding: 12px; color: var(--color-text); overflow: auto; font-size: .8125rem; line-height: 1.45; tab-size: 2; }
  .copyStatus { padding: 0 12px 8px; font-size: .75rem; }
  @container (min-width: 780px) {
    .details.withExamples {
      grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
      grid-template-areas: "sections examples";
    }
  }
  @media (max-width: 640px) { .endpointHead, .details { padding: 16px; } }
</style>
