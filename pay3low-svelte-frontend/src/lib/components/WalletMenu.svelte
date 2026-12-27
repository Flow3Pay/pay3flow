<script lang="ts">
  import "@near-wallet-selector/modal-ui/styles.css";
  import { env } from "$env/dynamic/public";
  import { qrWalletConnector, type WalletConnector, type WalletPairing } from "$lib/wallet-connector-choice";
  import { onMount, tick } from "svelte";
  import { get } from "svelte/store";
  import { fade, fly } from "svelte/transition";
  import { lockPageScroll } from "$lib/page-scroll-lock";
  import { locale, t } from "$lib/i18n";
  import { assetIcon } from "$lib/icons";
  import { sameWalletAddress } from "$lib/wallet-amount";
  import { wallets, connectWallet, disconnectFamily, restoreWallets } from "$lib/wallet-session";
  import { watchSessionWallets } from "$lib/otc/session";
  import { avatarRevision, resolveAvatarTarget, type AvatarTarget } from "$lib/avatar-profile";
  import { getAnonymousUserId } from "$lib/anonymous-user";
  import { chainIdForNetwork, evmWalletChoices, extraExecutionWalletChoices, preferredWalletConnector, usesAppKitEvm, WALLETCONNECT_EVM_CONNECTOR_ID, walletFamily, type WalletFamily } from "$lib/wallet-execution";
  import { request, getWalletCustody, otcEvmNetwork, otcP2pNetwork, setWalletCustody, walletNetwork, type WalletCustodyPreference } from "$lib/otc/service";
  import { mobileWalletLinks, pairingWalletLinks } from "$lib/mobile-wallet-links";
  import { qrAddresses, walletDialogMode, otcWalletDialog, walletConnectionNetwork, walletConnectionRequest, completeWalletConnection, venueWalletMenu, openWalletDialog, closeWalletDialog } from "$lib/wallet-dialog";
  import AddressQr from "./AddressQr.svelte";
  import PhoneQr from "./PhoneQr.svelte";
  import { networkLabel } from "$lib/otc/network";
  import PickerOptionCard from "./PickerOptionCard.svelte";
  import AvatarStudio from "./AvatarStudio.svelte";
  import { displayWalletAddress } from "$lib/wallet-address";
  import WalletAml from "./WalletAml.svelte";
  import { amlBand } from "$lib/otc/aml";
  import Toggle from "./Toggle.svelte";
  import WalletButton from "./WalletButton.svelte";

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
  $: if (open && $walletConnectionNetwork) {
    const family = walletFamily($walletConnectionNetwork);
    if (family) void selectChoice(family, $walletConnectionNetwork);
  }
  $: if ($walletDialogMode === "connect" && $walletConnectionRequest?.networks.length === 1) {
    const network = $walletConnectionRequest.networks[0];
    const family = walletFamily(network);
    if (family) void selectChoice(family, network);
  }
  let payoutNetwork = "";
  function savePayout(address: string) {
    if (!open || !payoutNetwork) return;
    void request("/wallet/aml", "", { network: payoutNetwork, address }).catch(() => {});
    $qrAddresses[payoutNetwork] = address;
    closeWalletDialog();
  }
  let query = "";
  $: if (!open) { cancelPairing(); payoutNetwork = ""; query = ""; error = ""; connectorStep = null; evmStep = null; }
  let searchInput: HTMLInputElement;
  let busy: WalletFamily | null = null;
  let error = "";
  let dialog: HTMLDivElement;
  let providerHandoff = false;
  let anonymousUserId = "";
  let avatarTarget: AvatarTarget | null = null;
  let avatarStudioOpen = false;
  let mobile = false;
  let pairing: WalletPairing | null = null;
  let pairingUri = "";
  type ConnectorOption = { id: string; name: string; icon?: string; protocol?: string };
  type ConnectorStep = { family: WalletFamily; network: string; label: string; options: ConnectorOption[]; allowPayout: boolean; previousQuery: string };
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
    for (const choice of [...choices, ...evmNetworkChoices]) {
      if (!current.proofChains.includes(choice.network) || !current.custodyChains.includes(choice.network)) continue;
      const connected = $wallets[choice.family];
      const proven = provenAddress(current, choice.network);
      if (connected && proven && sameWalletAddress(choice.family, proven, connected.address)) {
        void loadCustody(token, choice.network, proven);
      }
    }
  }
  $: handoff = providerHandoff;
  $: working = Boolean(busy || account?.busy);
  let motionDuration = 160;
  let dragging = false;
  let dragStartY = 0;
  let dragDistance = 0;
  $: count = $venueWalletMenu?.count ?? Object.keys($wallets).length;
  $: { $avatarRevision; $wallets; avatarTarget = resolveAvatarTarget(anonymousUserId); }
  $: avatar = avatarTarget?.avatar ?? "";
  $: terms = query.normalize("NFKC").toLowerCase().trim().split(/\s+/).filter(Boolean);
  $: requestedChoices = $walletConnectionRequest
    ? [...choices, ...evmNetworkChoices].filter(choice => $walletConnectionRequest?.networks.includes(choice.network))
    : choices;
  $: visibleChoices = requestedChoices.filter(choice => {
    const text = `${choice.label} ${choice.network} ${choice.family} ${choice.keywords} ${$wallets[choice.family]?.address ?? ''}`.toLowerCase();
    return terms.every(term => text.includes(term));
  });
  $: activeEvmChoice = evmNetworkChoices.find(choice => $wallets.evm?.family === "evm" && $wallets.evm.chainId === walletChainId(choice.network));
  $: connectorResults = connectorStep
    ? connectorStep.options.filter(option => {
        const text = `${option.name} ${option.id} ${option.protocol ?? ""}`.toLowerCase();
        return terms.every(term => text.includes(term));
      })
    : [];
  $: appLinks = mobile && open && !payoutNetwork && !pairing && (!evmStep || connectorStep)
    && (connectorStep || (!$wallets.evm && (!$walletConnectionRequest || $walletConnectionRequest.networks.some(network => walletFamily(network) === "evm"))))
    ? mobileWalletLinks(window.location.href, connectorStep?.family).filter(link =>
        terms.every(term => link.name.toLowerCase().includes(term)))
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
    const refreshAvatar = () => { avatarTarget = resolveAvatarTarget(anonymousUserId); };
    const refreshStoredAvatar = (event: StorageEvent) => {
      if (!event.key || event.key.startsWith("pay3flow.avatar.history.v1:") || event.key === "pay3flow.otc.session.v1") refreshAvatar();
    };
    window.addEventListener("pay3flow:otc-session", refreshAvatar);
    window.addEventListener("storage", refreshStoredAvatar);
    mobile = /Android|iPhone|iPad|iPod/i.test(navigator.userAgent)
      || (matchMedia("(max-width: 980px)").matches && navigator.maxTouchPoints > 0);
    void restoreWallets();
    const stopSessionWatch = watchSessionWallets();
    const resetWalletDialog = () => {
      if (get(walletDialogMode) === null) return;
      busy = null; providerHandoff = false;
      closeWalletDialog();
    };
    const resetOnReturn = () => {
      if (document.visibilityState === "visible" && !providerHandoff && !busy) resetWalletDialog();
    };
    window.addEventListener("pagehide", resetWalletDialog);
    document.addEventListener("visibilitychange", resetOnReturn);
    const media = matchMedia("(prefers-reduced-motion: reduce)");
    const updateMotion = () => motionDuration = media.matches ? 0 : 160;
    updateMotion(); media.addEventListener("change", updateMotion);
    return () => {
      cancelPairing();
      media.removeEventListener("change", updateMotion);
      window.removeEventListener("pagehide", resetWalletDialog);
      document.removeEventListener("visibilitychange", resetOnReturn);
      stopSessionWatch();
      window.removeEventListener("pay3flow:otc-session", refreshAvatar);
      window.removeEventListener("storage", refreshStoredAvatar);
      if (get(walletConnectionRequest)) closeWalletDialog();
    };
  });

  function openAvatarStudio() {
    if (!avatarTarget?.avatar) return;
    avatarStudioOpen = true;
  }

  function closeAvatarStudio() {
    avatarStudioOpen = false;
    avatarTarget = resolveAvatarTarget(anonymousUserId);
  }

  function handleAvatarSaved() {
    avatarTarget = resolveAvatarTarget(anonymousUserId);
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
    if (!open) return;
    const target = !evmStep && evmNetworkChoices.some(choice => choice.network === network) && !$walletConnectionRequest ? "" : network;
    (dialog.querySelector<HTMLElement>(`[data-network="${target}"] .optionCard[tabindex="0"], [data-network="${target}"] .cardAction`) ?? searchInput)?.focus();
  }
  function clearSearch() { query = ""; searchInput?.focus(); }
  function walletChainId(network: string) {
    return account && network === "ethereum" ? otcEvmNetwork().chainId : chainIdForNetwork(network);
  }
  function walletKey(network: string, address: string) { return JSON.stringify([network, address]); }
  let amlScores: Record<string, number> = {};
  const evmNetwork = (chainId: number) => evmNetworkChoices.find(choice => chainIdForNetwork(choice.network) === chainId)?.network;

  // Connections, restored sessions and provider account changes all update this
  // store, including while the picker is closed. Never await AML in connect().
  onMount(() => {
    const watching = new Map<string, () => void>();
    const unsubscribe = wallets.subscribe(current => {
      const active = new Set<string>();
      for (const wallet of Object.values(current)) {
        if (!wallet?.address) continue;
        const network = wallet.family === "evm" ? evmNetwork(wallet.chainId) : wallet.family;
        if (!network) continue;
        const { address } = wallet;
        const key = walletKey(network, address);
        active.add(key);
        if (watching.has(key) || amlScores[key]) continue;
        let timer: ReturnType<typeof setTimeout>;
        let delay = 2000;
        let stopped = false;
        watching.set(key, () => { stopped = true; clearTimeout(timer); });
        const poll = async () => {
          const result = await request<{ aml_score: number }>("/wallet/aml", "", { network, address }).catch(() => null);
          if (stopped) return;
          if (result && amlBand(result.aml_score)) {
            amlScores[key] = result.aml_score;
            watching.delete(key);
            return;
          }
          timer = setTimeout(poll, delay);
          delay = Math.min(30000, delay * 2);
        };
        void poll();
      }
      for (const [key, stop] of watching) {
        if (!active.has(key)) { stop(); watching.delete(key); }
      }
    });
    return () => {
      unsubscribe();
      for (const stop of watching.values()) stop();
    };
  });

  async function loadCustody(token: string, network: string, address: string, retry = false) {
    const key = walletKey(network, address);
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
    const key = walletKey(network, address);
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
    if (event.key === "Escape") {
      event.preventDefault(); event.stopImmediatePropagation();
      if (pairing) cancelPairing();
      else if (payoutNetwork) leavePayout();
      else if (connectorStep && !working) leaveConnectorStep();
      else closeWalletDialog();
      return;
    }
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      const results = [...dialog.querySelectorAll<HTMLElement>('.optionCard[tabindex="0"]:not([aria-disabled=true])')];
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
    const items = [...dialog.querySelectorAll<HTMLElement>('a[href], input:not(:disabled), textarea:not(:disabled), button:not(:disabled), .optionCard[tabindex="0"]')].filter(node => node.tabIndex >= 0 && node.checkVisibility());
    const first = items[0], last = items.at(-1);
    if (event.shiftKey && document.activeElement === first) { event.preventDefault(); last?.focus(); }
    else if (!event.shiftKey && document.activeElement === last) { event.preventDefault(); first?.focus(); }
  }

  function provenAddress(context: typeof account, network: string) {
    return context?.bound.find(value => value.startsWith(`${network}:`))?.slice(network.length + 1).trim();
  }

  function canVerifyWallet(context: typeof account, network: string) {
    if (!context) return false;
    const canSignIn = context.chains.includes(network);
    return context.session ? context.proofChains.includes(network) || canSignIn : context.enabled && canSignIn;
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
    const request = get(walletConnectionRequest);
    const requestedNetwork = get(walletConnectionNetwork);
    const mode = get(walletDialogMode);
    const wallet = $wallets[family];
    const proof = provenAddress(requestedNetwork ? get(otcWalletDialog) : account, network);
    const fresh = !request && !requestedNetwork && !wallet?.address && !!account;
    const allowPayout = fresh && !!account?.qrNetworks?.includes(network);
    const reconnect = !allowPayout && !request && (wallet || proof || requestedNetwork);
    const hasApps = mobile && mobileWalletLinks(window.location.href, family).length > 0;
    let options: ConnectorOption[] = [];
    busy = family;
    error = "";
    try {
      if (family === "evm") {
        options = await evmWalletChoices();
        if (!options.length && !allowPayout && !hasApps) throw new Error(copy("No injected EVM wallet was found in this browser"));
      } else if (family === "solana" || family === "sui" || family === "ton") {
        options = await extraExecutionWalletChoices(network);
      } else if (hasApps && family === "tron") {
        const { tronProvider } = await import("$lib/tron-wallet");
        if (await tronProvider().catch(() => null)) options.push({ id: "", name: "TronLink" });
      } else if (hasApps && family === "aptos" && ("aptos" in window || "trustwallet" in window)) {
        options.push({ id: "", name: "Aptos" });
      } else if (hasApps && family === "everscale" && ("__ever" in window || "__hasEverscaleProvider" in window)) {
        options.push({ id: "", name: "EVER Wallet" });
      }
    } catch (cause) {
      if (get(walletDialogMode) === mode) error = cause instanceof Error ? copy(cause.message) : copy("Wallet connection failed");
      return;
    } finally { busy = null; }
    if (get(walletDialogMode) !== mode || get(walletConnectionRequest) !== request || get(walletConnectionNetwork) !== requestedNetwork) return;
    // A known wallet can handle a reconnect directly. A fresh request or a
    // missing provider still needs an explicit choice between connectors.
    const preferred = reconnect && preferredWalletConnector(family);
    if (preferred && options.some(option => option.id === preferred)) {
      await connect(family, network, preferred);
      return;
    }
    const qr = !wallet?.address && qrWalletConnector(family, options, env.PUBLIC_TONCONNECT_MANIFEST_URL);
    if ((allowPayout || qr) && (family === "near" || (family === "everscale" && !hasApps))) {
      options = [{ id: "", name: family === "near" ? "NEAR Wallet Selector" : "EVER Wallet", icon: choices.find(c => c.family === family)?.icon }];
    }
    if (qr) {
      if (mobile) options.unshift({ id: qr.id, name: copy("Mobile wallet apps"), protocol: qr.name, icon: choices.find(c => c.family === family)?.icon });
      options.push({ id: qr.id, name: copy("QR code"), icon: "/icons/wallets/qr.svg", protocol: qr.name });
    }
    if ((hasApps && !options.length) || allowPayout || options.length > 1 || (!proof && (options[0]?.id === "walletconnect" || (requestedNetwork && family === "evm")))) {
      const label = [...choices, ...evmNetworkChoices].find(choice => choice.network === network)?.label ?? network;
      connectorStep = { family, network, label, options, allowPayout, previousQuery: query };
      query = "";
      await tick();
      focusConnector();
      return;
    }
    await connect(family, network, options[0]?.id);
  }

  function focusConnector() {
    dialog?.querySelector<HTMLElement>(".connector-options .optionCard, .sharePayout, .mobileWallets a[href]")?.focus();
  }

  function cancelPairing() {
    pairing?.controller.abort();
    pairing = null;
    pairingUri = "";
  }

  async function selectConnector(step: ConnectorStep, option: ConnectorOption) {
    if (!option.protocol) return connect(step.family, step.network, option.id || undefined);
    if (working) return;
    try {
      if (localStorage.getItem("pay3flow.debug.wallet") === "1") {
        console.debug("Wallet QR pairing", { network: step.network, connector: option.id });
      }
    } catch { /* Storage is optional. */ }
    const attempt: WalletPairing = {
      id: option.id,
      controller: new AbortController(),
      show(uri) {
        if (pairing === attempt && !attempt.controller.signal.aborted) pairingUri = uri;
      },
      approved() {
        if (pairing === attempt) { pairing = null; pairingUri = ""; }
      },
    };
    pairing = attempt;
    void tick().then(() => dialog?.querySelector<HTMLElement>(".backButton")?.focus());
    try { await connect(step.family, step.network, attempt); }
    finally { if (pairing === attempt) cancelPairing(); }
  }

  function showPayout(network: string) {
    payoutNetwork = network;
    error = "";
    void tick().then(() => dialog?.querySelector<HTMLElement>(".backButton")?.focus());
  }

  function leavePayout() {
    payoutNetwork = "";
    void tick().then(() => dialog?.querySelector<HTMLElement>(".sharePayout")?.focus());
  }

  function leaveConnectorStep() {
    const step = connectorStep;
    connectorStep = null;
    query = step?.previousQuery ?? "";
    if (step) void focusChoice(step.network);
  }

  async function connect(family: WalletFamily, network: string, connectorId?: WalletConnector) {
    if (busy) return;
    const request = get(walletConnectionRequest);
    const requested = get(walletConnectionNetwork) === network;
    const context = account;
    busy = family;
    error = "";
    providerHandoff = typeof connectorId !== "object" && (family === "near" || family === "ton"
      || (family === "solana" && connectorId === "walletconnect")
      || (family === "evm" && (connectorId === WALLETCONNECT_EVM_CONNECTOR_ID || (!connectorId && usesAppKitEvm()))));
    try {
      if (context && canVerifyWallet(context, network)) {
        const proof = provenAddress(context, network);
        const current = $wallets[family];
        if (context.session && proof && (!current || sameWalletAddress(family, proof, current.address))) {
          // Reopening the provider does not require another ownership signature.
          // A different returned address stays unverified until explicitly proven.
          await connectWallet(network === "ethereum" ? walletNetwork(network) : network, connectorId);
        } else if (context.session) await context.onVerify(network, connectorId);
        else await context.onConnect(network, connectorId);
      } else {
        const target = requested && network === "ethereum" ? walletNetwork(network, otcP2pNetwork()) : network;
        const wallet = await connectWallet(target, connectorId);
        if (request) completeWalletConnection(request, { network, wallet });
        else if (requested && get(walletConnectionNetwork) === network) closeWalletDialog();
      }
      if (typeof connectorId === "object" && connectorId.controller.signal.aborted) return;
      if (!account?.error && connectorStep) leaveConnectorStep();
      if (context && !account?.error && evmStep) { evmStep = null; query = ""; }
    } catch (cause) {
      if (cause instanceof DOMException && cause.name === "AbortError") return;
      error = cause instanceof Error ? copy(cause.message) : copy("Wallet connection failed");
    } finally {
      busy = null;
      providerHandoff = false;
      await tick();
      if (open && connectorStep) focusConnector();
      else void focusChoice(network);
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

{#snippet disconnectIcon()}
  <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    <path d="M8.8999 7.56023C9.2099 3.96023 11.0599 2.49023 15.1099 2.49023H15.2399C19.7099 2.49023 21.4999 4.28023 21.4999 8.75023V15.2702C21.4999 19.7402 19.7099 21.5302 15.2399 21.5302H15.1099C11.0899 21.5302 9.2399 20.0802 8.9099 16.5402" />
    <path d="M15.0001 12H3.62012" />
    <path d="M5.85 8.65039L2.5 12.0004L5.85 15.3504" />
  </svg>
{/snippet}
<div class="walletMenu">
  <div class="walletControls">
    {#if avatar}
      <button class="avatarButton" type="button" aria-label={copy("Open avatar studio")} title={copy("Open avatar studio")} on:click={openAvatarStudio}>
        <img class="walletAvatar" src={avatar} width="22" height="22" alt="" aria-hidden="true" />
        <span class="avatarDot" class:verified={avatarTarget?.verified} aria-hidden="true"></span>
      </button>
    {/if}
    <WalletButton
      grouped
      disabled={$venueWalletMenu?.disabled ?? false}
      label={count ? copy("Wallets ({count})", { count }) : copy("Connect wallet")}
      expanded={$venueWalletMenu ? undefined : open}
      controls={$venueWalletMenu ? null : "wallet-connections"}
      shortcut={{ keys: "alt+w", allowInInputs: true, global: true, run: (node) => open ? closeWalletDialog() : node.click() }}
      onclick={() => { error = ""; query = ""; if ($venueWalletMenu) $venueWalletMenu.onOpen(); else openWalletDialog($otcWalletDialog ? "otc" : "wallets"); }}
    />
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
    <div class="walletConnections" class:dragging id="wallet-connections" bind:this={dialog} role="dialog" aria-modal="true" aria-label={copy(connectorStep && !$walletConnectionRequest ? "Connector selection" : "Wallet connections")} transition:fly={{ y: 8, duration: motionDuration }}>
      <button type="button" class="sheetHandle" tabindex="-1" aria-label={copy("Close wallet dialog")} on:pointerdown={startSheetDrag} on:pointermove={moveSheetDrag} on:pointerup={endSheetDrag} on:pointercancel={cancelSheetDrag} on:click={(event) => { if (event.detail === 0 || dragDistance === 0) closeWalletDialog(); }}><span aria-hidden="true"></span></button>
      <div class="walletHeading">
        {#if payoutNetwork || pairing}
          <button class="backButton" type="button" aria-label={copy("Back to wallets")} on:click={pairing ? cancelPairing : leavePayout}><svg width="18" height="18" viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="M15 5l-7 7 7 7" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" /></svg></button>
          <h3 class="qrTitle">{pairing ? connectorStep?.label : networkLabel(payoutNetwork)} · {copy(pairing ? "QR code" : "Payout address")}</h3>
        {:else}
          {#if connectorStep}
            <button class="backButton" type="button" disabled={working} aria-label={copy("Back to networks")} on:click={leaveConnectorStep}><svg width="18" height="18" viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="M15 5l-7 7 7 7" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" /></svg></button>
          {:else if evmStep}
            <button class="backButton" type="button" disabled={working} aria-label={copy("Back to networks")} on:click={() => { evmStep = null; query = ""; void tick().then(() => searchInput?.focus()); }}><svg width="18" height="18" viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="M15 5l-7 7 7 7" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" /></svg></button>
          {/if}
          <label class="walletSearch"><svg width="18" height="18" viewBox="0 0 24 24" fill="none" aria-hidden="true"><circle cx="11" cy="11" r="7" stroke="currentColor" stroke-width="1.7" /><path d="m20 20-4-4" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" /></svg><input type="search" bind:this={searchInput} bind:value={query} disabled={working} placeholder={connectorStep ? copy("Search wallets") : copy("Search networks or currencies")} aria-label={copy("Search wallets")} aria-controls="wallet-search-results" autocomplete="off" spellcheck="false" on:input={() => error = ""} /></label>
          {#if query}<button class="clearSearch" type="button" disabled={working} aria-label={copy("Clear wallet search")} on:click={clearSearch}>×</button>{/if}
          {#if (account?.session || account?.guest) && !connectorStep && !evmStep}
            <button type="button" class="cardAction" disabled={account.disconnectDisabled || !!account.progress || Boolean(busy)}
              aria-label={copy("Sign out of OTC")} on:click={account.onDisconnect}>{@render disconnectIcon()}</button>
          {/if}
        {/if}
        <button class="closeButton" type="button" aria-label={copy("Close wallet dialog")} on:click={() => closeWalletDialog()}><kbd>esc</kbd><svg width="17" height="17" viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="m7 7 10 10m0-10L7 17" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" /></svg></button>
      </div>
      <div class="resultPanel">
        <div class="walletList" id="wallet-search-results">
          <section class="section">
            {#if payoutNetwork}
              <div class="qrEntry">
                <PhoneQr network={payoutNetwork} onAddress={savePayout} />
              </div>
            {:else if pairing && connectorStep}
              <div class="qrEntry pairing" data-testid="wallet-pairing" aria-live="polite">
                {#if pairingUri}
                  {#if mobile}
                    <div class="mobileWalletLinks">
                      {#each pairingWalletLinks(connectorStep.family, pairingUri) as link (link.name)}
                        <a href={link.href} target={link.href.startsWith("https://") ? "_blank" : undefined} rel="noreferrer" aria-label={copy("Open in {wallet}", { wallet: link.name })}>{link.name}</a>
                      {/each}
                    </div>
                  {/if}
                  <AddressQr address={pairingUri} network={connectorStep.network} />
                  <p>{copy(mobile
                    ? "Open a wallet above or scan this code from another device. Approve the connection in your wallet."
                    : "Scan with your wallet and approve the connection in the app.")}</p>
                {:else}
                  <p>{copy("Connecting wallet…")}</p>
                {/if}
              </div>
            {:else if connectorStep}
              {@const step = connectorStep}
              <div class="connector-options" role="region" aria-label={copy("Choose a compatible wallet")}>
                <h3 class="stepTitle">{copy("Choose a wallet for {network}", { network: step.label })}</h3>
                {#each connectorResults as option (option)}
                  <PickerOptionCard
                    role="button"
                    name={option.name}
                    meta={option.protocol}
                    iconUrl={option.icon}
                    initials={option.name.slice(0, 2).toUpperCase()}
                    disabled={working}
                    ariaLabel={$walletConnectionRequest ? option.name : copy("Connect with {wallet}", { wallet: option.name })}
                    onSelect={() => selectConnector(step, option)}
                  />
                {/each}
                {#if !connectorResults.length && !appLinks.length}
                  <div class="emptySearch" role="status"><strong>{copy("No wallets found")}</strong>{#if terms.length}<span>{copy("Try a different search.")}</span>{/if}</div>
                {/if}
              </div>
              {#if step.allowPayout && !terms.length}
                <button type="button" class="sharePayout" disabled={working} on:click={() => showPayout(step.network)}>{copy("Share payout address only")}</button>
              {/if}
            {:else}
              {#if evmStep}<h3 class="stepTitle">{copy("Choose an EVM network")}</h3>{/if}
              {@const results = evmStep ? evmNetworkResults : visibleChoices}
              {#each results as choice (choice.network)}
                {@const wallet = $wallets[choice.family]}
                {@const address = wallet?.address}
                {@const network = choice.network || activeEvmChoice?.network || ""}
                {@const mobileAddress = !address && account?.qrNetworks?.includes(network) ? $qrAddresses[network] : ""}
                {@const shownAddress = displayWalletAddress(network, address || mobileAddress || "")}
                {@const proof = provenAddress(account, network)}
                {@const verified = !!(address && proof && sameWalletAddress(choice.family, proof, address))}
                {@const active = !!wallet && (choice.family !== "evm" || !choice.network || activeEvmChoice?.network === choice.network)}
                {@const connected = active && !$walletConnectionRequest}
                {@const verify = !!(choice.network && account?.session && canVerifyWallet(account, network) && (!proof || (wallet && !verified)))}
                {@const switching = wallet?.family === "evm" && !active && !$walletConnectionRequest}
                {@const passive = connected && !!choice.network && !verify && !(account && !account.session && canVerifyWallet(account, network))}
                {@const action = !choice.network ? copy("Select network") : verify ? copy("Verify") : switching ? copy("Switch network") : passive ? undefined : copy("Connect")}
                {@const label = !choice.network ? copy("Select EVM network") : verify ? copy("Verify {network} wallet", { network: choice.label }) : switching ? copy("Switch wallet to {network}", { network: choice.label }) : passive ? copy("Connected") : copy("Connect {network} wallet", { network: choice.label })}
                <div class="walletChoice" class:connected data-family={choice.family} data-network={choice.network} aria-busy={busy === choice.family}>
                  <div class="walletRow">
                    <PickerOptionCard
                      role={passive ? "group" : "button"}
                      name={!choice.network && activeEvmChoice ? `EVM · ${activeEvmChoice.label}` : choice.label}
                      iconUrl={choice.icon}
                      initials={choice.label.slice(0, 2).toUpperCase()}
                      category={busy === choice.family ? copy("Connecting…") : action}
                      meta={shownAddress && shownAddress.length > 20 ? `${shownAddress.slice(0, 7)}…${shownAddress.slice(-6)}` : shownAddress}
                      metaTitle={shownAddress}
                      disabled={working}
                      ariaLabel={busy === choice.family ? copy("Connecting…") : label}
                      onSelect={() => selectChoice(choice.family, choice.network)}
                    />
                    {#if mobileAddress}
                      <button type="button" class="cardAction" disabled={working}
                        aria-label={$locale === "ru" ? "Удалить адрес получения" : "Remove payout address"}
                        on:click={() => $qrAddresses[network] = ""}>
                        {@render disconnectIcon()}
                      </button>
                    {:else if connected}
                      {@const amlNetwork = wallet?.family === "evm" ? evmNetwork(wallet.chainId) : network}
                      {#if address && amlNetwork}
                        <WalletAml network={amlNetwork} {address} score={amlScores[walletKey(amlNetwork, address)]} />
                      {/if}
                      <button type="button" class="cardAction" disabled={working}
                        aria-label={copy("Disconnect {network} wallet", { network: choice.label })}
                        data-tooltip={copy("disconnect wallet")} on:click={() => disconnect(choice.family, choice.network)}>
                        {@render disconnectIcon()}
                      </button>
                    {/if}
                  </div>
                  {#if connected && verified && proof && account?.session && account.proofChains.includes(network) && account.custodyChains.includes(network)}
                    {@const preference = custodyPreferences[walletKey(network, proof)]}
                    {@const hint = copy("This may delay delivery because funds pass through a temporary wallet.")}
                    <div class="custodyPreference">
                      <svg class="clock" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                        <circle cx="12" cy="12" r="9.25" /><path d="M12 6.5V12l3.75 2.25" />
                      </svg>
                      <span>{copy("Use temporary payout wallet")}</span>
                      <button type="button" class="info" aria-label={hint} data-tooltip-on-click><span aria-hidden="true">i</span></button>
                      <button type="button" role="switch" class="payoutToggle" data-no-tooltip
                        aria-label={copy("Use temporary payout wallet for {network}", { network: choice.network ? choice.label : activeEvmChoice?.label ?? choice.label })}
                        aria-checked={preference?.custodial ?? false}
                        aria-busy={preference?.loading || preference?.saving}
                        disabled={!preference?.loaded || preference.saving || working}
                        on:click={() => updateCustody(network, proof, !preference?.custodial)}>
                        <Toggle checked={preference?.custodial ?? false} />
                      </button>
                    </div>
                    {#if preference?.error}
                      <p class="custodyError" role="alert">
                        {copy(preference.loaded ? "Could not save custody preference." : "Could not load custody preference.")} {preference.error}
                        {#if !preference.loaded}
                          <button type="button" disabled={working} on:click={() => account?.session && loadCustody(account.session.token, network, proof, true)}>{copy("Retry")}</button>
                        {/if}
                      </p>
                    {/if}
                  {/if}
                </div>
              {/each}
              {#if !results.length && !appLinks.length}<div class="emptySearch" role="status"><strong>{copy("No wallets found")}</strong><span>{copy("Try a different search.")}</span></div>{/if}
            {/if}
          </section>
          {#if appLinks.length}
            <section class="mobileWallets" aria-label={copy("Mobile wallet apps")}>
              <h3>{copy("Open Pay3Flow in a wallet app")}</h3>
              <p>{copy("Choose your wallet app. Pay3Flow will reopen inside its browser, where the wallet can connect directly.")}</p>
              <div class="mobileWalletLinks">
                {#each appLinks as link (link.name)}
                  <a href={link.href} rel="noreferrer" aria-label={copy("Open in {wallet}", { wallet: link.name })}>{link.name}</a>
                {/each}
              </div>
            </section>
          {/if}
          {#if account?.guest}
            <p class="walletStatus" role="status">{account.guestDepositPending
              ? ($locale === "ru" ? "Гостевая сессия. Завершите пополнение перед входом в аккаунт." : "Guest session. Finish your deposit before signing in.")
              : ($locale === "ru" ? "Гостевая сессия. Войдите с кошельком отправителя, чтобы восстановить свои ордера." : "Guest session. Sign in with your deposit wallet to recover your orders.")}</p>
          {/if}
          {#if error || account?.error}<p role="alert">{error || account?.error}</p>{/if}
          {#if account?.progress && !pairing}<p class="walletStatus" role="status">{copy(account.progress)}</p>{/if}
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
  .walletChoice.connected { margin-block: 4px; border-radius: 9px; background: var(--color-panel-soft); }
  .walletRow { display: flex; align-items: center; }
  .walletRow :global(.optionCard) { min-width: 0; flex: 1; }
  .qrTitle { margin: 0; flex: 1; }
  .pairing { text-align: center; justify-items: center; }
  .pairing p { padding: 0 8px; font-size: 14px; color: var(--color-text); }
  .pairing .mobileWalletLinks { justify-content: center; margin: 0; }
  .qrEntry { display: grid; gap: 12px; padding: 12px; }
  .cardAction, .info, .payoutToggle { display: grid; place-items: center; flex: none; padding: 0; border: 0; background: transparent; color: var(--color-text-soft); }
  .cardAction, .payoutToggle { width: 44px; margin-right: 6px; }
  .cardAction:hover, .info:hover { color: var(--color-text); }
  .custodyPreference { display: flex; align-items: center; gap: 6px; margin: 0 6px 0 10px; border-top: 1px solid var(--color-border); font-size: 12px; line-height: 1.4; font-weight: 550; }
  .clock { flex: none; margin: 0 10px 0 6px; color: var(--color-text-soft); }
  .info { width: 28px; }
  .info span { width: 15px; height: 15px; border: 1.4px solid currentColor; border-radius: 50%; font: 650 11px/13px var(--font-mono); }
  .payoutToggle { margin: 0 0 0 auto; }
  .custodyError { padding: 0 12px 8px; font-size: 11px; }
  .custodyError button { min-height: 28px; margin-left: 5px; padding: 0 8px; font-size: 11px; }
  button { min-height: 36px; border: 1px solid var(--color-border); border-radius: 9px; background: var(--color-panel); color: var(--color-text); font: inherit; cursor: pointer; transition: background .16s ease; }
  button:hover { background: var(--color-accent-soft); }
  button:disabled { opacity: .6; cursor: not-allowed; }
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
  .sharePayout { width: 100%; margin-top: 8px; min-height: 44px; border: 0; border-top: 1px solid var(--color-border); background: transparent; color: var(--color-text-soft); font-size: 13px; cursor: pointer; }
  .sharePayout:hover { color: var(--color-text); }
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
  .quoteAction { display: block; width: calc(100% - 16px); margin: 8px; min-height: 44px; font: inherit; font-size: 12px; }
  .quoteAction { background: var(--color-accent); color: #152016; }
  .sheetHandle { display: none; }
  @media (max-width: 640px), (pointer: coarse) { button { min-height: 44px; } }
  @media (max-width: 640px) {
    .walletControls { min-height: 44px; }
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
