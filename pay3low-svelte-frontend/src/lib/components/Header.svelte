<script lang="ts">
  import WalletMenu from "./WalletMenu.svelte";
  import { tick } from "svelte";
  import { API_BASE_URL, apiUrl } from "$lib/api";
  import { locale, setLocale, t, cycleLocale, type Locale } from "$lib/i18n";
  import { hotkey } from "$lib/shortcuts";
  import { homeContent } from "$lib/home-content";
  import ScrambleLink from "./ScrambleLink.svelte";
  import { fly } from "svelte/transition";
  const moonIcon = "/icons/ui/moon.svg";
  const sunIcon = "/icons/ui/sun.svg";
  const menuIcon = "/icons/ui/menu.svg";

  export let activePage: "swap" | "otc" | "futures" | "about" | "providers" | "trends" = "swap";
  export let swapHref = "/#/swap";
  export let otcHref = "/#/otc";
  export let onOtcNavigate: () => void = () => {};
  const apiDocsHref = API_BASE_URL ? apiUrl("/scalar").toString() : "/scalar";
  let menuOpen = false;
  let menuDuration = 180;
  let menuWrap: HTMLDivElement;
  let menuPanel: HTMLDivElement;
  let menuToggle: HTMLButtonElement;
  $: activeLocale = $locale;
  const languages: { locale: Locale; name: string; flag: string }[] = [
    { locale: "en", name: "English", flag: "us" },
    { locale: "ru", name: "Русский", flag: "ru" },
    { locale: "hy", name: "Հայերեն", flag: "am" },
  ];
  let languageOpen = false;
  let languageWrap: HTMLDivElement;
  let languageButton: HTMLButtonElement;
  async function openLanguages() {
    languageOpen = true;
    await tick();
    languageWrap.querySelector<HTMLButtonElement>('[aria-selected="true"]')?.focus();
  }
  function closeLanguages(restoreFocus = false) {
    languageOpen = false;
    if (restoreFocus) languageButton?.focus();
  }
  function selectLanguage(language: Locale) { setLocale(language); closeLanguages(true); }
  /** Ctrl+Alt+L switches the language without opening the picker. */
  function cycleLanguage() {
    closeLanguages();
    setLocale(cycleLocale(activeLocale));
  }
  function outsideLanguage(event: PointerEvent) {
    if (languageOpen && !languageWrap.contains(event.target as Node)) closeLanguages();
  }
  function languageFocus(event: FocusEvent) {
    if (languageOpen && !languageWrap.contains(event.relatedTarget as Node | null)) closeLanguages();
  }
  function languageKeys(event: KeyboardEvent) {
    if (!languageOpen) {
      if (event.target === languageButton && ["ArrowDown", "ArrowUp"].includes(event.key)) { event.preventDefault(); void openLanguages(); }
      return;
    }
    if (event.key === "Escape") { event.preventDefault(); event.stopImmediatePropagation(); closeLanguages(true); }
    else if (["ArrowUp", "ArrowDown", "Home", "End"].includes(event.key)) {
      event.preventDefault();
      const options = [...languageWrap.querySelectorAll<HTMLButtonElement>('[role="option"]')];
      const index = options.indexOf(document.activeElement as HTMLButtonElement);
      const next = event.key === "Home" ? 0 : event.key === "End" ? options.length - 1 : (index + (event.key === "ArrowDown" ? 1 : -1) + options.length) % options.length;
      options[next]?.focus();
    }
  }

  async function openMenu(last = false) {
    closeLanguages();
    menuDuration = window.matchMedia("(prefers-reduced-motion: reduce)").matches ? 0 : 180;
    menuOpen = true;
    await tick();
    const items = menuPanel?.querySelectorAll<HTMLAnchorElement>('[role="menuitem"]');
    (last ? items?.[items.length - 1] : items?.[0])?.focus();
  }
  function closeMenu(restoreFocus = false) {
    menuOpen = false;
    if (restoreFocus) menuToggle?.focus();
  }
  function outsideMenu(event: PointerEvent) {
    if (menuOpen && !menuWrap.contains(event.target as Node)) closeMenu();
  }
  function menuFocus(event: FocusEvent) {
    if (menuOpen && !menuWrap.contains(event.relatedTarget as Node | null)) closeMenu();
  }
  function onKeyDown(event: KeyboardEvent) {
    if (!menuOpen) {
      if (event.target === menuToggle && ["ArrowDown", "ArrowUp"].includes(event.key)) {
        event.preventDefault();
        void openMenu(event.key === "ArrowUp");
      }
      return;
    }
    if (event.key === "Escape") { event.preventDefault(); closeMenu(true); }
    else if (["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) {
      event.preventDefault();
      const items = [...menuPanel.querySelectorAll<HTMLAnchorElement>('[role="menuitem"]')];
      const index = items.indexOf(document.activeElement as HTMLAnchorElement);
      const next = event.key === "Home" ? 0 : event.key === "End" ? items.length - 1 : (index + (event.key === "ArrowDown" ? 1 : -1) + items.length) % items.length;
      items[next]?.focus();
    }
  }
  function toggleTheme() {
    const root = document.documentElement;
    const theme = root.dataset.theme === "dark" ? "light" : "dark";
    root.dataset.theme = theme;
    root.dataset.themeManual = "true";
    try { localStorage.setItem("pay3flow-theme", theme); } catch {}
  }
</script>

<svelte:window on:keydown={(event) => { languageKeys(event); if (!event.defaultPrevented) onKeyDown(event); }} on:pointerdown={(event) => { outsideLanguage(event); outsideMenu(event); }} />
<header class="header">
  <div class="inner">
    <a class="brand" href={swapHref} aria-label="Pay3Flow"><img class="logo" src="/icons/assets/pay3flow-mark.svg" alt="" width="34" height="34" /><span class="wordmark">Pay3Flow</span></a>
    <nav class="productNav" aria-label={t("Exchange mode", {}, activeLocale)}>
      <ScrambleLink href={swapHref} label="SWAP" shortcutIndex={1} active={activePage === "swap"} current={activePage === "swap" ? "page" : undefined}><span slot="icon" class="railGlyph">⇄</span></ScrambleLink>
      <!-- Futures navigation paused by product decision; retain draft link for later.
      <ScrambleLink href="/futures" label={activeLocale === "ru" ? "ФЬЮЧЕРСЫ" : activeLocale === "hy" ? "ՖՅՈՒՉԵՐՍՆԵՐ" : "FUTURES"} active={activePage === "futures"} current={activePage === "futures" ? "page" : undefined} />
      -->
      <ScrambleLink href={otcHref} label="OTC EVER" shortcutIndex={2} active={activePage === "otc"} current={activePage === "otc" ? "page" : undefined} onNavigate={onOtcNavigate}><img slot="icon" src="/icons/assets/ever.svg" width="20" height="20" alt="" /></ScrambleLink>
      <ScrambleLink href="/trends" label={t("TRENDS", {}, activeLocale)} shortcutIndex={3} active={activePage === "trends"} current={activePage === "trends" ? "page" : undefined}><img slot="icon" class="trendsIcon" src="/icons/ui/search-activity.svg" width="20" height="20" alt="" /></ScrambleLink>
      <ScrambleLink href="/providers" label={t("Platforms", {}, activeLocale).toLocaleUpperCase(activeLocale)} shortcutIndex={4} active={activePage === "providers"} current={activePage === "providers" ? "page" : undefined}><span slot="icon" class="railGlyph">▦</span></ScrambleLink>
    </nav>
    <div class="utilityActions">
      <WalletMenu />
      <div class="languageWrap" bind:this={languageWrap} on:focusout={languageFocus}>
        <button class="languageToggle" bind:this={languageButton} type="button" on:click={() => languageOpen ? closeLanguages() : openLanguages()} aria-label={t("Switch language", {}, activeLocale)} aria-haspopup="listbox" aria-controls="header-language-menu" aria-expanded={languageOpen} use:hotkey={{ keys: "ctrl+alt+l", allowInInputs: true, global: true, run: cycleLanguage }}><svg class="languageGlobe" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="M12 22C6.477 22 2 17.523 2 12C2 6.477 6.477 2 12 2C17.523 2 22 6.477 22 12C22 17.523 17.523 22 12 22ZM9.71 19.667C8.72341 17.5743 8.15187 15.3102 8.027 13H4.062C4.25659 14.5389 4.89392 15.9882 5.89657 17.1717C6.89922 18.3552 8.22401 19.2221 9.71 19.667V19.667ZM10.03 13C10.181 15.439 10.878 17.73 12 19.752C13.1523 17.6766 13.8254 15.3695 13.97 13H10.03V13ZM19.938 13H15.973C15.8481 15.3102 15.2766 17.5743 14.29 19.667C15.776 19.2221 17.1008 18.3552 18.1034 17.1717C19.1061 15.9882 19.7434 14.5389 19.938 13V13ZM4.062 11H8.027C8.15187 8.68979 8.72341 6.42569 9.71 4.333C8.22401 4.77788 6.89922 5.64475 5.89657 6.8283C4.89392 8.01184 4.25659 9.4611 4.062 11V11ZM10.031 11H13.969C13.8248 8.6306 13.152 6.32353 12 4.248C10.8477 6.32345 10.1746 8.63052 10.03 11H10.031ZM14.29 4.333C15.2766 6.42569 15.8481 8.68979 15.973 11H19.938C19.7434 9.4611 19.1061 8.01184 18.1034 6.8283C17.1008 5.64475 15.776 4.77788 14.29 4.333V4.333Z" /></svg><md-ripple></md-ripple></button>
        {#if languageOpen}<div class="languageMenu" id="header-language-menu" role="listbox" aria-label={t("Switch language", {}, activeLocale)}>{#each languages as language}<button type="button" role="option" tabindex="-1" aria-selected={activeLocale === language.locale} on:click={() => selectLanguage(language.locale)}><img class="languageFlag" src={`/icons/flags/${language.flag}.svg`} alt="" width="22" height="22" /><span lang={language.locale}>{language.name}</span>{#if activeLocale === language.locale}<span class="languageCheck" aria-hidden="true">✓</span>{/if}</button>{/each}</div>{/if}
      </div>
      <button class="themeToggle" type="button" on:click={toggleTheme} aria-label={t("Switch theme", {}, activeLocale)} use:hotkey={{ keys: "alt+t", allowInInputs: true, global: true }}><img class="moonIcon" src={moonIcon} alt="" width="20" height="20" /><img class="sunIcon" src={sunIcon} alt="" width="20" height="20" /><md-ripple></md-ripple></button>
      <div class="menuWrap" bind:this={menuWrap} on:focusout={menuFocus}>
        <button class="menuToggle" bind:this={menuToggle} type="button" aria-haspopup="menu" aria-controls="header-menu" aria-expanded={menuOpen} aria-label={t("Open menu", {}, activeLocale)} use:hotkey={{ keys: ["alt+esc", "alt+m"], allowInInputs: true, global: true }} on:click={() => menuOpen ? closeMenu() : openMenu()}><img src={menuIcon} alt="" width="20" height="20" /><md-ripple></md-ripple></button>
        {#if menuOpen}
          <div id="header-menu" class="actionsPanel" bind:this={menuPanel} role="menu" aria-label={t("Menu", {}, activeLocale)} in:fly={{ y: -6, duration: menuDuration }} out:fly={{ y: -4, duration: menuDuration * 2 / 3 }}>
          <div class="actions">
            <a role="menuitem" tabindex="-1" class="aboutLink" href="/about" aria-current={activePage === "about" ? "page" : undefined} on:click={() => closeMenu()}><img src="/icons/assets/pay3flow-mark.svg" alt="" width="20" height="20" /><span>{homeContent[activeLocale].aboutTitle}</span></a>
            <a role="menuitem" tabindex="-1" class="apiDocsLink" href={apiDocsHref} target="_blank" rel="noreferrer noopener" aria-label={t("Open API documentation", {}, activeLocale)} on:click={() => closeMenu()}><img class="scalarMarkLight" src="/icons/venues/scalar.png" alt="" width="20" height="20" aria-hidden="true" /><img class="scalarMarkDark" src="/icons/venues/scalar-dark.png" alt="" width="20" height="20" aria-hidden="true" /><span>API DOCS</span></a>
            <a role="menuitem" tabindex="-1" class="telegramLink" href="https://t.me/pay3flow" target="_blank" rel="noreferrer noopener" aria-label={t("Open Pay3Flow Telegram channel", {}, activeLocale)} on:click={() => closeMenu()}><img src="/icons/assets/telegram-messenger.png" alt="" width="20" height="20" /><span class="mobileActionLabel">Telegram</span></a>
            <a role="menuitem" tabindex="-1" class="githubLink" href="https://github.com/Flow3Pay/pay3flow" target="_blank" rel="noreferrer noopener" aria-label={t("Open Pay3Flow on GitHub", {}, activeLocale)} on:click={() => closeMenu()}><svg viewBox="0 0 24 24" aria-hidden="true"><path fill="currentColor" d="M12 .7a11.3 11.3 0 0 0-3.58 22.02c.57.1.78-.25.78-.55v-2.16c-3.18.7-3.85-1.34-3.85-1.34-.52-1.32-1.27-1.67-1.27-1.67-1.04-.71.08-.7.08-.7 1.15.08 1.76 1.18 1.76 1.18 1.02 1.75 2.68 1.24 3.34.95.1-.74.4-1.24.73-1.53-2.54-.29-5.2-1.27-5.2-5.65 0-1.25.45-2.26 1.18-3.06-.12-.29-.51-1.45.11-3.02 0 0 .96-.31 3.12 1.17a10.8 10.8 0 0 1 5.68 0c2.16-1.48 3.12-1.17 3.12-1.17.62 1.57.23 2.73.11 3.02.73.8 1.18 1.81 1.18 3.06 0 4.39-2.67 5.35-5.21 5.64.41.36.78 1.08.78 2.18v3.23c0 .3.2.65.79.54A11.3 11.3 0 0 0 12 .7Z" /></svg><span class="mobileActionLabel">GitHub</span></a>
          </div>
          </div>
        {/if}
      </div>
    </div>
  </div>
</header>
<style>
  .header {
    position: relative;
    z-index: 50;
    padding-inline: var(--page-gutter);
    border-bottom: 1px solid var(--md-sys-color-outline-variant);
    background: var(--md-sys-color-surface-container-lowest);
    color: var(--md-sys-color-on-surface);
  }

  .inner {
    display: grid;
    width: min(var(--layout-width), 100%);
    min-height: 72px;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    gap: 20px;
    margin-inline: auto;
  }

  :global(.materialSwap) .inner { width: min(var(--swap-layout-width), 100%); }

  .brand { display: flex; width: fit-content; min-width: 44px; min-height: 44px; align-items: center; gap: 9px; border-radius: 8px; }
  .logo { display: block; flex: 0 0 auto; }
  .wordmark { font-size: 19px; font-weight: 800; letter-spacing: -.05em; }

  .productNav {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 4px;
    padding: 4px;
    border-radius: 999px;
    background: var(--md-sys-color-surface-container-low);
  }

  .productNav :global(a) {
    position: relative;
    display: grid;
    min-height: 44px;
    place-items: center;
    padding-inline: 16px;
    border-radius: 999px;
    color: var(--md-sys-color-on-surface-variant);
    font-size: 12px;
    font-weight: 750;
    white-space: nowrap;
  }

  .productNav :global(a:hover) { background: var(--md-sys-color-surface-container-high); }
  .productNav :global(a.active) {
    background: var(--md-sys-color-primary-container);
    color: var(--md-sys-color-on-primary-container);
  }

  .utilityActions { display: flex; justify-self: end; align-items: center; gap: 5px; }
  .utilityActions :global(.walletControls) {
    min-height: 44px;
    border-color: var(--md-sys-color-outline);
    border-radius: 999px;
    background: var(--md-sys-color-surface-container-lowest);
  }
  .utilityActions :global(.walletToggle) {
    padding-inline: 14px;
    color: var(--md-sys-color-on-surface);
  }
  .utilityActions :global(.avatarButton) { width: 44px; flex-basis: 44px; }
  .utilityActions :global(.walletControls > button:hover) { background: var(--md-sys-color-surface-container); }
  .utilityActions :global(.walletControls > button:focus-visible) { outline-offset: -3px; }

  .themeToggle, .languageToggle, .menuToggle {
    position: relative;
    display: grid;
    width: 44px;
    height: 44px;
    flex: 0 0 auto;
    place-items: center;
    border-radius: 999px;
  }

  .themeToggle:hover, .languageToggle:hover, .menuToggle:hover,
  .languageToggle[aria-expanded="true"], .menuToggle[aria-expanded="true"] {
    background: var(--md-sys-color-surface-container);
  }

  .languageWrap, .menuWrap { position: relative; flex: 0 0 auto; }
  .languageGlobe { display: block; width: 20px; height: 20px; }
  .languageFlag { display: block; flex: 0 0 auto; border-radius: 4px; }
  .languageMenu, .actionsPanel {
    position: absolute;
    top: calc(100% + 8px);
    right: 0;
    z-index: 80;
    padding: 6px;
    border: 1px solid var(--md-sys-color-outline-variant);
    border-radius: 16px;
    background: var(--md-sys-color-surface-container-lowest);
    box-shadow: 0 8px 24px color-mix(in srgb, var(--md-sys-color-shadow) 16%, transparent);
  }
  .languageMenu { width: 184px; }
  .actionsPanel { width: min(250px, calc(100vw - 24px)); max-height: calc(100dvh - 82px); overflow-y: auto; }
  .actions { display: grid; }
  .languageMenu button, .actions a {
    display: flex;
    width: 100%;
    min-height: 44px;
    align-items: center;
    gap: 10px;
    padding: 8px 12px;
    border-radius: 12px;
    color: var(--md-sys-color-on-surface);
    text-align: left;
    font-size: 13px;
  }
  .languageMenu button:hover, .languageMenu button:focus-visible, .actions a:hover, .actions a:focus-visible {
    background: var(--md-sys-color-surface-container);
  }
  .languageMenu button[aria-selected="true"] { background: var(--md-sys-color-primary-container); color: var(--md-sys-color-on-primary-container); }
  .languageCheck { margin-left: auto; }
  .actions img, .actions svg { display: block; width: 20px; height: 20px; flex: 0 0 auto; }
  .actions .scalarMarkDark, .sunIcon { display: none; }
  .menuToggle img, .moonIcon { filter: brightness(0); }
  :global(html[data-theme="dark"]) .menuToggle img, :global(html[data-theme="dark"]) .sunIcon { filter: brightness(0) invert(1); }
  :global(html[data-theme="dark"]) .scalarMarkLight, :global(html[data-theme="dark"]) .moonIcon { display: none; }
  :global(html[data-theme="dark"]) .scalarMarkDark, :global(html[data-theme="dark"]) .sunIcon { display: block; }

  @media (min-width: 1120px) and (min-height: 480px) {
    .header {
      position: fixed;
      inset-block: 0;
      inset-inline-start: 0;
      width: var(--desktop-rail-width);
      padding: 0;
      border-bottom: 0;
      border-inline-end: 1px solid var(--md-sys-color-outline-variant);
    }

    .inner {
      display: flex;
      width: 100%;
      height: 100%;
      flex-direction: column;
      align-items: stretch;
      gap: 12px;
      padding: 12px 6px 8px;
    }

    .brand { align-self: center; justify-content: center; }
    .wordmark { display: none; }

    .productNav {
      grid-template-columns: minmax(0, 1fr);
      padding: 0;
      border-radius: 0;
      background: transparent;
    }

    .productNav :global(a) {
      min-height: 56px;
      align-content: center;
      gap: 2px;
      padding: 2px 3px;
      border-radius: 12px;
      text-align: center;
      white-space: normal;
    }

    .productNav :global(.scrambleLabel) { white-space: normal; overflow-wrap: anywhere; }
    .productNav :global(.railIcon) {
      display: grid;
      width: 56px;
      height: 32px;
      place-items: center;
      border-radius: 999px;
    }
    .railGlyph { font-size: 22px; line-height: 1; }
    :global(html[data-theme="dark"]) .trendsIcon { filter: invert(1); }
    .productNav :global(a.active) { background: transparent; color: var(--md-sys-color-on-surface); }
    .productNav :global(a.active .railIcon) { background: var(--md-sys-color-primary-container); }

    .utilityActions {
      position: relative;
      display: grid;
      grid-template-columns: repeat(2, 1fr);
      justify-items: center;
      gap: 2px;
      margin-block-start: auto;
    }

    .utilityActions :global(.walletMenu) { grid-column: 1 / -1; width: 100%; }
    .utilityActions :global(.walletToggle) { flex: 1; justify-content: center; gap: 2px; padding-inline: 0; }
    .utilityActions :global(.walletToggle .walletLabel) { display: none; }
    .utilityActions :global(.walletToggle .walletCount) { display: inline; }

    .languageWrap, .menuWrap { position: static; }
    .menuWrap { grid-column: 1 / -1; }
    .languageMenu, .actionsPanel {
      top: auto;
      right: auto;
      bottom: 0;
      left: calc(100% + 20px);
    }
  }

  @media (max-width: 860px) {
    .inner { grid-template-columns: minmax(0, 1fr) auto; gap: 4px 12px; padding-block: 8px; }
    .productNav { grid-column: 1 / -1; grid-row: 2; justify-self: center; width: min(500px, 100%); }
  }

  @media (max-width: 640px) {
    .logo { width: 29px; height: 29px; }
    .wordmark { font-size: 17px; }
    .utilityActions { gap: 2px; }
    .utilityActions :global(.walletToggle) { padding-inline: 8px; }
    .productNav { grid-template-columns: repeat(4, auto); }
    .productNav :global(a) { padding-inline: 2px; }
  }

  @media (max-width: 355px) {
    .wordmark { display: none; }
  }
</style>
