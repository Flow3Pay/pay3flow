import { expect, test, type Page } from "@playwright/test";

const ADDRESS = `0:${"a".repeat(64)}`;
const OTHER = `0:${"b".repeat(64)}`;

async function setup(page: Page, mode = "normal") {
  await page.addInitScript(({ address, mode }) => {
    localStorage.setItem("pay3flow-locale", "en");
    const browser = window as any;
    browser.everCalls = [];
    browser.everState = {
      selectedConnection: mode === "network" ? "testnet" : "mainnet", networkId: 42,
      permissions: JSON.parse(localStorage.getItem("pay3flow.wallet-families") ?? "[]").includes("everscale") ? { accountInteraction: { address } } : {},
    };
    const listeners = new Map<string, Set<(value: unknown) => void>>();
    browser.everEmit = (event: string) => { for (const callback of listeners.get(event) ?? []) callback({}); };
    browser.everListenerCount = () => [...listeners.values()].reduce((count, values) => count + values.size, 0);
    const provider = {
      request: async ({ method, params }: { method: string; params?: unknown }) => {
        browser.everCalls.push({ method, params });
        if (method === "getProviderState") return structuredClone(browser.everState);
        if (method === "requestPermissions") {
          if (mode === "reject") throw new Error("Connection rejected");
          browser.everState.permissions = { accountInteraction: { address: mode === "invalid" ? "0:broken" : address.toUpperCase() } };
          return structuredClone(browser.everState.permissions);
        }
        if (method === "disconnect") { browser.everState.permissions = {}; browser.everEmit("permissionsChanged"); return; }
        throw new Error(`Unexpected Everscale wallet request: ${method}`);
      },
      addListener: (event: string, callback: (value: unknown) => void) => {
        if (!listeners.has(event)) listeners.set(event, new Set());
        listeners.get(event)!.add(callback);
      },
      removeListener: (event: string, callback: (value: unknown) => void) => listeners.get(event)?.delete(callback),
    };
    if (mode !== "missing") {
      browser.__hasEverscaleProvider = true;
      if (mode === "delayed") browser.initializeEver = () => { browser.__ever = provider; browser.dispatchEvent(new Event("ever#initialized")); };
      else browser.__ever = provider;
    }
  }, { address: ADDRESS, mode });
  await page.route("**/api/**", route => route.fulfill({ json: [] }));
  await page.goto("/");
  await page.locator(".walletMenu").getByRole("button", { name: "Connect wallet", exact: true }).click();
}

