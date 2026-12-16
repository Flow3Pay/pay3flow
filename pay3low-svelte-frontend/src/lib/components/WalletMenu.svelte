<script lang="ts">
  import "@near-wallet-selector/modal-ui/styles.css";
  import { onMount, tick } from "svelte";
  import { get } from "svelte/store";
  import { fade, fly } from "svelte/transition";
  import { lockPageScroll } from "$lib/page-scroll-lock";
  import { locale, t } from "$lib/i18n";
  import { hotkey } from "$lib/shortcuts";
  import { assetIcon } from "$lib/icons";
  import { sameWalletAddress } from "$lib/wallet-amount";
  import { wallets, connectWallet, disconnectFamily, restoreWallets } from "$lib/wallet-session";
  import { avatarRevision, resolveAvatarTarget, type AvatarTarget } from "$lib/avatar-profile";
  import { getAnonymousUserId } from "$lib/anonymous-user";
import { chainIdForNetwork, evmWalletChoices, extraExecutionWalletChoices, usesAppKitEvm, walletConnectEvmAvailable, WALLETCONNECT_EVM_CONNECTOR_ID, walletFamily, type WalletFamily } from "$lib/wallet-execution";
  import { getWalletCustody, otcEvmNetwork, otcP2pNetwork, setWalletCustody, walletNetwork, type WalletCustodyPreference } from "$lib/otc/service";
  import { mobileWalletLinks, type MobileWalletLink } from "$lib/mobile-wallet-links";
  import { walletDialogMode, otcWalletDialog, walletConnectionNetwork, venueWalletMenu, openWalletDialog, closeWalletDialog } from "$lib/wallet-dialog";
  import PickerOptionCard from "./PickerOptionCard.svelte";
  import AvatarStudio from "./AvatarStudio.svelte";

  const choices: { family: WalletFamily; network: string; label: string; icon: string; keywords: string }[] = [
    { family: "evm", network: "", label: "EVM", icon: "/icons/assets/eth.png", keywords: "ETH EVM эфир этериум" },
    { family: "everscale", network: "everscale", label: "Everscale", icon: "/icons/assets/ever.svg", keywords: "EVER эверскейл" },
    { family: "solana", network: "solana", label: "Solana", icon: "/icons/assets/sol.png", keywords: "SOL Solana солана" },
    { family: "ton", network: "ton", label: "TON", icon: assetIcon("ton"), keywords: "Toncoin TON telegram" },
    { family: "tron", network: "tron", label: "TRON", icon: "/icons/assets/trx.webp", keywords: "TRX трон" },
    { family: "aptos", network: "aptos", label: "Aptos", icon: "/icons/assets/apt.png", keywords: "APT aptos" },
    { family: "sui", network: "sui", label: "Sui", icon: "/icons/assets/sui.png", keywords: "SUI sui" },
    { family: "near", network: "near", label: "NEAR", icon: assetIcon("near"), keywords: "NEAR Protocol нир" },
  ];
  $: open = $walletDialogMode !== null;
  $: account = $walletDialogMode === "otc" ? $otcWalletDialog : null;
  $: if (open && $walletConnectionNetwork) void openRequestedConnection($walletConnectionNetwork);
  let query = "";
  $: if (!open) { query = ""; error = ""; connectorStep = null; evmStep = null; }
  let searchInput: HTMLInputElement;
  let busy: WalletFamily | null = null;
  let error = "";
  let dialog: HTMLDivElement;
  let providerHandoff = false;
  let anonymousUserId = "";
  let avatarTarget: AvatarTarget | null = null;
  let avatarStudioOpen = false;
  let mobile = false;
  let appLinks: MobileWalletLink[] = [];
  type ConnectorOption = { id: string; name: string; icon?: string };
  type ConnectorStep = { family: WalletFamily; network: string; label: string; options: ConnectorOption[] };
  let connectorStep: ConnectorStep | null = null;
  type NetworkStep = { networks: { family: WalletFamily; network: string; label: string; icon: string; keywords: string }[] };
  let evmStep: NetworkStep | null = null;
  const evmNetworkChoices: { family: WalletFamily; network: string; label: string; icon: string; keywords: string }[] = [
    { family: "evm", network: "ethereum", label: "Ethereum", icon: "/icons/assets/eth.png", keywords: "ETH EVM эфир этериум" },
    { family: "evm", network: "bnb-smart-chain", label: "BNB Smart Chain", icon: "/icons/assets/bnb.png", keywords: "BNB BSC Binance EVM" },
    { family: "evm", network: "optimism", label: "Optimism", icon: "/icons/assets/optimism.png", keywords: "OP EVM" },
    { family: "evm", network: "polygon-pos", label: "Polygon", icon: "/icons/assets/matic.png", keywords: "POL MATIC EVM" },
    { family: "evm", network: "base", label: "Base", icon: "/icons/assets/base.png", keywords: "Coinbase EVM" },
    { family: "evm", network: "avalanche-c", label: "Avalanche C-Chain", icon: "/icons/assets/avax.png", keywords: "AVAX Avalanche EVM" },
    { family: "evm", network: "arbitrum-one", label: "Arbitrum One", icon: "/icons/assets/arbitrum.png", keywords: "ARB EVM" },
    { family: "evm", network: "gnosis", label: "Gnosis", icon: "/icons/assets/gnosis.png", keywords: "GNO xDai EVM" },
    { family: "evm", network: "linea", label: "Linea", icon: "/icons/assets/linea.png", keywords: "EVM" },
    { family: "evm", network: "plasma", label: "Plasma", icon: "/icons/assets/plasma.png", keywords: "EVM" },
    { family: "evm", network: "ink", label: "Ink", icon: "/icons/assets/ink.png", keywords: "Kraken EVM" },
    { family: "evm", network: "sei", label: "Sei", icon: assetIcon("sei"), keywords: "SEI EVM" },
  ];
  type CustodyState = { loaded: boolean; loading: boolean; saving: boolean; custodial: boolean; error?: string };
  let custodyPreferences: Record<string, CustodyState> = {};
  let custodyToken = "";
  $: if ((account?.session?.token ?? "") !== custodyToken) {
    custodyToken = account?.session?.token ?? "";
    custodyPreferences = {};
  }
  $: if (open && account?.session) {
    const current = account;
    const token = account.session.token;
    for (const choice of choices) {
      if (!current.proofChains.includes(choice.network) || !current.custodyChains.includes(choice.network)) continue;
      const connected = $wallets[choice.family];
      const proven = current.bound.find(value => value.startsWith(`${choice.network}:`))?.slice(choice.network.length + 1).trim();
      if (connected && proven && sameWalletAddress(choice.family, proven, connected.address)) {
        void loadCustody(token, choice.network, proven);
      }
    }
  }
  $: handoff = providerHandoff;
  $: working = Boolean(busy || account?.busy);
  let motionDuration = 160;
  let toggle: HTMLButtonElement;
  let dragging = false;
  let dragStartY = 0;
  let dragDistance = 0;
  $: count = $venueWalletMenu?.count ?? Object.keys($wallets).length;
  $: if (anonymousUserId) { $avatarRevision; avatarTarget = resolveAvatarTarget(anonymousUserId); }
  $: avatar = avatarTarget?.avatar ?? "";
  $: terms = query.normalize("NFKC").toLowerCase().trim().split(/\s+/).filter(Boolean);
  $: visibleChoices = choices.filter(choice => {
    const text = `${choice.label} ${choice.network} ${choice.family} ${choice.keywords} ${$wallets[choice.family]?.address ?? ''}`.toLowerCase();
    return terms.every(term => text.includes(term));
  });
  $: connectorResults = connectorStep
    ? connectorStep.options.filter(option => {
        const text = `${option.name} ${option.id}`.toLowerCase();
        return terms.every(term => text.includes(term));
      })
    : [];
  $: evmNetworkResults = evmStep
    ? evmStep.networks.filter(choice => {
        const text = `${choice.label} ${choice.network} ${choice.family} ${choice.keywords}`.toLowerCase();
        return terms.every(term => text.includes(term));
      })
    : [];
  $: copy = (key: string, params: Record<string, string | number> = {}) => t(key, params, $locale);
  onMount(() => {
    anonymousUserId = getAnonymousUserId() ?? "";
    const refreshAvatar = () => { if (anonymousUserId) avatarTarget = resolveAvatarTarget(anonymousUserId); };
    const refreshStoredAvatar = (event: StorageEvent) => {
      if (!event.key || event.key.startsWith("pay3flow.avatar.history.v1:") || event.key === "pay3flow.otc.session.v1") refreshAvatar();
    };
    window.addEventListener("pay3flow:otc-session", refreshAvatar);
    window.addEventListener("storage", refreshStoredAvatar);
    mobile = matchMedia("(max-width: 980px)").matches
      && (navigator.maxTouchPoints > 0 || /Android|iPhone|iPad|iPod/i.test(navigator.userAgent));
    if (mobile) appLinks = mobileWalletLinks(window.location.href);
    void restoreWallets();
    const resetWalletDialog = () => {
      if (get(walletDialogMode) === null) return;
      busy = null; providerHandoff = false;
      closeWalletDialog();
    };
    const resetOnReturn = () => { if (document.visibilityState === "visible") resetWalletDialog(); };
    window.addEventListener("pagehide", resetWalletDialog);
    document.addEventListener("visibilitychange", resetOnReturn);
    const media = matchMedia("(prefers-reduced-motion: reduce)");
    const updateMotion = () => motionDuration = media.matches ? 0 : 160;
    updateMotion(); media.addEventListener("change", updateMotion);
    return () => {
      media.removeEventListener("change", updateMotion);
      window.removeEventListener("pagehide", resetWalletDialog);
      document.removeEventListener("visibilitychange", resetOnReturn);
      window.removeEventListener("pay3flow:otc-session", refreshAvatar);
      window.removeEventListener("storage", refreshStoredAvatar);
    };
  });

  function openAvatarStudio() {
    if (!avatarTarget?.avatar) return;
    avatarStudioOpen = true;
  }

  function closeAvatarStudio() {
    avatarStudioOpen = false;
    if (anonymousUserId) avatarTarget = resolveAvatarTarget(anonymousUserId);
  }

  function handleAvatarSaved() {
    if (anonymousUserId) avatarTarget = resolveAvatarTarget(anonymousUserId);
  }

  function portal(node: HTMLDivElement) {
    const previousFocus = document.activeElement as HTMLElement | null;
    document.body.appendChild(node);
    // The backdrop already blocks pointer input; making the shell inert used to
    // trap the page when a wallet modal closed without completing the connect.
    const unlock = lockPageScroll();
    void tick().then(() => searchInput?.focus());
    return { destroy() {
      unlock(); node.remove(); previousFocus?.focus();
    } };
  }
  async function focusChoice(network: string) {
    await tick();
    if (open) (dialog.querySelector<HTMLElement>(`[data-network="${network}"] .optionCard`) ?? searchInput)?.focus();
  }
  function clearSearch() { query = ""; searchInput?.focus(); }
  function loginChain(network: string): "ethereum" | "everscale" | null {
    return network === "ethereum" || network === "everscale" ? network : null;
  }
  function walletChainId(network: string) {
    return account && network === "ethereum" ? otcEvmNetwork().chainId : chainIdForNetwork(network);
  }
  function custodyKey(network: string, address: string) { return JSON.stringify([network, address]); }
  async function loadCustody(token: string, network: string, address: string, retry = false) {
    const key = custodyKey(network, address);
    const current = custodyPreferences[key];
    if (current?.loading || current?.loaded || (current?.error && !retry)) return;
    custodyPreferences = { ...custodyPreferences, [key]: { loaded: false, loading: true, saving: false, custodial: false } };
    try {
      const preference: WalletCustodyPreference = await getWalletCustody(token, network, address);
      if (account?.session?.token !== token) return;
      custodyPreferences = { ...custodyPreferences, [key]: { loaded: true, loading: false, saving: false, custodial: preference.custodial } };
    } catch (cause) {
      if (account?.session?.token !== token) return;
      custodyPreferences = { ...custodyPreferences, [key]: {
        loaded: false, loading: false, saving: false, custodial: false,
        error: cause instanceof Error ? cause.message : copy("Could not load custody preference.")
      } };
    }
  }
  async function updateCustody(network: string, address: string, custodial: boolean) {
    const current = account?.session;
    const key = custodyKey(network, address);
    const previous = custodyPreferences[key];
    if (!current || !previous?.loaded || previous.saving) return;
    custodyPreferences = { ...custodyPreferences, [key]: { ...previous, saving: true, error: undefined } };
    try {
      const saved = await setWalletCustody(current.token, network, address, custodial);
      if (account?.session?.token !== current.token) return;
      custodyPreferences = { ...custodyPreferences, [key]: { loaded: true, loading: false, saving: false, custodial: saved.custodial } };
    } catch (cause) {
      if (account?.session?.token !== current.token) return;
      custodyPreferences = { ...custodyPreferences, [key]: {
        ...previous, saving: false,
        error: cause instanceof Error ? cause.message : copy("Could not save custody preference.")
      } };
    }
  }
  function startSheetDrag(event: PointerEvent) {
    dragging = true; dragStartY = event.clientY; dragDistance = 0;
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
  }
  function moveSheetDrag(event: PointerEvent) {
    if (!dragging) return;
    dragDistance = Math.max(0, event.clientY - dragStartY);
    dialog?.style.setProperty("--sheet-drag", `${dragDistance}px`);
  }
  function endSheetDrag() {
    if (!dragging) return;
    const shouldClose = dragDistance > 96 || dragDistance > dialog.clientHeight * .24;
    dragging = false;
    if (shouldClose) closeWalletDialog();
    else dialog?.style.removeProperty("--sheet-drag");
  }
  function cancelSheetDrag() {
    dragging = false;
    dialog?.style.removeProperty("--sheet-drag");
  }
  function keydown(event: KeyboardEvent) {
    if (!open || handoff) return;
    if (event.key === "Escape") { event.preventDefault(); event.stopImmediatePropagation(); closeWalletDialog(); return; }
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      const results = [...dialog.querySelectorAll<HTMLButtonElement>(".optionCard:not(:disabled)")];
      const index = results.findIndex(button => button === document.activeElement);
      if (document.activeElement === searchInput && event.key === "ArrowDown" && results.length) {
        event.preventDefault(); results[0].focus();
      } else if (index >= 0) {
        event.preventDefault();
        (event.key === "ArrowUp" ? results[index - 1] ?? searchInput : results[index + 1] ?? results[index]).focus();
      }
      return;
    }
    if (event.key !== "Tab") return;
    const items = [...dialog.querySelectorAll<HTMLElement>('input:not(:disabled), button:not(:disabled), .optionCard[tabindex="0"]')].filter(node => node.tabIndex >= 0 && node.checkVisibility());
    const first = items[0], last = items.at(-1);
    if (event.shiftKey && document.activeElement === first) { event.preventDefault(); last?.focus(); }
    else if (!event.shiftKey && document.activeElement === last) { event.preventDefault(); first?.focus(); }
  }

  function evmNeedsPicker(options: ConnectorOption[]): boolean {
    // Open the connector step whenever an injected wallet competes with the
    // WalletConnect route: more than one choice, or WalletConnect available
    // alongside an installed extension. A single injected wallet with no
    // project id connects directly; a bare WalletConnect-only list too.
    if (options.length > 1) return true;
    return walletConnectEvmAvailable() && options.some(option => option.id !== WALLETCONNECT_EVM_CONNECTOR_ID);
  }
  async function openRequestedConnection(network: string) {
    const family = walletFamily(network);
    if (!family) return;
    if (family !== "evm") {
      await selectChoice(family, network);
      return;
    }
    const options = await evmWalletChoices().catch(() => []);
    if (get(walletConnectionNetwork) === network) openConnectorStep(family, network, options);
  }
  async function selectChoice(family: WalletFamily, network: string) {
    if (working) return;
    if (family === "evm" && !network) {
      connectorStep = null;
      evmStep = { networks: evmNetworkChoices };
      query = "";
      error = "";
      void tick().then(() => searchInput?.focus());
      return;
    }
    connectorStep = null;
    evmStep = null;
    const context = account;
    const wallet = $wallets[family];
    const login = loginChain(network);
    const canSignIn = !!(context && !context.session && login && context.enabled && context.chains.includes(login));
    const canProve = !!(context?.session && (context.proofChains.includes(network) || (login && context.chains.includes(login))));
    if ((family === "solana" || family === "sui" || family === "ton") && !wallet) {
      const options = await extraExecutionWalletChoices(network).catch(() => []);
      if (options.length > 1 || options.some(option => option.id === "walletconnect")) {
        openConnectorStep(family, network, options);
        return;
      }
    }
    if (context && (canSignIn || canProve)) {
      const proof = context.bound.find(value => value.startsWith(`${network}:`))?.slice(network.length + 1).trim();
      if (wallet && proof && sameWalletAddress(family, proof, wallet.address)) {
        if (family === "evm") {
          if (wallet.family === "evm" && wallet.chainId === walletChainId(network)) return;
        } else {
          await disconnect(family, network);
          return;
        }
      }
      if (family === "evm" && !wallet) {
        // The OTC callbacks connect without a connector id, which routes
        // straight through the WalletConnect modal when a project id is
        // configured. Open the wallet picker first so the trader can pick
        // an installed extension instead; the step forwards the choice.
        const options = await evmWalletChoices().catch(() => []);
        if (evmNeedsPicker(options)) {
          openConnectorStep(family, network, options);
          return;
        }
      }
      busy = family; error = "";
      providerHandoff = family === "near" || family === "ton";
      try {
        if (context.session) await context.onVerify(network);
        else if (login) await context.onConnect(login);
      } finally { busy = null; providerHandoff = false; void focusChoice(network); }
      return;
    }
    if (family === "evm" && !wallet) {
      // Several installed extensions share one window.ethereum proxy, so let the
      // trader pick which wallet should answer before opening its prompt.
      const options = await evmWalletChoices().catch(() => []);
      if (evmNeedsPicker(options)) {
        openConnectorStep(family, network, options);
        return;
      }
    }
    if (wallet?.family === "evm") {
      if (wallet.chainId !== walletChainId(network)) await connect(family, network);
      return;
    }
    if (wallet) await disconnect(family, network);
    else await connect(family, network);
  }
  function openConnectorStep(family: WalletFamily, network: string, options: ConnectorOption[]) {
    const label = choices.find(choice => choice.network === network)?.label ?? evmNetworkChoices.find(choice => choice.network === network)?.label ?? network;
    connectorStep = { family, network, label, options };
    evmStep = null;
    query = "";
    error = "";
    void tick().then(() => searchInput?.focus());
  }
  function leaveConnectorStep() {
    connectorStep = null;
    query = "";
    void tick().then(() => searchInput?.focus());
  }
  async function connect(family: WalletFamily, network: string, connectorId?: string) {
    if (busy) return;
    const requested = get(walletConnectionNetwork) === network;
    busy = family;
    error = "";
    if (family === "near" || family === "ton" || connectorId === WALLETCONNECT_EVM_CONNECTOR_ID) {
      providerHandoff = true;
    }
    const hadConnectorStep = Boolean(connectorStep);
    try {
      const context = account;
      const login = loginChain(network);
      if (context && connectorId !== undefined
        && ((context.session && (context.proofChains.includes(network) || (login && context.chains.includes(login))))
          || (!context.session && login && context.enabled && context.chains.includes(login)))) {
        // OTC picker selection: verify/sign-in with the chosen connector so
        // the bare AppKit (WalletConnect) route is never forced.
        if (context.session) await context.onVerify(network, connectorId);
        else if (login) await context.onConnect(login, connectorId);
        else await connectWallet(network, connectorId);
        if (!hadConnectorStep) return;
      } else {
        const target = requested && network === "ethereum" ? walletNetwork(network, otcP2pNetwork()) : network;
        await connectWallet(target, connectorId);
      }
      if (requested && get(walletConnectionNetwork) === network) closeWalletDialog();
    }
    catch (cause) { error = cause instanceof Error ? copy(cause.message) : copy("Wallet connection failed"); }
    finally {
      busy = null;
      providerHandoff = false;
      void focusChoice(network);
    }
    // Drop the step only when the connection succeeded; keep it if it failed so the user can retry.
    if (hadConnectorStep && !error) {
      connectorStep = null;
    }
  }
  async function disconnect(family: WalletFamily, network: string) {
    if (busy) return;
    busy = family;
    error = "";
    try { await disconnectFamily(family); }
    catch (cause) { error = cause instanceof Error ? cause.message : copy("Wallet disconnect failed"); }
    finally { busy = null; void focusChoice(network); }
  }
