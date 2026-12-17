<script lang="ts">
  import { resolveSchema, schemaType, type ApiReference, type ApiSchema } from "$lib/business/api-reference";

  export let schema: ApiSchema;
  export let schemas: ApiReference["components"]["schemas"];

  type Field = { name: string; schema: ApiSchema; required: boolean };
  function fieldsFor(value: ApiSchema, all: typeof schemas, prefix = "", depth = 0): Field[] {
    const shape = resolveSchema(value, all);
    if (shape.type === "array" && shape.items) {
      return depth < 2 ? fieldsFor(shape.items, all, prefix, depth + 1) : [];
    }
    return Object.entries(shape.properties ?? {}).flatMap(([key, field]) => {
      const name = prefix + key;
      const row = { name, schema: field, required: shape.required?.includes(key) ?? false };
      return depth < 2 ? [row, ...fieldsFor(field, all, name + ".", depth + 1)] : [row];
    });
  }

  $: fields = fieldsFor(schema, schemas);
</script>

{#if fields.length}
  <dl aria-label={schemaType(schema)}>
    {#each fields as field (field.name)}
      <div>
        <dt><code>{field.name}</code><span>{schemaType(field.schema)}{field.schema.nullable ? " · nullable" : ""}</span>{#if field.required}<small>Required</small>{/if}</dt>
        {#if field.schema.description}<dd>{field.schema.description}</dd>{/if}
        {#if field.schema.enum?.length}<dd class="values">{#each field.schema.enum as value}<code>{String(value)}</code>{/each}</dd>{/if}
      </div>
    {/each}
  </dl>
{:else}
  <p class="type"><code>{schemaType(schema)}</code></p>
{/if}

<style>
  dl { margin: 0; border-top: 1px solid var(--color-border); }
  dl > div { padding: 8px 0; border-bottom: 1px solid var(--color-border); }
  dt, .values { display: flex; flex-wrap: wrap; align-items: baseline; gap: 4px 8px; }
  dt, dd { overflow-wrap: anywhere; }
  code { font-family: var(--font-mono); color: var(--color-text); font-size: .8125rem; }
  span, small, dd, .type { color: var(--color-text-soft); font-size: .8125rem; line-height: 1.4; }
  small { font-size: .75rem; }
  dd { margin: 4px 0 0; }
  .values code { background: var(--color-panel-soft); border-radius: 4px; padding: 0 4px; }
  .type { margin: 0; }
</style>