test("wallet dialog has avatars, contains keyboard focus and closes from every product page", async ({ page, isMobile }) => {
  await setup(page, "missing");
  for (const path of [null, "/about"]) {
    if (path) {
      await page.goto(path);
      await page.locator(".walletMenu").getByRole("button", { name: "Connect wallet", exact: true }).click();
    }
    const dialog = page.getByRole("dialog", { name: "Wallet connections", exact: true });
    await expect(dialog).toBeVisible();
    await expect(dialog).toHaveAttribute("aria-modal", "true");
    await expect(dialog.getByRole("heading", { name: "Available networks", exact: true })).toHaveCount(0);
    await expect(dialog.locator(".optionName")).toHaveText(["EVM", "Everscale", "Solana", "TON", "TRON", "Aptos", "Sui", "NEAR"]);
    await expect.poll(() => dialog.locator(".optionLogo img").evaluateAll(images => images.length === 8 && images.filter(image => (image as HTMLImageElement).complete && (image as HTMLImageElement).naturalWidth > 0).length >= 4)).toBe(true);
    await expect(page.locator(".walletBackdrop")).toBeVisible();
    const search = dialog.getByRole("searchbox", { name: "Search wallets" });
    await expect(search).toBeFocused();
    const apps = isMobile ? ["MetaMask", "Trust Wallet", "Coinbase Wallet"] : [];
    for (const name of [...apps].reverse()) {
      await page.keyboard.press("Shift+Tab");
      await expect(dialog.getByRole("link", { name: `Open in ${name}` })).toBeFocused();
    }
    await page.keyboard.press("Shift+Tab");
    await expect(dialog.getByRole("button", { name: "Connect NEAR wallet" })).toBeFocused();
    for (const name of apps) {
      await page.keyboard.press("Tab");
      await expect(dialog.getByRole("link", { name: `Open in ${name}` })).toBeFocused();
    }
    await page.keyboard.press("Tab");
    await expect(search).toBeFocused();
    const bounds = await dialog.boundingBox();
    expect(bounds!.x).toBeGreaterThanOrEqual(0);
    expect(bounds!.x + bounds!.width).toBeLessThanOrEqual(page.viewportSize()!.width);
    if (isMobile) await expect.poll(async () => {
      const settled = await dialog.boundingBox();
      return Math.abs(settled!.y + settled!.height - page.viewportSize()!.height);
    }).toBeLessThan(1);
    await page.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0);
    await expect(page.locator(".appShell")).not.toHaveAttribute("inert", "");
    await expect(page.locator(".walletMenu").getByRole("button", { name: "Connect wallet", exact: true })).toBeFocused();
    await page.locator(".walletMenu").getByRole("button", { name: "Connect wallet", exact: true }).click();
    await dialog.locator(".closeButton").click();
    await expect(dialog).toHaveCount(0);
    await page.locator(".walletMenu").getByRole("button", { name: "Connect wallet", exact: true }).click();
    await page.mouse.click(2, 2);
    await expect(dialog).toHaveCount(0);
    expect(await page.evaluate(() => document.body.style.position)).toBe("");
  }
  await page.setViewportSize({ width: 320, height: 900 });
  await page.locator(".languageToggle").click();
  await page.getByRole("option", { name: "Հայերեն", exact: true }).click();
  await page.locator(".walletToggle").click();
  const dialog = page.locator("#wallet-connections");
  await expect(dialog).toHaveAttribute("aria-label", "Դրամապանակների միացում");
  expect(await dialog.evaluate(node => node.scrollWidth <= node.clientWidth)).toBe(true);
  const bounds = await dialog.boundingBox(), closeBounds = await dialog.locator(".closeButton").boundingBox();
  expect(closeBounds!.x + closeBounds!.width).toBeLessThanOrEqual(bounds!.x + bounds!.width);
  await dialog.locator(".closeButton").click();
  await expect(dialog).toHaveCount(0);
});

test("wallet dialog releases the page after returning from another tab", async ({ page }) => {
  await setup(page, "missing");
  await page.evaluate(() => {
    Object.defineProperty(document, "visibilityState", { configurable: true, value: "hidden" });
    document.dispatchEvent(new Event("visibilitychange"));
    Object.defineProperty(document, "visibilityState", { configurable: true, value: "visible" });
    document.dispatchEvent(new Event("visibilitychange"));
  });
  await expect(page.locator("#wallet-connections")).toHaveCount(0);
  await expect(page.locator(".appShell")).not.toHaveAttribute("inert", "");
  await page.locator(".walletMenu").getByRole("button", { name: "Connect wallet", exact: true }).click();
  await expect(page.getByRole("dialog", { name: "Wallet connections", exact: true })).toBeVisible();
});

test("wallet bottom sheet returns after a short drag and closes after a downward swipe", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await setup(page, "missing");
  const dialog = page.getByRole("dialog", { name: "Wallet connections", exact: true });
  await dialog.evaluate(async element => { await Promise.all(element.getAnimations().map(animation => animation.finished)); });
  const handle = dialog.locator(".sheetHandle");
  for (const distance of [24, 120]) {
    const bounds = await handle.boundingBox();
    const x = bounds!.x + bounds!.width / 2, y = bounds!.y + bounds!.height / 2;
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x, y + distance, { steps: 5 });
    await page.mouse.up();
    if (distance === 24) {
      await expect(dialog).toBeVisible();
      await expect.poll(async () => {
        const bounds = await dialog.boundingBox();
        return Math.abs(bounds!.y + bounds!.height - page.viewportSize()!.height);
      }).toBeLessThan(1);
    }
  }
  await expect(dialog).toHaveCount(0);
  await expect(page.locator(".appShell")).not.toHaveAttribute("inert", "");
  await expect(page.locator(".walletMenu").getByRole("button", { name: "Connect wallet", exact: true })).toBeFocused();
});

