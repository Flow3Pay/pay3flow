<script lang="ts">
  import type { Snippet } from "svelte";
  import { page } from "$app/stores";
  import Header from "$lib/components/Header.svelte";
  import SignInBackdrop from "$lib/components/business/SignInBackdrop.svelte";
  import type { LayoutData } from "./$types";

  let { data, children }: { data: LayoutData; children: Snippet } = $props();

  /** Only pages that exist are listed: the workspace never ships a dead link. */
  const sections = [
    { href: "/business/projects", label: "Projects" },
    { href: "/business/activity", label: "Activity" },
    { href: "/business/docs", label: "API docs" },
  ];
  const current = $derived($page.url.pathname);
  const centerSignIn = $derived(!data.signedIn && current === "/business/projects");
</script>

<div class:centerSignIn>
  <Header activePage="b2b" />
  <div class="shell" class:signedIn={data.signedIn}>
    {#if centerSignIn}<SignInBackdrop />{/if}
    {#if data.signedIn}
      <aside class="workspaceControls">
        <nav class="workspaceNav" aria-label="B2B workspace">
          {#each sections as section (section.href)}
            <a href={section.href} class:active={current === section.href}
              aria-current={current === section.href ? "page" : undefined}>{section.label}</a>
          {/each}
          {#if data.routeEnv}
            <a href="/business/routes" class:active={current === "/business/routes"}
              aria-current={current === "/business/routes" ? "page" : undefined}>Payment links</a>
          {/if}
        </nav>
        <form method="POST" action="/business/projects?/signOut">
          <button type="submit">Sign out</button>
        </form>
      </aside>
    {/if}
    <main class="content">{@render children()}</main>
  </div>
</div>

<style>
  .shell { max-width: var(--layout-width); margin: 0 auto; padding: 32px var(--page-gutter) 64px; }
  .centerSignIn { display: grid; grid-template-rows: auto 1fr; min-block-size: 100dvh; }
  .centerSignIn .shell { position: relative; isolation: isolate; display: grid; align-items: center; inline-size: 100%; padding-block: 24px; }
  .shell.signedIn { display: grid; grid-template-columns: 176px minmax(0, 1fr); align-items: start; gap: 24px; }
  .content { min-width: 0; }
  .workspaceControls { position: sticky; top: 24px; padding: 8px; border: 1px solid var(--color-border); border-radius: var(--radius-panel); background: var(--color-paper); }
  .workspaceNav { display: grid; gap: 4px; }
  .workspaceControls a, .workspaceControls button { display: flex; align-items: center; width: 100%; min-height: 44px; padding: 8px 12px; border: 1px solid transparent; border-radius: 8px; background: transparent; color: var(--color-text-soft); font-size: .875rem; font-weight: 650; white-space: nowrap; }
  .workspaceControls a:hover, .workspaceControls button:hover { background: var(--color-panel-soft); color: var(--color-text); }
  .workspaceNav a.active { background: var(--color-accent-soft); color: var(--color-text); }
  .workspaceControls form { margin-top: 8px; padding-top: 8px; border-top: 1px solid var(--color-border); }
  @media (min-width: 960px) {
    /* Keep horizontal clipping without a scroll container between the sidebar and the viewport. */
    :global(html):has(.shell.signedIn), :global(body):has(.shell.signedIn) { overflow-x: clip; }
  }
  @media (max-width: 959px) {
    .shell.signedIn { grid-template-columns: minmax(0, 1fr); gap: 16px; }
    .workspaceControls { position: static; display: flex; justify-content: space-between; flex-wrap: wrap; gap: 4px; }
    .workspaceNav { display: flex; flex-wrap: wrap; }
    .workspaceControls a, .workspaceControls button { width: auto; }
    .workspaceControls form { margin: 0; padding: 0; border-top: 0; }
  }
</style>
