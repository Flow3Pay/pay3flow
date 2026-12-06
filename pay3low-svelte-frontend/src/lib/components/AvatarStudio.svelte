<script lang="ts">
  import { onMount, tick } from "svelte";
  import { fade, fly } from "svelte/transition";
  import { locale } from "$lib/i18n";
  import { lockPageScroll } from "$lib/page-scroll-lock";
  import {
    AVATAR_PALETTES,
    bumpAvatarRevision,
    inferAvatarPalette,
    loadAvatarHistory,
    makeAvatarVariant,
    paletteFor,
    randomAvatarSeed,
    saveAvatarHistory,
    syncAvatarSelection,
    type AvatarVariant,
  } from "$lib/avatar-profile";

  export let identity: string;
  export let initialAvatar = "";
  export let token = "";
  export let onClose: () => void = () => {};
  export let onSaved: (variant: AvatarVariant) => void = () => {};

  let dialog: HTMLElement;
  let closeButton: HTMLButtonElement;
  let variants: AvatarVariant[] = [];
  let index = 0;
  let color: string | null = null;
  let dirty = false;
  let closing = false;
  let saving = false;

  $: say = (en: string, ru: string, hy: string) => $locale === "ru" ? ru : $locale === "hy" ? hy : en;
  $: current = variants[index] ?? null;
  $: preview = current?.avatar ?? initialAvatar;
  $: selectedPalette = paletteFor(color);
  $: selectedName = selectedPalette ? say(selectedPalette.en, selectedPalette.ru, selectedPalette.hy) : say("Auto colour", "Автоцвет", "Ավտոմատ գույն");

  onMount(() => {
    const stored = loadAvatarHistory(identity);
    const restored = stored && (!initialAvatar || stored.variants[stored.index]?.avatar === initialAvatar);
    if (restored && stored) {
      variants = stored.variants;
      index = stored.index;
      color = stored.variants[index]?.color ?? null;
    } else {
      const fallback = initialAvatar || makeAvatarVariant(identity, "", null).avatar;
      color = inferAvatarPalette(fallback);
      variants = [{ seed: "", color, avatar: fallback, created_at: Date.now() }];
      index = 0;
    }

    const unlock = lockPageScroll();
    void tick().then(() => closeButton?.focus());
    window.addEventListener("keydown", keydown);
    return () => {
      unlock();
      window.removeEventListener("keydown", keydown);
    };
  });

  function portal(node: HTMLElement) {
    document.body.appendChild(node);
    return { destroy() { node.remove(); } };
  }

  function selectColor(next: string | null) {
    if (closing) return;
    if (next === color) return;
    color = next;
    const existing = variants[index];
    if (existing) {
      // Recolour the current pattern in place; the regenerate button is what
      // creates a new history entry with fresh grid entropy.
      variants = variants.map((variant, at) => at === index ? makeAvatarVariant(identity, variant.seed, next) : variant);
      dirty = true;
    }
  }

  function regenerate() {
    if (closing) return;
    const variant = makeAvatarVariant(identity, randomAvatarSeed(), color);
    // Generating while reviewing an older variant starts a new branch.
    const next = [...variants.slice(0, index + 1), variant];
    const overflow = Math.max(0, next.length - 20);
    variants = next.slice(overflow);
    index = variants.length - 1;
    dirty = true;
  }

  function previous() {
    if (index <= 0) return;
    index -= 1;
    color = variants[index]?.color ?? null;
  }

  function nextVariant() {
    if (index >= variants.length - 1) return;
    index += 1;
    color = variants[index]?.color ?? null;
  }

  function finish() {
    if (closing) return;
    closing = true;
    const variant = variants[index];
    if (variant) {
      // Persist the cursor even when the trader only stepped back through the
      // generated history and did not repaint the picture.
      saveAvatarHistory(identity, variants, index);
      onSaved(variant);
      if (dirty || variant.avatar !== initialAvatar) {
        bumpAvatarRevision();
        if (token) {
          saving = true;
          // The local copy is already final. The server copy keeps the avatar
          // visible to counterparties and on the trader's other devices.
          void syncAvatarSelection(token, variant.avatar)
            .then(() => bumpAvatarRevision())
            .catch(() => {})
            .finally(() => { saving = false; });
        }
      }
    }
    onClose();
  }

  function keydown(event: KeyboardEvent) {
    if (closing) return;
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopImmediatePropagation();
      finish();
      return;
    }
    if (event.key === "ArrowLeft" && !isFormField(event.target)) {
      event.preventDefault();
      previous();
      return;
    }
    if (event.key === "ArrowRight" && !isFormField(event.target)) {
      event.preventDefault();
      nextVariant();
      return;
    }
    if (event.key !== "Tab" || !dialog) return;
    const items = [...dialog.querySelectorAll<HTMLElement>('button:not(:disabled), [tabindex]:not([tabindex="-1"])')]
      .filter(node => node.tabIndex >= 0 && node.checkVisibility());
    const first = items[0], last = items.at(-1);
    if (event.shiftKey && document.activeElement === first) { event.preventDefault(); last?.focus(); }
    else if (!event.shiftKey && document.activeElement === last) { event.preventDefault(); first?.focus(); }
  }

  function isFormField(target: EventTarget | null) {
    return target instanceof HTMLElement && !!target.closest("input, textarea, select, [contenteditable='true']");
  }