test("wallet search filters network names and tickers, handles empty results and resets on reopening", async ({ page }) => {
  await setup(page, "missing");
  const dialog = page.getByRole("dialog", { name: "Wallet connections", exact: true });
  const search = dialog.getByRole("searchbox", { name: "Search wallets" });
  await expect(search).toBeFocused();
  for (const [query, expected] of [["  tRx  ", "TRON"], ["ETH evm", "EVM"], ["NeAr", "NEAR"], ["эверскейл", "Everscale"]]) {
    await search.fill(query);
    await expect(dialog.locator(".optionName")).toHaveText([expected]);
    await page.keyboard.press("ArrowDown");
    await expect(dialog.locator(".optionCard")).toBeFocused();
    await page.keyboard.press("ArrowUp");
    await expect(search).toBeFocused();
  }
  await search.fill("unknown-wallet");
  await expect(dialog.locator(".walletChoice")).toHaveCount(0);
  await expect(dialog.getByRole("link")).toHaveCount(0);
  await expect(dialog.getByRole("status")).toContainText("No wallets found");
  await page.keyboard.press("Shift+Tab");
  await expect(dialog.locator(".closeButton")).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(search).toBeFocused();
  await dialog.getByRole("button", { name: "Clear wallet search" }).click();
  await expect(search).toHaveValue("");
  await expect(search).toBeFocused();
  await expect(dialog.locator(".walletChoice")).toHaveCount(8);
  await search.fill("TRX");
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await page.locator(".walletMenu").getByRole("button", { name: "Connect wallet", exact: true }).click();
  await expect(search).toHaveValue("");
  await expect(dialog.locator(".walletChoice")).toHaveCount(8);
});

test("wallet search finds connected addresses and keeps focus when disconnecting removes a result", async ({ page }) => {
  await setup(page);
  const dialog = page.getByRole("dialog", { name: "Wallet connections", exact: true });
  const search = dialog.getByRole("searchbox", { name: "Search wallets" });
  await search.fill("EVER");
  await connect(page);
  await search.fill(ADDRESS.toUpperCase());
  await expect(dialog.locator(".optionName")).toHaveText(["Everscale"]);
  await dialog.getByRole("button", { name: "Disconnect Everscale wallet" }).click();
  await expect(dialog.getByRole("status")).toContainText("No wallets found");
  await expect(search).toBeFocused();
  await dialog.getByRole("button", { name: "Clear wallet search" }).click();
  await expect(dialog.getByRole("button", { name: "Connect Everscale wallet", exact: true })).toBeVisible();
});

test("wallet dialog yields to the NEAR selector and returns after cancellation", async ({ page }) => {
  await setup(page, "missing");
  await page.getByRole("button", { name: "Connect NEAR wallet", exact: true }).click();
  await page.getByRole("button", { name: "Connect with NEAR Wallet Selector" }).click();
  const selector = page.locator("#near-wallet-selector-modal .nws-modal-wrapper.open");
  await expect(selector).toBeVisible({ timeout: 15000 });
  await expect(page.locator(".walletBackdrop")).toBeHidden();
  await selector.locator(".close-button").click();
  const dialog = page.locator("#wallet-connections");
  await expect(dialog).toBeVisible();
  await expect(dialog.getByRole("alert")).toHaveText("NEAR wallet connection was cancelled");
  await page.keyboard.press("Escape");
  await expect(dialog.getByRole("button", { name: "Connect NEAR wallet", exact: true })).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(page.locator(".appShell")).not.toHaveAttribute("inert", "");
});

async function connect(page: Page) {
  await page.getByRole("button", { name: "Connect Everscale wallet", exact: true }).click();
  await expect(page.getByRole("button", { name: "Disconnect Everscale wallet" })).toBeVisible();
  await expect(page.locator(`.optionMeta[title="${ADDRESS}"]`)).toBeVisible();
}

test("Everscale connects, restores without prompting, and revokes permissions on disconnect", async ({ page }) => {
  await setup(page);
  await connect(page);
  expect(await page.evaluate(() => (window as any).everCalls.filter((call: any) => call.method === "requestPermissions"))).toEqual([
    { method: "requestPermissions", params: { permissions: ["basic", "accountInteraction"] } },
  ]);
  await page.reload();
  await page.getByRole("button", { name: "Wallets (1)", exact: true }).click();
  await expect(page.getByRole("button", { name: "Disconnect Everscale wallet" })).toBeVisible();
  expect(await page.evaluate(() => (window as any).everCalls.every((call: any) => call.method === "getProviderState"))).toBe(true);
  await page.getByRole("button", { name: "Disconnect Everscale wallet" }).click();
  await expect(page.getByRole("button", { name: "Connect Everscale wallet", exact: true })).toBeVisible();
  expect(await page.evaluate(() => (window as any).everCalls.at(-1).method)).toBe("disconnect");
  expect(await page.evaluate(() => (window as any).everListenerCount())).toBe(0);
  await page.reload();
  await expect(page.locator(".walletMenu").getByRole("button", { name: "Connect wallet", exact: true })).toBeVisible();
  expect(await page.evaluate(() => (window as any).everCalls)).toEqual([]);
});