</script>

<svelte:window on:keydown={keydown} />
<div class="walletMenu">
  <div class="walletControls">
    {#if avatar}
      <button class="avatarButton" type="button" aria-label={copy("Open avatar studio")} title={copy("Open avatar studio")} on:click={openAvatarStudio}>
        <img class="walletAvatar" src={avatar} width="22" height="22" alt="" aria-hidden="true" />
        <span class="avatarDot" class:verified={avatarTarget?.verified} aria-hidden="true"></span>
      </button>
    {/if}
    <button class="walletToggle" type="button" bind:this={toggle} disabled={$venueWalletMenu?.disabled ?? false} aria-label={count ? copy("Wallets ({count})", { count }) : copy("Connect wallet")} aria-haspopup="dialog" aria-expanded={$venueWalletMenu ? undefined : open} aria-controls={$venueWalletMenu ? undefined : "wallet-connections"} use:hotkey={{ keys: "alt+w", allowInInputs: true, global: true, run: () => open ? closeWalletDialog() : toggle?.click() }} on:click={() => { error = ""; query = ""; if ($venueWalletMenu) $venueWalletMenu.onOpen(); else openWalletDialog($otcWalletDialog ? "otc" : "wallets"); }}>
      <img class="walletIcon" src="/icons/ui/wallet-connect.svg" width="18" height="18" alt="" aria-hidden="true" />
      <span>{count ? copy("Wallets ({count})", { count }) : copy("Connect wallet")}</span>
    </button>
  </div>
</div>
{#if avatarStudioOpen && avatarTarget}
  <AvatarStudio
    identity={avatarTarget.identity}
    initialAvatar={avatarTarget.avatar}
    token={avatarTarget.token}
    onClose={closeAvatarStudio}
    onSaved={handleAvatarSaved}
  />
{/if}
{#if open}
  <div class="walletBackdrop" class:handoff aria-hidden={handoff ? "true" : undefined} use:portal transition:fade={{ duration: motionDuration }} role="presentation" on:mousedown={(event) => { if (event.target === event.currentTarget) closeWalletDialog(); }}>
    <div class="walletConnections" class:dragging id="wallet-connections" bind:this={dialog} role="dialog" aria-modal="true" aria-label={copy(connectorStep ? "Connector selection" : "Wallet connections")} transition:fly={{ y: 8, duration: motionDuration }}>
      <button type="button" class="sheetHandle" tabindex="-1" aria-label={copy("Close wallet dialog")} on:pointerdown={startSheetDrag} on:pointermove={moveSheetDrag} on:pointerup={endSheetDrag} on:pointercancel={cancelSheetDrag} on:click={(event) => { if (event.detail === 0 || dragDistance === 0) closeWalletDialog(); }}><span aria-hidden="true"></span></button>
      <div class="walletHeading">
        {#if connectorStep}
          <button class="backButton" type="button" disabled={working} aria-label={copy("Back to networks")} on:click={leaveConnectorStep}><svg width="18" height="18" viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="M15 5l-7 7 7 7" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" /></svg></button>
        {:else if evmStep}
          <button class="backButton" type="button" disabled={working} aria-label={copy("Back to networks")} on:click={() => { evmStep = null; query = ""; void tick().then(() => searchInput?.focus()); }}><svg width="18" height="18" viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="M15 5l-7 7 7 7" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" /></svg></button>
        {/if}
        <label class="walletSearch"><svg width="18" height="18" viewBox="0 0 24 24" fill="none" aria-hidden="true"><circle cx="11" cy="11" r="7" stroke="currentColor" stroke-width="1.7" /><path d="m20 20-4-4" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" /></svg><input type="search" bind:this={searchInput} bind:value={query} disabled={working} placeholder={connectorStep ? copy("Search wallets") : copy("Search networks or currencies")} aria-label={copy("Search wallets")} aria-controls="wallet-search-results" autocomplete="off" spellcheck="false" on:input={() => error = ""} /></label>
        {#if query}<button class="clearSearch" type="button" disabled={working} aria-label={copy("Clear wallet search")} on:click={clearSearch}>×</button>{/if}
        <button class="closeButton" type="button" aria-label={copy("Close wallet dialog")} on:click={() => closeWalletDialog()}><kbd>esc</kbd><svg width="17" height="17" viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="m7 7 10 10m0-10L7 17" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" /></svg></button>
      </div>
      <div class="resultPanel">
        <div class="walletList" id="wallet-search-results">
          <section class="section">
            {#if connectorStep}
              {@const step = connectorStep}
              <h3 class="stepTitle">{copy("Choose a wallet for {network}", { network: step.label })}</h3>
              {#each connectorResults as option (option.id)}
                <PickerOptionCard
                  role="button"
                  name={option.name}
                  iconUrl={option.icon}
                  initials={option.name.slice(0, 2).toUpperCase()}
                  disabled={working}
                  ariaLabel={copy("Connect with {wallet}", { wallet: option.name })}
                  onSelect={() => connect(step.family, step.network, option.id)}
                />
              {/each}
              {#if !connectorResults.length}<div class="emptySearch" role="status"><strong>{copy("No wallets found")}</strong><span>{copy("Try a different search.")}</span></div>{/if}
            {:else if evmStep}
              <h3 class="stepTitle">{copy("Choose an EVM network")}</h3>
              {#each evmNetworkResults as choice (choice.network)}
                {@const wallet = $wallets[choice.family]}
                {@const activeEvmNetwork = wallet?.family === "evm" && wallet.chainId === walletChainId(choice.network)}
                {@const action = busy === choice.family ? copy("Connecting…") : wallet && choice.family === "evm" ? activeEvmNetwork ? copy("Connected") : copy("Switch network") : copy("Connect")}
                {@const address = wallet?.address}
                <div class="walletChoice" data-family={choice.family} data-network={choice.network} aria-busy={busy === choice.family}>
                  <PickerOptionCard
                    role="button"
                    name={choice.label}
                    iconUrl={choice.icon}
                    initials={choice.label.slice(0, 2).toUpperCase()}
                    selected={!!wallet}
                    category={action}
                    meta={address && address.length > 20 ? `${address.slice(0, 7)}…${address.slice(-6)}` : address}
                    metaTitle={address}
                    disabled={working}
                    ariaLabel={wallet && choice.family === "evm" ? activeEvmNetwork ? copy("Connected") : copy("Switch wallet to {network}", { network: choice.label }) : copy("Connect {network} wallet", { network: choice.label })}
                    onSelect={() => selectChoice(choice.family, choice.network)}
                  />
                </div>
              {/each}
              {#if !evmNetworkResults.length}<div class="emptySearch" role="status"><strong>{copy("No wallets found")}</strong><span>{copy("Try a different search.")}</span></div>{/if}
            {:else}
            {#each visibleChoices as choice (choice.network)}
              {@const wallet = $wallets[choice.family]}
              {@const login = loginChain(choice.network)}
              {@const otcChain = account && (account.proofChains.includes(choice.network) || (login && account.chains.includes(login))) ? choice.network : null}
              {@const proof = otcChain ? account?.bound.find(value => value.startsWith(`${otcChain}:`))?.slice(otcChain.length + 1).trim() : undefined}
              {@const canVerify = !!(account && (account.session
                ? account.proofChains.includes(choice.network) || (!!login && account.chains.includes(login))
                : !!login && account.enabled && account.chains.includes(login)))}
              {@const verified = !!(wallet && proof && sameWalletAddress(choice.family, proof, wallet.address))}
              {@const selected = !!wallet}
                      {@const activeEvmNetwork = wallet?.family === "evm" && wallet.chainId === walletChainId(choice.network)}
              {@const disconnectable = !!wallet && (choice.family === "evm" ? activeEvmNetwork : (!otcChain || verified || !canVerify))}
              {@const verificationAction = !!(canVerify && account?.session && (!proof || (wallet && !verified)))}
              {@const action = busy === choice.family ? copy("Connecting…") : !choice.network ? copy("Select network") : verificationAction ? copy("Verify") : wallet && choice.family === "evm" ? activeEvmNetwork ? copy("Connected") : copy("Switch network") : disconnectable && selected ? copy("Disconnect") : copy("Connect")}
              {@const address = wallet?.address}
              {@const preference = address ? custodyPreferences[custodyKey(choice.network, address)] : undefined}
              <div class="walletChoice" data-family={choice.family} data-network={choice.network} aria-busy={busy === choice.family}>
                {#snippet disconnectAction()}
                  {#if disconnectable}
                    <button type="button" class="cardAction" disabled={working} aria-label={copy("Disconnect {network} wallet", { network: choice.label })} on:click|stopPropagation={() => disconnect(choice.family, choice.network)}>
                      <svg width="18" height="18" viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="M8.9 7.56c.31-3.6 2.16-5.07 6.21-5.07h.13c4.47 0 6.26 1.79 6.26 6.26v6.52c0 4.47-1.79 6.26-6.26 6.26h-.13c-4.02 0-5.87-1.45-6.2-5" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" /><path d="M15 12H3.62" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" /><path d="m5.85 8.65-3.35 3.35 3.35 3.35" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" /></svg>
                    </button>
                  {/if}
                {/snippet}
                <PickerOptionCard
                  role="button"
                  name={choice.label}
                  iconUrl={choice.icon}
                  initials={choice.label.slice(0, 2).toUpperCase()}
                  selected={selected}
                  category={action}
                  meta={address && address.length > 20 ? `${address.slice(0, 7)}…${address.slice(-6)}` : address}
                  metaTitle={address}
                  disabled={working}
                  ariaLabel={!choice.network ? copy("Select EVM network") : verificationAction ? copy("Verify {network} wallet", { network: choice.label }) : wallet && choice.family === "evm" ? activeEvmNetwork ? copy("Connected") : copy("Switch wallet to {network}", { network: choice.label }) : disconnectable && selected ? copy("Disconnect {network} wallet", { network: choice.label }) : busy === choice.family ? copy("Connecting…") : copy("Connect {network} wallet", { network: choice.label })}
                  trailing={disconnectAction}
                  onSelect={() => selectChoice(choice.family, choice.network)}
                />
                {#if proof && (!wallet || verified)}<div class="connectionState"><span>{copy("Verified")}</span></div>{/if}
                {#if account?.session && canVerify && account.custodyChains.includes(choice.network) && wallet && verified}
                  {#if preference?.loaded}
                    <label class="custodyPreference">
                      <input
                        type="checkbox"
                        checked={preference.custodial}
                        disabled={preference.saving || working}
                        aria-label={copy("Use temporary payout wallet for {network}", { network: choice.label })}
                        on:change={(event) => updateCustody(choice.network, wallet.address, event.currentTarget.checked)}
                      />
                      <span>
                        <strong>{copy("Use temporary payout wallet")}</strong>
                        <small>{copy("This may delay delivery because funds pass through a temporary wallet.")}</small>
                      </span>
                    </label>
                  {:else if preference?.error}
                    <p class="custodyError" role="alert">{copy("Could not load custody preference.")} {preference.error} <button type="button" disabled={working} on:click={() => account?.session && loadCustody(account.session.token, choice.network, wallet.address, true)}>{copy("Retry")}</button></p>
                  {:else if preference?.loading || !preference}
                    <p class="custodyStatus" role="status">{copy("Loading custody preference…")}</p>
                  {/if}
                  {#if preference?.error && preference.loaded}
                    <p class="custodyError" role="alert">{copy("Could not save custody preference.")} {preference.error}</p>
                  {/if}
                {/if}
                {#if account && login && !canVerify}<p class="verificationStatus">{copy("OTC verification is unavailable for this network.")}</p>{/if}
              </div>
            {/each}
            {#if !visibleChoices.length}<div class="emptySearch" role="status"><strong>{copy("No wallets found")}</strong><span>{copy("Try a different search.")}</span></div>{/if}
            {/if}
          </section>
          {#if mobile && !$wallets.evm && !evmStep && (!connectorStep || ($walletConnectionNetwork && connectorStep.family === "evm"))}
            <section class="mobileWallets" aria-label={copy("Mobile wallet apps")}>
              <h3>{copy("Open Pay3Flow in a wallet app")}</h3>
              <p>{copy("Choose your wallet app. Pay3Flow will reopen inside its browser, where the wallet can connect directly.")}</p>
              <div class="mobileWalletLinks">
                {#each appLinks as link (link.name)}
                  <a href={link.href} aria-label={copy("Open in {wallet}", { wallet: link.name })}>{link.name}</a>
                {/each}
              </div>
            </section>
          {/if}
          {#if error || account?.error}<p role="alert">{error || account?.error}</p>{/if}
          {#if account?.progress}<p class="walletStatus" role="status">{copy(account.progress)}</p>{/if}
          <!-- Hidden: individual wallet cards already expose disconnect; <button class="accountAction" type="button" disabled={account.disconnectDisabled || !!account.progress || Boolean(busy)} on:click={account.onDisconnect}>{copy("Disconnect")}</button> -->
          {#if account?.requestingQuote}
            {#if account.quoteStatus}<p class="walletStatus" id="otc-quote-status" data-testid="otc-quote-status">{account.quoteStatus}</p>{/if}
            <button class="quoteAction" type="button" disabled={working || !account.quoteReady} aria-describedby={account.quoteStatus ? "otc-quote-status" : undefined} on:click={account.onRequest}>{copy("Request exact quote")}</button>
          {/if}
        </div>
      </div>
    </div>
  </div>
{/if}

<style>
  .walletMenu { position: relative; }
  .walletControls { display: flex; min-height: 36px; align-items: stretch; overflow: hidden; border: 1px solid var(--color-border); border-radius: 9px; background: var(--color-panel); }
  .walletControls > button { border: 0; border-radius: 0; background: transparent; }
  .walletControls > button:hover { background: var(--color-accent-soft); }
  .avatarButton { position: relative; display: grid; width: 38px; min-height: 36px; flex: 0 0 38px; place-items: center; padding: 0; border-right: 1px solid var(--color-border) !important; cursor: pointer; }
  .walletAvatar { width: 22px; height: 22px; border-radius: 7px; object-fit: cover; }
  .avatarDot { position: absolute; right: 7px; bottom: 7px; width: 6px; height: 6px; border: 1px solid var(--color-panel); border-radius: 50%; background: var(--color-text-faint); }
  .avatarDot.verified { background: var(--color-good); }
  .connectionState { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 12px; padding: 0 12px 8px; color: var(--color-text-soft); font-size: 12px; }
  .custodyPreference { display: flex; align-items: flex-start; gap: 9px; margin: 0 8px 10px; padding: 10px; border: 1px solid var(--color-border); border-radius: 9px; background: var(--color-panel-soft); cursor: pointer; }
  .custodyPreference input { width: 16px; height: 16px; flex: 0 0 auto; margin: 2px 0 0; accent-color: var(--color-accent); }
  .custodyPreference span { display: grid; gap: 3px; }
  .custodyPreference strong { font-size: 12px; font-weight: 650; }
  .custodyPreference small { color: var(--color-text-soft); font-size: 11px; line-height: 1.45; }
  .custodyStatus, .custodyError { margin: 0; padding: 0 12px 8px; font-size: 11px; line-height: 1.5; }
  .custodyStatus { color: var(--color-text-soft); }
  .custodyError { color: var(--color-danger); }
  .custodyError button { min-height: 28px; margin-left: 5px; padding: 0 8px; font-size: 11px; }
  .cardAction { display: grid; width: 30px; height: 30px; flex: 0 0 auto; place-items: center; border: 1px solid var(--color-border); border-radius: 7px; background: var(--color-paper); color: var(--color-text-soft); transition: color .13s ease, border-color .13s ease; }
  .cardAction:hover:not(:disabled) { border-color: var(--color-border-strong); color: var(--color-text); }
  .cardAction:disabled { opacity: .5; cursor: not-allowed; }
  .verificationStatus { margin: 0; padding: 0 12px 8px; color: var(--color-text-soft); font-size: 12px; line-height: 1.5; }
  button { min-height: 36px; border: 1px solid var(--color-border); border-radius: 9px; background: var(--color-panel); color: var(--color-text); font: inherit; cursor: pointer; transition: background .16s ease; }
  button:hover { background: var(--color-accent-soft); }
  button:disabled { opacity: .6; cursor: not-allowed; }
  .walletToggle { display: flex; align-items: center; gap: 7px; padding: 0 10px; white-space: nowrap; font-size: 12px; font-weight: 750; }
  .walletToggle .walletIcon { width: 18px; height: 18px; flex: 0 0 auto; object-fit: contain; filter: brightness(0); }
  :global(html[data-theme="dark"]) .walletToggle .walletIcon { filter: brightness(0) invert(1); }
  .walletBackdrop { position: fixed; inset: 0; z-index: 2000; display: grid; place-items: center; padding: 24px; background: #11172255; backdrop-filter: blur(5px); touch-action: none; }
  .walletBackdrop.handoff { visibility: hidden; pointer-events: none; }
  .walletConnections { display: flex; flex-direction: column; width: min(100%, 480px); max-height: min(620px, 88dvh); overflow: hidden; border: 1px solid var(--color-border); border-radius: 12px; background: var(--color-paper); color: var(--color-text); box-shadow: 0 24px 90px #11172224, 0 3px 12px #11172212; touch-action: auto; }
  .walletHeading { display: flex; align-items: center; gap: 6px; flex: 0 0 auto; min-height: 58px; padding: 6px 10px 6px 16px; border-bottom: 1px solid var(--color-border); }
  .walletSearch { display: flex; align-items: center; gap: 10px; min-width: 0; flex: 1; min-height: 44px; color: var(--color-text-faint); }
  .walletSearch svg { flex: 0 0 auto; }
  .walletSearch input { width: 100%; min-width: 0; border: 0; padding: 0; outline: 0; background: transparent; color: var(--color-text); font: inherit; font-size: 14px; font-weight: 450; }
  .walletSearch input::placeholder { color: var(--color-text-faint); opacity: 1; }
  .walletSearch input::-webkit-search-cancel-button { display: none; }
  .clearSearch { display: grid; place-items: center; flex: 0 0 32px; padding: 0; border: 0; border-radius: 6px; background: transparent; color: var(--color-text-faint); font-size: 22px; }
  .backButton { display: grid; place-items: center; flex: 0 0 40px; min-height: 44px; padding: 0; border: 0; border-radius: 6px; background: transparent; color: var(--color-text-soft); }
  .backButton:hover { background: var(--color-panel-soft); }
  .titleBar { display: flex; align-items: center; gap: 8px; justify-content: space-between; padding: 10px 16px 2px; }
  h2 { min-width: 0; overflow-wrap: anywhere; margin: 0; font-size: 11px; font-weight: 500; color: var(--color-text-soft); }
  .closeButton { display: grid; place-items: center; flex: 0 0 44px; min-height: 44px; padding: 0; border: 0; border-radius: 6px; background: transparent; color: var(--color-text-faint); }
  .clearSearch:hover, .closeButton:hover { background: var(--color-panel-soft); }
  .closeButton svg { display: none; }
  kbd { font: 10px var(--font-mono); border: 1px solid var(--color-border); padding: 3px 5px; border-radius: 4px; color: var(--color-text-faint); }
  .resultPanel { display: flex; flex-direction: column; min-height: 0; overflow: hidden; flex: 1; }
  .walletList { min-height: 0; max-height: min(480px, calc(88dvh - 106px)); overflow-y: auto; overscroll-behavior: contain; padding: 4px 8px 12px; scrollbar-gutter: stable; }
  .section { padding: 0 0 8px; }
  .stepTitle { margin: 0; padding: 8px 12px 4px; color: var(--color-text-soft); font-size: 12px; font-weight: 600; }
  .mobileWallets { margin: 8px; padding: 12px; border: 1px solid var(--color-border); border-radius: 10px; background: var(--color-panel-soft); }
  .mobileWallets h3 { margin: 0 0 5px; font-size: 13px; }
  .mobileWallets p { padding: 0; color: var(--color-text-soft); }
  .mobileWalletLinks { display: flex; flex-wrap: wrap; gap: 8px; margin-top: 10px; }
  .mobileWalletLinks a { display: inline-flex; min-height: 40px; align-items: center; padding: 0 12px; border: 1px solid var(--color-border); border-radius: 8px; color: var(--color-text); font-size: 12px; font-weight: 650; text-decoration: none; }
  .mobileWalletLinks a:hover { background: var(--color-accent-soft); }
  .emptySearch { display: grid; gap: 6px; padding: 28px 12px; color: var(--color-text-soft); text-align: center; font-size: 12px; }
  .emptySearch strong { font-size: 13px; font-weight: 600; }
  .emptySearch span { color: var(--color-text-faint); }
  p { margin: 0; padding: 8px; color: var(--color-danger); font-size: 12px; line-height: 1.5; overflow-wrap: anywhere; }
  .walletStatus { color: var(--color-text-soft); }
  .accountAction, .quoteAction { display: block; width: calc(100% - 16px); margin: 8px; min-height: 44px; font: inherit; font-size: 12px; }
  .quoteAction { background: var(--color-accent); color: #152016; }
  .sheetHandle { display: none; }
  @media (max-width: 640px), (pointer: coarse) { button { min-height: 44px; } }
  @media (max-width: 640px) {
    .walletControls { min-height: 44px; }
    .walletToggle span { display: none; }
    .walletToggle { width: auto; min-width: 44px; justify-content: center; padding: 0 8px; }
    .avatarButton { width: 44px; flex-basis: 44px; }
    .walletAvatar { width: 24px; height: 24px; }
    .avatarDot { right: 9px; bottom: 9px; }
  }
  @media (max-width: 700px) {
    .walletBackdrop { align-items: end; padding: 0; }
    .walletConnections { width: 100%; max-height: 86dvh; border-radius: 16px 16px 0 0; transform: translateY(var(--sheet-drag, 0)); transition: transform .24s ease; padding-bottom: env(safe-area-inset-bottom); }
    .walletConnections.dragging { transition: none; }
    .sheetHandle { display: flex; min-height: 30px; align-items: center; justify-content: center; width: 100%; padding: 0; border: 0; border-radius: 0; background: transparent; color: var(--color-text-faint); }
    .sheetHandle span { width: 36px; height: 4px; background: currentColor; border-radius: 99px; }
    .walletHeading { min-height: 56px; padding-left: 14px; }
    .walletSearch input { font-size: 16px; }
    .walletList { max-height: calc(86dvh - 135px); padding-bottom: 18px; }
    .closeButton kbd { display: none; }
    .closeButton svg { display: block; }
  }
  @media (prefers-reduced-motion: reduce) { button, .walletConnections { transition: none; } }
</style>