</script>

<div class="avatarBackdrop" use:portal transition:fade={{ duration: 160 }} role="presentation" on:mousedown={(event) => { if (event.target === event.currentTarget) finish(); }}>
  <div class="avatarStudio" bind:this={dialog} role="dialog" aria-modal="true" aria-labelledby="avatar-studio-title" transition:fly={{ y: 10, duration: 180 }}>
    <header class="studioHead">
      <div class="studioTitle">
        <span>{say("Profile image", "Изображение профиля", "Պրոֆիլի պատկեր")}</span>
        <h2 id="avatar-studio-title">{say("Avatar studio", "Студия аватара", "Ավատարի ստուդիա")}</h2>
      </div>
      <button class="close" type="button" bind:this={closeButton} aria-label={say("Close avatar studio", "Закрыть студию аватара", "Փակել ավատարի ստուդիան")} on:click={finish}>
        <kbd>esc</kbd>
        <svg width="18" height="18" viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="m7 7 10 10m0-10L7 17" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" /></svg>
      </button>
    </header>

    <div class="stage">
      <div class="avatarFrame" aria-live="polite">
        {#if preview}<img src={preview} width="152" height="152" alt={say("Selected avatar preview", "Предпросмотр выбранного аватара", "Ընտրված ավատարի նախադիտում")} />{/if}
        <span class="frameRing" aria-hidden="true"></span>
      </div>
      <div class="stageMeta">
        <span class="colorName"><i style={`--dot:${color ?? "transparent"}`} aria-hidden="true"></i>{selectedName}</span>
        <span class="variantCount">{index + 1} / {variants.length}</span>
      </div>
    </div>

    <div class="palette" role="group" aria-label={say("Avatar colour", "Цвет аватара", "Ավատարի գույն")}>
      <button type="button" class="swatch auto" class:selected={color === null} aria-pressed={color === null} aria-label={say("Auto colour", "Автоцвет", "Ավտոմատ գույն")} title={say("Auto colour", "Автоцвет", "Ավտոմատ գույն")} on:click={() => selectColor(null)}>
        <span class="autoSwatch" aria-hidden="true"></span>
        {#if color === null}<svg width="13" height="13" viewBox="0 0 20 20" fill="none" aria-hidden="true"><path d="m4.5 10 3.4 3.5 7.6-7.6" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" /></svg>{/if}
      </button>
      {#each AVATAR_PALETTES as palette (palette.id)}
        {@const selected = color?.toLowerCase() === palette.color.toLowerCase()}
        <button type="button" class="swatch" class:selected style={`--swatch:${palette.color}`} aria-pressed={selected} aria-label={say(palette.en, palette.ru, palette.hy)} title={say(palette.en, palette.ru, palette.hy)} on:click={() => selectColor(palette.color)}>
          {#if selected}<svg width="13" height="13" viewBox="0 0 20 20" fill="none" aria-hidden="true"><path d="m4.5 10 3.4 3.5 7.6-7.6" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" /></svg>{/if}
        </button>
      {/each}
    </div>

    <button class="regenerate" type="button" on:click={regenerate} disabled={closing}>
      <svg width="17" height="17" viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="M20 11a8 8 0 1 0-2.35 5.65M20 5v6h-6" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" /></svg>
      {say("Regenerate avatar", "Регенерация аватара", "Վերականգնել ավատարը")}
    </button>

    <div class="historyRow">
      <button class="nav" type="button" on:click={previous} disabled={index <= 0} aria-label={say("Previous avatar", "Предыдущий аватар", "Նախորդ ավատարը")}>
        <svg width="18" height="18" viewBox="0 0 20 20" fill="none" aria-hidden="true"><path d="m12.5 4-6 6 6 6" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" /></svg>
      </button>
      <div class="historyInfo">
        <strong>{say("Variant history", "История вариантов", "Տարբերակների պատմություն")}</strong>
        <span>{token ? say("Saved to your OTC wallet too", "Сохраняется и в OTC-кошелёк", "Պահվում է նաև OTC դրամապանակում") : say("Stored in this browser only", "Хранится только в этом браузере", "Պահվում է միայն այս զննարկիչում")}</span>
      </div>
      <button class="nav" type="button" on:click={nextVariant} disabled={index >= variants.length - 1} aria-label={say("Next avatar", "Следующий аватар", "Հաջորդ ավատարը")}>
        <svg width="18" height="18" viewBox="0 0 20 20" fill="none" aria-hidden="true"><path d="m7.5 4 6 6-6 6" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" /></svg>
      </button>
    </div>

    <footer class="studioFoot">
      <span class="syncState">
        {#if saving}
          <i class="spinner" aria-hidden="true"></i>{say("Syncing…", "Синхронизация…", "Համաժամեցում…")}
        {:else if token}
          <svg width="15" height="15" viewBox="0 0 20 20" fill="none" aria-hidden="true"><path d="m4.5 10 3.4 3.5 7.6-7.6" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" /></svg>{say("Visible to counterparties", "Виден контрагентам", "Տեսանելի է գործընկերներին")}
        {:else}
          <svg width="15" height="15" viewBox="0 0 20 20" fill="none" aria-hidden="true"><circle cx="10" cy="10" r="7" stroke="currentColor" stroke-width="1.5" /><path d="M10 9v4m0-6h.01" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" /></svg>{say("Sign in to show it everywhere", "Войдите, чтобы видеть аватар везде", "Մուտք գործեք՝ ամենուր տեսնելու համար")}
        {/if}
      </span>
      <button class="done" type="button" on:click={finish} disabled={closing}>{say("Done", "Готово", "Պատրաստ է")}</button>
    </footer>
  </div>
</div>

<style>
  .avatarBackdrop { position: fixed; inset: 0; z-index: 2100; display: grid; place-items: center; padding: 22px; background: #11172266; backdrop-filter: blur(5px); }
  .avatarStudio { display: flex; width: min(100%, 430px); max-height: min(760px, 92dvh); flex-direction: column; gap: 16px; overflow-y: auto; padding: 20px; border: 1px solid var(--color-border); border-radius: 16px; background: var(--color-paper); color: var(--color-text); box-shadow: 0 28px 90px #1117222e, 0 4px 14px #11172212; }
  .studioHead { display: flex; align-items: flex-start; justify-content: space-between; gap: 16px; }
  .studioTitle { display: grid; min-width: 0; gap: 3px; }
  .studioTitle > span { color: var(--color-good-ink); font-family: var(--font-mono); font-size: 10px; font-weight: 700; letter-spacing: .08em; text-transform: uppercase; }
  .studioTitle h2 { margin: 0; font-size: 21px; letter-spacing: -.035em; line-height: 1.2; }
  .close { display: flex; min-height: 36px; align-items: center; gap: 6px; padding: 0 10px; border: 1px solid var(--color-border); border-radius: 9px; background: var(--color-panel); color: var(--color-text-soft); font: inherit; cursor: pointer; }
  .close:hover { border-color: var(--color-border-strong); color: var(--color-text); }
  .close svg { display: none; }
  kbd { font: 10px var(--font-mono); border: 1px solid var(--color-border); padding: 2px 4px; border-radius: 4px; color: var(--color-text-faint); }
  .stage { display: grid; justify-items: center; gap: 10px; padding: 4px 0 2px; }
  .avatarFrame { position: relative; display: grid; width: 184px; height: 184px; place-items: center; border: 1px solid var(--color-border-strong); border-radius: 28px; background: var(--color-panel); box-shadow: inset 0 0 0 6px var(--color-paper), 0 10px 30px #11172214; }
  .avatarFrame img { position: relative; z-index: 1; width: 152px; height: 152px; border-radius: 22px; object-fit: cover; }
  .frameRing { position: absolute; inset: 10px; border: 1px dashed var(--color-border); border-radius: 22px; pointer-events: none; }
  .stageMeta { display: flex; min-width: 0; align-items: center; justify-content: center; gap: 10px; color: var(--color-text-soft); font-size: 11px; }
  .colorName { display: inline-flex; align-items: center; gap: 6px; }
  .colorName i { width: 8px; height: 8px; border: 1px solid var(--color-border-strong); border-radius: 50%; background: var(--dot); }
  .variantCount { font-family: var(--font-mono); font-size: 10px; color: var(--color-text-faint); }
  .palette { display: grid; justify-content: center; grid-template-columns: repeat(8, 34px); gap: 8px; padding: 12px; border: 1px solid var(--color-border); border-radius: 12px; background: var(--color-panel-soft); }
  .swatch { display: grid; width: 34px; height: 34px; min-height: 34px; place-items: center; padding: 0; border: 0; border-radius: 50%; background: var(--swatch); color: #152016; cursor: pointer; box-shadow: inset 0 0 0 1px #0000001c; transition: transform .14s ease, box-shadow .14s ease; }
  .swatch:hover { transform: translateY(-1px); }
  .swatch.selected { box-shadow: 0 0 0 2px var(--color-paper), 0 0 0 4px var(--color-good); }
  .swatch:focus-visible { outline: 2px solid var(--color-focus); outline-offset: 3px; }
  .swatch.auto { position: relative; background: conic-gradient(#d43d35, #d9b521, #8dcb00, #28a8d8, #5b63d8, #d65c9f, #d43d35); color: #fff; }
  .autoSwatch { position: absolute; inset: 5px; border-radius: 50%; background: var(--color-paper); }
  .swatch.auto svg { position: relative; z-index: 1; color: var(--color-text); }
  .regenerate { display: flex; min-height: 46px; align-items: center; justify-content: center; gap: 8px; padding: 10px 14px; border: 1px solid var(--color-accent-strong); border-radius: 10px; background: var(--color-accent); color: #152016; font: inherit; font-size: 13px; font-weight: 750; cursor: pointer; }
  .regenerate:hover { filter: brightness(1.03); }
  .regenerate:disabled { opacity: .55; cursor: default; }
  .historyRow { display: grid; grid-template-columns: 38px minmax(0, 1fr) 38px; align-items: center; gap: 10px; }
  .nav { display: grid; width: 38px; height: 38px; min-height: 38px; place-items: center; padding: 0; border: 1px solid var(--color-border); border-radius: 10px; background: var(--color-panel); color: var(--color-text); font: inherit; cursor: pointer; }
  .nav:hover:not(:disabled) { border-color: var(--color-border-strong); background: var(--color-accent-soft); }
  .nav:disabled { opacity: .35; cursor: default; }
  .historyInfo { display: grid; min-width: 0; justify-items: center; gap: 2px; text-align: center; }
  .historyInfo strong { font-size: 11px; font-weight: 650; }
  .historyInfo span { color: var(--color-text-soft); font-size: 10px; line-height: 1.4; }
  .studioFoot { display: flex; align-items: center; justify-content: space-between; gap: 12px; padding-top: 12px; border-top: 1px solid var(--color-border); }
  .syncState { display: inline-flex; min-width: 0; align-items: center; gap: 6px; color: var(--color-text-soft); font-size: 10px; line-height: 1.4; }
  .syncState svg { flex: 0 0 auto; color: var(--color-good-ink); }
  .spinner { width: 12px; height: 12px; flex: 0 0 auto; border: 2px solid var(--color-border-strong); border-top-color: var(--color-good-ink); border-radius: 50%; animation: spin .7s linear infinite; }
  .done { min-height: 38px; padding: 8px 18px; border: 1px solid var(--color-border-strong); border-radius: 9px; background: var(--color-panel); color: var(--color-text); font: inherit; font-size: 12px; font-weight: 700; cursor: pointer; }
  .done:hover { background: var(--color-accent-soft); }
  .done:disabled { opacity: .55; cursor: default; }
  .close:focus-visible, .regenerate:focus-visible, .nav:focus-visible, .done:focus-visible { outline: var(--focus-ring-width) solid var(--color-focus); outline-offset: 2px; }
  @keyframes spin { to { transform: rotate(360deg); } }
  @media (max-width: 520px) {
    .avatarBackdrop { align-items: end; padding: 0; }
    .avatarStudio { width: 100%; max-height: 90dvh; gap: 14px; padding: 18px 16px calc(16px + env(safe-area-inset-bottom)); border-radius: 18px 18px 0 0; }
    .close kbd { display: none; }
    .close svg { display: block; }
    .avatarFrame { width: 158px; height: 158px; border-radius: 24px; }
    .avatarFrame img { width: 130px; height: 130px; border-radius: 19px; }
    .frameRing { inset: 9px; border-radius: 19px; }
    /* Let the swatch grid reflow instead of forcing eight columns off a 320px screen. */
    .palette { grid-template-columns: repeat(auto-fit, minmax(30px, 1fr)); gap: 7px; padding: 10px; }
    .swatch { width: 100%; height: auto; min-height: 30px; aspect-ratio: 1; }
    .studioFoot { align-items: flex-start; }
  }
  @media (prefers-reduced-motion: reduce) { .swatch, .spinner { transition: none; animation: none; } }
</style>