test("Everscale follows account changes and invalidates other networks and revoked access", async ({ page }) => {
  await setup(page);
  await connect(page);
  await page.evaluate(address => { (window as any).everState.permissions.accountInteraction.address = address; (window as any).everEmit("permissionsChanged"); }, OTHER);
  await expect(page.locator(`.optionMeta[title="${OTHER}"]`)).toBeVisible();
  await page.evaluate(() => { (window as any).everState.selectedConnection = "venom-mainnet"; (window as any).everEmit("networkChanged"); });
  await expect(page.getByRole("button", { name: "Connect Everscale wallet", exact: true })).toBeVisible();
  await page.evaluate(() => { (window as any).everState.selectedConnection = "mainnet"; (window as any).everEmit("networkChanged"); });
  await expect(page.locator(`.optionMeta[title="${OTHER}"]`)).toBeVisible();
  await page.evaluate(() => { (window as any).everState.permissions = {}; (window as any).everEmit("permissionsChanged"); });
  await expect(page.getByRole("button", { name: "Connect Everscale wallet", exact: true })).toBeVisible();
});

for (const event of ["loggedOut", "disconnected"]) test(`Everscale clears the account on ${event}`, async ({ page }) => {
  await setup(page);
  await connect(page);
  await page.evaluate(event => (window as any).everEmit(event), event);
  await expect(page.getByRole("button", { name: "Connect Everscale wallet", exact: true })).toBeVisible();
});

test("Everscale waits for delayed EVER Wallet initialization", async ({ page }) => {
  await setup(page, "delayed");
  await page.getByRole("button", { name: "Connect Everscale wallet", exact: true }).click();
  await expect(page.getByRole("button", { name: "Connecting…" })).toBeVisible();
  await page.evaluate(() => (window as any).initializeEver());
  await expect(page.getByRole("button", { name: "Disconnect Everscale wallet" })).toBeVisible();
});

for (const [mode, error] of [
  ["missing", "Install EVER Wallet, or open Pay3Flow in its browser, to connect Everscale."],
  ["network", "Switch EVER Wallet to Everscale mainnet and try again."],
  ["reject", "Connection rejected"],
  ["invalid", "Unlock EVER Wallet and authorize this website."],
]) test(`Everscale handles ${mode} without retaining a session`, async ({ page, isMobile }) => {
  await setup(page, mode);
  await page.getByRole("button", { name: "Connect Everscale wallet", exact: true }).click();
  if (isMobile && mode === "missing") await expect(page.getByRole("link", { name: "Open in SparX Wallet" })).toBeVisible();
  else await expect(page.getByRole("dialog", { name: "Wallet connections" }).getByRole("alert")).toHaveText(error);
  await expect(page.locator(".walletMenu").getByRole("button", { name: "Connect wallet", exact: true })).toBeVisible();
  expect(await page.evaluate(() => localStorage.getItem("pay3flow.wallet-families"))).toBeNull();
  if (mode === "network") expect(await page.evaluate(() => (window as any).everCalls.some((call: any) => call.method === "requestPermissions"))).toBe(false);
});

test("Everscale connections cannot execute an unsupported swap action", async ({ page }) => {
  await setup(page);
  await connect(page);
  const message = await page.evaluate(async () => {
    const execution = await import(/* @vite-ignore */ "/src/lib/wallet-execution.ts");
    const wallet = await execution.restoreWallet("everscale");
    try { await execution.prepareWalletAction({ from_asset: "EVER@everscale" } as any, wallet!); }
    catch (error) { return (error as Error).message; }
  });
  expect(message).toBe("Everscale swap execution is not available for this provider.");
  expect(await page.evaluate(() => (window as any).everCalls.every((call: any) => ["getProviderState", "requestPermissions"].includes(call.method)))).toBe(true);
});

test("TON shows the injected Trust Wallet bridge alongside TON Connect", async ({ page }, testInfo) => {
  await page.addInitScript(() => {
    Reflect.set(window, "trustwallet", { tonconnect: { connect() {} } });
  });
  await setup(page, "missing");
  await page.getByRole("button", { name: "Connect TON wallet", exact: true }).click();
  const picker = page.locator("#wallet-connections");
  await expect(picker.getByRole("button", { name: "Connect with Trust Wallet" })).toBeVisible();
  await expect(picker.getByRole("button", { name: "Connect with TON Connect" })).toBeVisible();
  await expect(picker.getByRole("button", { name: "Connect with Tonkeeper" }).locator("img")).toHaveAttribute("src", "/icons/wallets/tonkeeper.png");
  await page.screenshot({ path: testInfo.outputPath("ton-choices.png") });
});

test("Solana uses the local Solflare icon and offers a configured WalletConnect relay", async ({ page }, testInfo) => {
  await page.addInitScript(() => {
    Reflect.set(window, "solana", { connect() {}, signTransaction() {} });
    window.addEventListener("wallet-standard:app-ready", event => {
      for (const name of ["Solflare", "Trust Wallet", "MetaMask"]) {
        (event as CustomEvent).detail.register({
          name, chains: ["solana:mainnet"], accounts: [],
          features: { "standard:connect": { connect() {} } },
        });
      }
    });
  });
  await setup(page, "missing");
  await page.getByRole("button", { name: "Connect Solana wallet", exact: true }).click();
  const picker = page.locator("#wallet-connections");
  await expect(picker.locator('img[src="/icons/wallets/solflare.svg"]')).toBeVisible();
  await expect(picker.getByRole("button", { name: "Connect with Trust Wallet" })).toBeVisible();
  await expect(picker.getByRole("button", { name: "Connect with MetaMask" })).toBeVisible();
  const relay = picker.getByRole("button", { name: "Connect with WalletConnect" });
  if (process.env.PUBLIC_REOWN_PROJECT_ID?.trim()) await expect(relay).toBeVisible();
  else await expect(relay).toHaveCount(0);
  await expect.poll(() => picker.locator(".optionLogo img").evaluateAll(images =>
    images.length >= 3 && images.every(image => (image as HTMLImageElement).naturalWidth > 0),
  )).toBe(true);
  await page.screenshot({ path: testInfo.outputPath("solana-choices.png") });
});

test("NEAR selector connects a compatible injected Trust Wallet", async ({ page }) => {
  await page.addInitScript(() => {
    let accounts: { accountId: string }[] = [];
    Reflect.set(window, "trustwallet", { near: {
      async signIn() { return accounts = [{ accountId: "trust-payer.near" }]; },
      async signOut() { accounts = []; },
      getAccounts: async () => accounts,
      signAndSendTransaction() {}, signAndSendTransactions() {},
    } });
  });
  await setup(page, "missing");
  await page.getByRole("button", { name: "Connect NEAR wallet", exact: true }).click();
  await page.getByRole("button", { name: "Connect with NEAR Wallet Selector" }).click();
  const trust = page.locator("#near-wallet-selector-modal").getByText("Trust Wallet", { exact: true });
  await expect(trust).toBeVisible();
  await expect(page.locator(".walletBackdrop")).toBeHidden();
  await trust.click();
  await expect(page.getByRole("button", { name: "Disconnect NEAR wallet", exact: true })).toBeVisible();
  await expect(page.locator('[data-network="near"]')).toContainText("trust-payer.near");
});

test("TON prompt takes focus above the picker and returns on cancel", async ({ page }) => {
  await page.route(/\/(?:@tonconnect_ui\.js|@tonconnect\/ui\/lib\/index\.mjs)(?:\?|$)/, route => route.fulfill({
    contentType: "application/javascript",
    body: `
      export class TonConnectUI {
        setConnectionNetwork() {}
        onStatusChange() { return () => {}; }
        onModalStateChange(callback) { this.notify = callback; return () => {}; }
        async openModal() {
          const cancel = document.createElement("button");
          cancel.textContent = "Cancel TON connection";
          cancel.style.cssText = "position:fixed;top:50%;left:30%;z-index:5000";
          cancel.onclick = () => { cancel.remove(); this.notify({ status: "closed" }); };
          document.body.append(cancel);
          this.notify({ status: "opened" });
          cancel.focus();
        }
      }
    `,
  }));
  await setup(page, "missing");
  await page.getByRole("button", { name: "Connect TON wallet", exact: true }).click();
  await page.getByRole("button", { name: "Connect with TON Connect" }).click();
  const cancel = page.getByRole("button", { name: "Cancel TON connection" });
  await expect(cancel).toBeFocused();
  await expect(page.locator(".walletBackdrop")).toBeHidden();
  await cancel.click();
  await expect(page.locator("#wallet-connections")).toBeVisible();
});

test("direct Trust Wallet adds and switches every EVM network without falling back to Reown", async ({ page }, testInfo) => {
  await page.addInitScript(() => {
    const known = new Set(["0x1"]);
    const state = { chain: "0x1", added: [] as string[], rejected: "", next: "", prompts: 0 };
    Reflect.set(window, "trustState", state);
    const provider = {
      on() {}, removeListener() {},
      async request({ method, params }: { method: string; params: any[] }) {
        if (method === "eth_accounts" || method === "eth_requestAccounts") {
          if (method === "eth_requestAccounts") state.prompts++;
          return ["0x" + "b".repeat(40)];
        }
        if (method === "eth_chainId") {
          const previous = state.chain;
          // The provider returns a stale first read and omits chainChanged.
          if (state.next) { state.chain = state.next; state.next = ""; }
          return previous;
        }
        if (method === "wallet_switchEthereumChain") {
          const id = params[0].chainId;
          if (id === state.rejected) throw Object.assign(new Error("User rejected switch"), { code: 4001 });
          if (!known.has(id)) throw Object.assign(new Error("Unknown chain"), { code: 4902 });
          state.next = id;
          return null;
        }
        if (method === "wallet_addEthereumChain") {
          const chain = params[0];
          if (!chain.chainName || !chain.nativeCurrency?.symbol || !chain.rpcUrls?.[0]?.startsWith("https://")) throw new Error("Missing network metadata");
          known.add(chain.chainId);
          state.added.push(chain.chainId);
          return null;
        }
        throw new Error("Unsupported method " + method);
      },
    };
    Reflect.set(window, "ethereum", provider);
    window.addEventListener("eip6963:requestProvider", () => {
      for (const [rdns, name] of [["com.trustwallet.app", "Trust Wallet"], ["io.metamask", "MetaMask"]]) {
        window.dispatchEvent(new CustomEvent("eip6963:announceProvider", { detail: {
          info: { name, rdns, uuid: crypto.randomUUID(), icon: "data:image/svg+xml,<svg/>" },
          provider: name === "Trust Wallet" ? provider : { ...provider, request: async () => { throw new Error("Wrong connector"); } },
        } }));
      }
    });
  });
  await setup(page, "missing");
  const picker = page.locator("#wallet-connections");
  await picker.getByRole("button", { name: "Select EVM network" }).click();
  const networks = [
    ["base", 8453], ["bnb-smart-chain", 56], ["optimism", 10], ["polygon-pos", 137],
    ["avalanche-c", 43114], ["arbitrum-one", 42161], ["gnosis", 100], ["linea", 59144],
    ["plasma", 9745], ["ink", 57073], ["sei", 1329], ["ethereum", 1],
  ] as const;
  const card = (network: string) => picker.locator(`[data-network="${network}"] .optionCard`);
  for (const [network, chain] of networks) {
    await card(network).click();
    if (network === "base") {
      await picker.getByRole("button", { name: "Connect with Trust Wallet" }).click();
      await expect(picker.locator('[aria-label="Connected"], [role=alert]').first()).toBeVisible();
      await page.screenshot({ path: testInfo.outputPath("evm-switch.png"), animations: "disabled" });
    }
    await expect(card(network)).toHaveAttribute("aria-label", "Connected");
    expect(await page.evaluate(() => (window as any).trustState.chain)).toBe("0x" + chain.toString(16));
  }
  expect(await page.evaluate(() => (window as any).trustState.prompts)).toBe(1);
  expect(await page.evaluate(() => (window as any).trustState.added)).toHaveLength(networks.length - 1);
  await page.evaluate(() => { (window as any).trustState.rejected = "0x2105"; });
  await card("base").click();
  await expect(picker.getByRole("alert")).toBeVisible();
  await expect(card("ethereum")).toHaveAttribute("aria-label", "Connected");
  await page.evaluate(() => { (window as any).trustState.rejected = ""; });
  await card("base").click();
  await expect(card("base")).toHaveAttribute("aria-label", "Connected");
  await page.reload();
  await expect(page.getByRole("button", { name: "Wallets (1)", exact: true })).toBeVisible();
  expect(await page.evaluate(() => localStorage.getItem("pay3flow.evm-connector"))).toBe("com.trustwallet.app");
  expect(await page.evaluate(() => (window as any).trustState.prompts)).toBe(0);
});

test("the TON Trust Wallet shortcut connects its injected mainnet bridge", async ({ page }) => {
  await page.addInitScript(() => {
    Reflect.set(window, "trustwallet", { tonconnect: { connect() {} } });
  });
  await page.route(/\/(?:@tonconnect_ui\.js|@tonconnect\/ui\/lib\/index\.mjs)(?:\?|$)/, route => route.fulfill({
    contentType: "application/javascript",
    body: `
      export class TonConnectUI {
        setConnectionNetwork() {}
        onStatusChange(callback) { this.notify = callback; return () => {}; }
        connector = { connect: ({ jsBridgeKey }) => {
          if (jsBridgeKey !== "trustwallet") throw new Error("Wrong TON bridge");
          this.account = { address: "0:" + "a".repeat(64), chain: "-239" };
          this.connected = true;
          this.notify({ account: this.account });
        } };
      }
    `,
  }));
  await setup(page, "missing");
  await page.getByRole("button", { name: "Connect TON wallet", exact: true }).click();
  await page.getByRole("button", { name: "Connect with Trust Wallet", exact: true }).click();
  await expect(page.getByRole("button", { name: "Disconnect TON wallet", exact: true })).toBeVisible();
});

test("Solana WalletConnect hands off to the adapter and releases the session on disconnect", async ({ page }) => {
  test.skip(!process.env.PUBLIC_REOWN_PROJECT_ID, "A configured Reown project enables the relay choice");
  await page.route(/\/(?:@solana_wallet-adapter-base\.js|@solana\/wallet-adapter-base\/lib\/esm\/index\.js)(?:\?|$)/, route => route.fulfill({
    contentType: "application/javascript", body: 'export const WalletAdapterNetwork = { Mainnet: "mainnet-beta" };',
  }));
  await page.route(/\/(?:@walletconnect_solana-adapter\.js|@walletconnect\/solana-adapter\/dist\/adapter\.js)(?:\?|$)/, route => route.fulfill({
    contentType: "application/javascript",
    body: `
      export class WalletConnectWalletAdapter {
        constructor({ network, options }) {
          if (network !== "mainnet-beta" || !options.projectId) throw new Error("Missing Solana config");
        }
        on(event, handler) { if (event === "disconnect") this.closed = handler; }
        async connect() {
          await new Promise(resolve => {
            const prompt = document.createElement("button");
            prompt.textContent = "Approve Solana relay";
            prompt.onclick = () => { prompt.remove(); resolve(); };
            prompt.style.cssText = "position:fixed;top:50%;left:30%;z-index:5000";
            document.body.append(prompt);
          });
          this.publicKey = { toBase58: () => "GPcpfFvrycKRemZR4DHKAFVenxtoRhTVjJ5S4AxUjhBU" };
        }
        async disconnect() { this.closed(); }
      }
    `,
  }));
  await setup(page, "missing");
  await page.getByRole("button", { name: "Connect Solana wallet", exact: true }).click();
  await page.getByRole("button", { name: "Connect with WalletConnect", exact: true }).click();
  const approve = page.getByRole("button", { name: "Approve Solana relay" });
  await expect(approve).toBeVisible();
  await expect(page.locator(".walletBackdrop")).toBeHidden();
  await approve.click();
  const disconnect = page.getByRole("button", { name: "Disconnect Solana wallet", exact: true });
  await expect(disconnect).toBeVisible();
  expect(await page.evaluate(() => localStorage.getItem("pay3flow.extra-wallet.solana"))).toBe("walletconnect");
  await disconnect.click();
  await expect(page.getByRole("button", { name: "Connect Solana wallet", exact: true })).toBeVisible();
  expect(await page.evaluate(() => localStorage.getItem("pay3flow.extra-wallet.solana"))).toBeNull();
});
