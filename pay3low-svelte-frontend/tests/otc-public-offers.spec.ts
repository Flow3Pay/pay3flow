import { expect, test, type Locator, type Page, type Route } from "@playwright/test";
import { Base64, hexToByteArray, SessionCrypto, type ConnectEvent } from "@tonconnect/protocol";
import bs58 from "bs58";
import AxeBuilder from "@axe-core/playwright";
import type { PublicOffer } from "../src/lib/otc/public-offers";

const ever = `0:${"a".repeat(64)}`, eth = `0x${"b".repeat(40)}`;
const trustEth = `0x${"d".repeat(40)}`;
interface FundingFixture {
  qr?: boolean;
  buyer?: boolean;
  order?: any;
  book: PublicOffer[];
  lostReference?: boolean;
}
async function setup(page: Page, options: { funding?: FundingFixture; loginChains?: string[]; signedIn?: boolean; lostResponse?: boolean; verifiedEthereum?: boolean; advertiseWallets?: boolean; cancelledReplay?: boolean; failPublicRefresh?: boolean; failPrivateRefresh?: boolean; initialOffers?: PublicOffer[]; deals?: any[]; balances?: { ever?: string | null; usdt?: string | null; state?: "ok" | "unverified" | "unavailable"; fail?: boolean; networks?: Array<{ symbol: "USDT" | "USDC"; network: string; amount: string | null; state?: "ok" | "unverified" | "unavailable" }> }; destinationAssets?: any[]; minStablecoinAmount?: string } = {}) {
  const funding = options.funding;
  const account = funding?.buyer ? "buyer" : "seller";
  const owner = funding?.buyer ? `0:${"f".repeat(64)}` : ever;
  const session = { token: `${account}-token`, actor: `https://relay.example/actors/${account}`, desk: false, expires_at: "2099-01-01T00:00:00Z", signing_wallet: { chain: "everscale", address: owner }, wallets: [{ chain: "everscale", address: owner, avatar: "/icons/assets/ever.svg", verified_at: new Date().toISOString() }] };
  if (options.verifiedEthereum) session.wallets.push({chain:"ethereum",address:eth,avatar:"/icons/assets/ever.svg",verified_at:new Date().toISOString()});
  const guest = { ...session, token: "guest-token", actor: "guest:fixture", guest: true, signing_wallet: null, wallets: [] };
  const calls: { path: string; method: string; body: any; key: string | undefined }[] = [];
  const offers = funding?.book ?? [...(options.initialOffers ?? [])];
  const keys = new Map<string, any>();
  if (funding?.qr) await page.addInitScript(() => {
    Object.defineProperty(navigator, "mediaDevices", { configurable: true, value: {
      async getUserMedia() { throw new DOMException("Camera denied", "NotAllowedError"); }
    } });
  });
  let lost = options.lostResponse;
  let cancelledReplay = options.cancelledReplay;
  await page.addInitScript(({ session, signedIn, ever, eth, trustEth, advertiseWallets, funded }) => {
    localStorage.setItem("pay3flow-locale", "en");
    if (signedIn && !sessionStorage.getItem("public-offer-fixture-initialized")) {
      sessionStorage.setItem("pay3flow.otc.session.v1", JSON.stringify(session));
      sessionStorage.setItem("public-offer-fixture-initialized", "1");
      localStorage.setItem("pay3flow.wallet-families", '["everscale"]');
    }
    const browser = window as any;
    if (funded) localStorage.setItem("pay3flow.evm-connector", "pay3flow-injected");
    browser.everCalls = [];
    browser.evmCalls = [];
    const ethereumProvider = (address: string) => ({
      request: async ({ method }: { method: string }) => {
        browser.evmCalls.push(method);
        if (funded && method === "eth_sendTransaction") await browser.walletConfirmation;
        if (funded && method === "eth_sendTransaction") return "0x" + "9".repeat(64);
        if (["eth_accounts", "eth_requestAccounts"].includes(method)) return [address];
        if (method === "personal_sign") return "0x" + "a".repeat(130);
        if (method === "eth_chainId") return "0x1";
        if (method === "wallet_requestPermissions") return [{ parentCapability: "eth_accounts" }];
        throw new Error(`Unexpected Ethereum action ${method}`);
      }, on() {}, off() {}, removeListener() {}, isMetaMask: funded,
    });
    browser.ethereum = ethereumProvider(eth);
    if (advertiseWallets) {
      window.addEventListener("eip6963:requestProvider", () => {
        for (const [rdns, name, uuid, icon, address] of [
          ["io.metamask", "MetaMask", "18e64c4c-f91c-47ca-8925-e4e86e260350", "metamask.png", eth],
          ["com.trustwallet.app", "Trust Wallet", "503e684e-59b7-451e-8f64-849837a8af2d", "trustwallet.png", trustEth],
        ]) {
          window.dispatchEvent(new CustomEvent("eip6963:announceProvider", {
            detail: { info: { rdns, name, uuid, icon: `/icons/wallets/${icon}` }, provider: ethereumProvider(address) },
          }));
        }
      });
    }
    let permissions: any = JSON.parse(localStorage.getItem("pay3flow.wallet-families") || "[]").includes("everscale")
      ? { accountInteraction: { address: ever, publicKey: "a".repeat(64) } } : {};
    browser.__ever = {
      request: async ({ method }: { method: string }) => {
        browser.everCalls.push(method);
        if (funded && method === "sendMessage") await browser.walletConfirmation;
        if (funded && method === "sendMessage") return { transaction: { id: { hash: "8".repeat(64) } } };
        if (method === "getProviderState") return { selectedConnection: "mainnet", networkId: 42, permissions };
        if (method === "requestPermissions") return permissions = { accountInteraction: { address: ever, publicKey: "a".repeat(64) } };
        if (method === "signData") return { signature: btoa("fixture-login-signature") };
        if (method === "disconnect") { permissions = {}; return; }
        throw new Error(`Unexpected wallet action ${method}`);
      }, addListener() {}, removeListener() {},
    };
  }, { session, signedIn: options.signedIn, ever: owner, funded: !!funding, eth, trustEth, advertiseWallets: options.advertiseWallets });
  await page.route("**/api/**", async route => {
    const req = route.request(), path = new URL(req.url()).pathname.replace("/api/otc", "");
    const body = req.postDataJSON(), key = req.headers()["idempotency-key"];
    calls.push({ path, method: req.method(), body, key });
    let response: any = [], status = 200;
    if (path.endsWith("/market-prices")) response = { source: "stub", stale: false, updated_at: Math.floor(Date.now() / 1000), prices: { EVER: 0.00105027, USDT: 0.9998 } };
    else if (path === "/wallet/qr") {
      response = body.action === "start" ? { reader: qrReader, writer: qrWriter } : { address: null };
    }
    else if (path === "/balances") {
      const wallet = options.balances;
      if (wallet?.fail) { status = 503; response = { error: "Balance reader is unavailable" }; }
      else {
        const leg = (symbol: "EVER" | "USDT", amount: string | null | undefined) => ({
          chain: symbol === "EVER" ? "everscale" : "ethereum", symbol, network: symbol === "EVER" ? "Everscale" : "Ethereum",
          amount: amount ?? null, state: wallet?.state ?? (amount === undefined ? "unavailable" : "ok"),
        });
        const networks = (wallet?.networks ?? []).map(row => ({
          chain: "wallet", symbol: row.symbol, network: row.network,
          amount: row.amount, state: row.state ?? (row.amount === null ? "unavailable" : "ok"),
        }));
        const rows = [leg("EVER", wallet?.ever)];
        if (!networks.some(row => row.symbol === "USDT" && row.network === "Ethereum")) rows.push(leg("USDT", wallet?.usdt));
        response = { balances: [...rows, ...networks] };
      }
    }
    else if (path === "/config") response = { qr_funding: funding?.qr, funding_networks: funding?.qr ? ["ethereum", "solana", "near", "ton"] : undefined, background_offers: !!funding, funding_available: !!funding, enabled: false, available: false, public_offers_available: true, public_offer_directions: ["buy","sell"], p2p_available: !!options.deals, p2p_fee: { connection_fee_units: "500000" }, wallet_login_available: true, wallet_login_chains: options.loginChains ?? ["everscale", "ethereum"], demo: false, desk: "", desk_name: "", ever_resource: "", usdt_resource: "" };
    else if (path === "/wallet/aml") response = { ...body, aml_score: 9 };
    else if (path === "/session/challenge") {
      if (body.chain === "ethereum" || body.chain === "solana") {
        session.signing_wallet = {chain: body.chain, address: body.address};
        session.wallets = [{ ...session.signing_wallet, avatar:"/icons/assets/ever.svg", verified_at: new Date().toISOString() }];
      }
      response = { id: "challenge", message: "Sign in only; no transfer", everscale_data: btoa("sign-in") };
    }
    else if (path === "/p2p/assets") response = { assets: [], destination_assets: options.destinationAssets || [], buy_destination_assets: options.destinationAssets || [], min_stablecoin_amount: options.minStablecoinAmount ?? "0.000001" };
    else if (path === "/session/guest" || (path === "/session" && req.headers().authorization === "Bearer guest-token")) response = guest;
    else if (path === "/session/proof" || path === "/session") response = session;
    else if (path === "/session/revoke") response = { revoked: true };
    else if (path === "/p2p/trades") response = { deals: options.deals || [] };
    else if (path === "/trades") response = { trades: [], rfqs: [] };
    else if (funding && path === "/history") {
      const hour = Math.floor(Date.now() / 3600000);
      const price = (i: number) => 0.001 + 0.00004 * Math.sin(i / 7) + 0.00002 * Math.cos(i * 1.7);
      response = { candles: Array.from({ length: 160 }, (_, i) => {
        const open = price(i), close = price(i + 1);
        return { t: (hour - 159 + i) * 3600, open, close, high: Math.max(open, close) + 0.00001,
          low: Math.min(open, close) - 0.00001, volume: (i * 43) % 97 };
      }) };
    }
    else if (funding && path === "/offers/funding") {
      const buy = body.offer.direction === "buy";
      const id = buy ? "b1d00002-50a6-42c6-8242-efa20da17656" : "a5c00001-50a6-42c6-8242-efa20da17656";
      const attempt = buy ? "payment" : "payout";
      const chain = body.offer.stablecoin_network || "ethereum";
      const recipient = !buy ? "0:" + "6".repeat(64) : chain === "near" ? "temp.near" : chain === "ton" ? "0:" + "7".repeat(64) : "0x" + "7".repeat(40);
      const leg = buy
        ? { chain, amount: "10915000", transfer_amount: "10915000", sender: eth, recipient }
        : { chain: "everscale", amount: "10000000000000", transfer_amount: "10000050000000", sender: owner, recipient };
      const call = buy
        ? { family: "evm", chain_id: 1, nonce: "0x1", to: "0x" + "2".repeat(40), data: "0x1234" }
        : { family: "everscale", bounce: false };
      if (body.qr?.deposit) leg.sender = "";
      response = funding.order = { destination_pending: !!body.qr && !(buy ? body.qr.ever_address : body.offer.usdt_address), id, target_id: body.target_id, state: "prepared", expires_at: "2099-01-01T00:00:00Z",
        terms: { ...body.offer, background: true, fee_policy: { precision: 6, net_units: "10500000", fee_units: "315000", route_cost_units: "100000" } },
        attempt: { id: attempt, kind: attempt, state: "prepared", instructions: { qr_deposit: body.qr?.deposit, leg, call, submit_path: `/p2p/attempts/${attempt}/reference` } } };
    } else if (funding && path === `/offers/funding/${funding.order?.id}/address`) {
      const leg = funding.order.attempt.instructions.leg;
      if (body.network === leg.chain) leg.sender = body.address;
      else funding.order.destination_pending = false;
      response = funding.order;
    } else if (funding && path === `/offers/funding/${funding.order?.id}`) response = funding.order;
    else if (funding && path.endsWith("/reference")) {
      if (funding.lostReference) {
        funding.lostReference = false;
        return route.abort();
      }
      funding.order.state = funding.order.attempt.state = "submitted";
      response = { tracked: true };
    }
    else if (path === "/offers" && req.method() === "POST") {
      let offer = keys.get(key!);
      if (!offer) {
        offer = { id: `offer-${keys.size}`, seller_ever: ever, terms: body, state: "open", created_at: new Date().toISOString(), expires_at: "2099-01-01T00:00:00Z" };
        if (cancelledReplay) { offer.state = "cancelled"; cancelledReplay = false; }
        offers.push(offer); keys.set(key!, offer);
      }
      response = offer;
      if (lost) { lost = false; status = 503; response = { error: "Publication response lost" }; }
    } else if (path === "/offers") { response = offers.filter(offer => offer.state === "open"); if (options.failPublicRefresh && offers.length) { status=503;response={error:"Public offer refresh unavailable"};} }
    else if (path === "/offers/mine") { response = funding ? offers.filter(offer => offer.seller_ever === owner) : offers; if (options.failPrivateRefresh) {status=503;response={error:"Private offer list unavailable"};} }
    else if (path === "/offers/history") { response = offers.map(({id,created_at,terms}) => ({id,created_at,terms:{direction:terms.direction || "sell",stablecoin:terms.stablecoin || "USDT",ever_amount:terms.ever_amount,usdt_amount:terms.usdt_amount}})); }
    else if (path.endsWith("/cancel")) { response = offers.find(offer => path.includes(offer.id)); response.state = "cancelled"; }
    await route.fulfill({ status, json: response });
  });
  await page.goto("/#/otc?market=EVER-USDT&side=sell");
  await expect(page.getByTestId("otc-workspace")).toHaveAttribute("data-state", "connected", { timeout: 20_000 });
  await expect(page.locator(".bridgeForm .sideTabs").getByRole("button", {name:"Sell EVER",exact:true})).toHaveAttribute("aria-pressed", "true");
  return { calls };
}
async function fill(page: Page) {
  await page.getByTestId("otc-offer-ever").fill("10.000000001");
  await page.getByTestId("otc-offer-usdt").fill("1.000001");
}
async function setConnectedWallet(page: Page, family: "evm" | "near" | "everscale", address: string, walletConnect = false) {
  await page.evaluate(async ({ family, address, walletConnect }) => {
    const walletSessionModule = "/src/lib/wallet-session.ts";
    const { wallets } = await import(walletSessionModule);
    wallets.update((current: object) => ({ ...current, [family]: { family, address, walletConnect } }));
  }, { family, address, walletConnect });
}
async function useCustomPrice(page: Page, price?: string) {
  const market = page.getByRole("button", { name: "Market price", exact: true });
  if ((await market.getAttribute("aria-pressed")) === "true") await market.click();
  await expect(page.getByTestId("otc-offer-price")).toHaveJSProperty("readOnly", false);
  if (price !== undefined) await page.getByTestId("otc-offer-price").fill(price);
}

test("a buy offer preserves the payment connector on publication retry", async ({ page }) => {
  const { calls } = await setup(page, { signedIn: true, verifiedEthereum: true, lostResponse: true });
  await page.locator(".bridgeForm .sideTabs").getByRole("button", { name: "Buy EVER", exact: true }).click();
  await setConnectedWallet(page, "evm", eth);
  await page.getByTestId("otc-offer-ever").fill("10");
  await page.getByTestId("otc-offer-usdt").fill("1");
  await expect(page.getByTestId("otc-offer-payment-total")).toHaveCount(0);
  await setConnectedWallet(page, "evm", eth, true);
  const publish = page.getByTestId("otc-publish-offer");
  await publish.click();
  await expect(page.getByText("Publication response lost", { exact: false }).first()).toBeVisible();
  await setConnectedWallet(page, "evm", eth);
  await publish.click();
  const publications = () => calls.filter(call => call.path === "/offers" && call.method === "POST");
  await expect.poll(() => publications().length).toBe(2);
  const [first, retry] = publications();
  expect(first.body).toMatchObject({ direction: "buy", payment_walletconnect: true, usdt_amount: "1" });
  expect(retry).toEqual(first);
});

test("seller signs in with EVER, connects their Ethereum wallet, and publishes, restores, and cancels an offer", async ({ page, isMobile }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  const f = await setup(page);
  await fill(page);
  await page.getByRole("button", { name: "Connect EVER Wallet to publish", exact: true }).click();
  const connectEthereum = page.getByRole("button", { name: /Connect Ethereum.* wallet/ });
  await expect(connectEthereum).toBeVisible();
  await expect(page.getByTestId("otc-offer-ever")).toHaveValue("10.000000001");
  await connectEthereum.click();
  await page.getByRole("dialog", { name: "Connector selection" }).getByRole("button", { name: "Connect with Browser wallet" }).click();
  expect(f.calls.filter(call => call.path === "/offers" && call.method === "POST")).toHaveLength(0);
  await page.getByTestId("otc-publish-offer").click();
  await expect(page.getByTestId("otc-public-offer")).toContainText("10.000000001");
  await expect(page.getByTestId("otc-public-offer")).toContainText("1.000001");
  expect(f.calls.find(call => call.path === "/session/challenge")?.body.chain).toBe("everscale");
  const body = f.calls.find(call => call.path === "/offers" && call.method === "POST")!.body;
  expect({ ...body, usdt_address: body.usdt_address.toLowerCase() }).toEqual({ direction:"sell", stablecoin:"USDT", ever_amount: "10.000000001", usdt_amount: "1.000001", usdt_address: eth, stablecoin_network: "ethereum" });
  expect(f.calls.some(call => /rfqs|attempts|prepare|decision/.test(call.path))).toBe(false);
  expect(await page.evaluate(() => (window as any).everCalls)).toContain("signData");
  expect(await page.evaluate(() => (window as any).everCalls)).not.toContain("sendMessage");
  await page.reload();
  if (isMobile) await page.getByRole("tab", { name: "Sell EVER", exact: true }).click();
  await expect(page.getByTestId("otc-public-offer")).toBeVisible();
  await page.getByTestId("otc-offer-take").click();
  await page.getByRole("button", { name: "Cancel offer", exact: true }).click();
  await expect(page.getByTestId("otc-public-offer")).toHaveCount(0);
  await page.getByRole("tab", { name:"History", exact:true }).click();
  await expect(page.locator(".tradeTables tbody tr[data-kind=offer]").first()).toContainText("Cancelled");
});

test("market price suggests the USDT total without rewriting it", async ({ page }) => {
  await setup(page, { signedIn: true });
  await page.getByTestId("otc-offer-ever").fill("100000");
  await expect(page.getByTestId("otc-offer-usdt")).toHaveAttribute("placeholder", "≈ 105.048009");
  await expect(page.getByTestId("otc-offer-usdt")).toHaveValue("");
  await expect(page.getByTestId("otc-offer-price")).toHaveValue("0.001050480096");
  await expect(page.getByTestId("otc-offer-price")).toHaveJSProperty("readOnly", true);
  await useCustomPrice(page);
  await page.getByTestId("otc-offer-price").fill("0.2");
  await expect(page.getByTestId("otc-offer-usdt")).toHaveAttribute("placeholder", "≈ 20000");
  await expect(page.getByTestId("otc-offer-usdt")).toHaveValue("");
  await page.getByTestId("otc-offer-usdt").fill("20000");
  await expect(page.getByTestId("otc-offer-ever")).toHaveValue("100000");
  await expect(page.getByTestId("otc-offer-price")).toHaveValue("0.2");
});

test("market insert fills the empty leg at the market price", async ({ page }) => {
  await setup(page, { signedIn: true });
  const ever = page.getByTestId("otc-offer-ever");
  const usdt = page.getByTestId("otc-offer-usdt");
  const insertEver = page.getByTestId("otc-market-insert-ever");
  const insertUsdt = page.getByTestId("otc-market-insert-usdt");
  await expect(insertEver).toBeDisabled();
  await expect(insertUsdt).toBeDisabled();

  await ever.fill("100000");
  await expect(insertUsdt).toBeEnabled();
  await insertUsdt.click();
  await expect(usdt).toHaveValue("105.048009");
  await expect(insertUsdt).toBeDisabled();

  await ever.fill("");
  await expect(insertEver).toBeEnabled();
  await insertEver.click();
  await expect(ever).toHaveValue("99999.999428832");
  await expect(insertEver).toBeDisabled();
});

test("the searchable token picker publishes USDC only on Ethereum ERC-20 and keeps its identity through P2P", async ({ page }) => {
  const f = await setup(page, { signedIn: true });
  await setConnectedWallet(page, "evm", eth);
  await fill(page);
  await page.getByRole("button", { name: "Select recipient asset: USDT", exact: true }).click();
  const picker = page.getByRole("dialog", { name: "Choose token" });
  await expect(picker).toBeVisible();
  await picker.getByRole("textbox", { name: "Currencies and digital assets" }).fill("USD Coin");
  await expect(picker.getByRole("option").filter({ hasText: "USDT" })).toHaveCount(0);
  await picker.getByRole("option").filter({ hasText: "USDC" }).click();
  await picker.getByRole("option").filter({ hasText: "Ethereum (ERC-20)" }).click();
  await expect(page.getByRole("button", { name: "Select recipient asset: USDC", exact: true })).toBeVisible();
  await page.getByTestId("otc-publish-offer").click();
  await expect(page.getByTestId("otc-public-offer").getByRole("img", { name: "USDC" })).toHaveCount(2);
  expect(f.calls.find(call => call.path === "/offers" && call.method === "POST")?.body).toEqual({
    direction: "sell", stablecoin: "USDC", ever_amount: "10.000000001", usdt_amount: "1.000001", usdt_address: eth, stablecoin_network: "ethereum",
  });
  await page.getByTestId("otc-offer-take").click();
  await expect(page.getByRole("dialog", { name: "Offer details" })).toContainText("USDC receiving wallet");
});

test("switching the receiving network keeps a valid EVM address and publishes its asset identity", async ({ page }) => {
  const f = await setup(page, {
    signedIn: true,
    verifiedEthereum: true,
    destinationAssets: [
      { symbol: "USDT", network: "ethereum", asset_id: "eth-usdt" },
      { symbol: "USDT", network: "arbitrum-one", asset_id: "arb-usdt" },
    ],
  });
  await setConnectedWallet(page, "evm", eth);
  await page.getByTestId("otc-offer-ever").fill("10");
  await page.getByTestId("otc-offer-usdt").fill("1");
  await page.getByRole("button", { name: "Select recipient network: Ethereum (ERC-20)", exact: true }).click();
  const picker = page.getByRole("dialog", { name: "Choose USDT network" });
  await picker.getByRole("option").filter({ hasText: "Arbitrum One" }).click();
  const publish = page.getByTestId("otc-publish-offer");
  await expect(publish).toHaveAccessibleName("Publish offer");
  await publish.click();
  await expect(page.getByTestId("otc-public-offer")).toHaveCount(1);
  expect(f.calls.find(call => call.path === "/offers" && call.method === "POST")?.body).toMatchObject({
    usdt_address: eth,
    stablecoin_network: "arbitrum-one",
    stablecoin_asset_id: "arb-usdt",
  });
});

test("NEAR publication opens the NEAR selector and uses the connected NEAR account", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  const { calls } = await setup(page, {
    signedIn: true,
    verifiedEthereum: true,
    destinationAssets: [
      { symbol: "USDT", network: "ethereum", asset_id: "eth-usdt" },
      { symbol: "USDT", network: "near", asset_id: "near-usdt" },
    ],
  });
  await page.getByTestId("otc-offer-ever").fill("10");
  await page.getByTestId("otc-offer-usdt").fill("1");
  await page.getByRole("button", { name: "Select recipient network: Ethereum (ERC-20)", exact: true }).click();
  const picker = page.getByRole("dialog", { name: "Choose USDT network" });
  await picker.getByRole("option").filter({ hasText: "NEAR" }).click();
  await page.getByRole("button", { name: "Connect NEAR wallet", exact: true }).click();
  await page.getByRole("button", { name: /NEAR Wallet Selector/ }).click();
  const selector = page.locator("#near-wallet-selector-modal .nws-modal-wrapper.open");
  await expect(selector).toBeVisible({ timeout: 15_000 });
  await selector.locator(".close-button").click({ timeout: 5_000 });
  await expect(selector).toHaveCount(0);
  expect(calls.filter(call => call.method === "POST" && call.path === "/offers")).toHaveLength(0);
  await page.getByRole("button", { name: "Close wallet dialog" }).last().click();

  await setConnectedWallet(page, "near", "seller.near");
  const publish = page.getByRole("button", { name: "Publish offer", exact: true });
  await expect(publish).toBeEnabled();
  await publish.click();
  await expect(page.getByTestId("otc-public-offer")).toHaveCount(1);
  expect(calls.find(call => call.path === "/offers" && call.method === "POST")?.body).toMatchObject({
    usdt_address: "seller.near",
    stablecoin_network: "near",
    stablecoin_asset_id: "near-usdt",
  });
});

for (const remembered of [false, true]) test(`publication reconnects the ${remembered ? "previously selected" : "only available"} Ethereum provider directly`, async ({ page }) => {
  if (remembered) await page.addInitScript(() => localStorage.setItem("pay3flow.evm-connector", "com.trustwallet.app"));
  await setup(page, { signedIn: true, verifiedEthereum: true, advertiseWallets: remembered });
  await page.getByTestId("otc-offer-ever").fill("1000");
  await page.getByTestId("otc-offer-usdt").fill("10");
  await page.getByRole("button", { name: /Connect Ethereum.* wallet/ }).click();
  await expect(page.getByRole("button", { name: "Wallets (1)" })).toBeVisible();
  await expect(page.getByRole("dialog", { name: "Connector selection" })).toHaveCount(0);
  await page.locator(".walletMenu .walletToggle").click();
  await expect(page.locator('[data-family="evm"] .optionMeta')).toHaveAttribute("title", new RegExp(`^${remembered ? trustEth : eth}$`, "i"));
  expect(await page.evaluate(() => (window as any).evmCalls.some((method: string) => /sign|sendTransaction/i.test(method)))).toBe(false);
});

test("publication opens the searchable Ethereum wallet picker and uses the selected account", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  const { calls } = await setup(page, { signedIn: true, verifiedEthereum: true, advertiseWallets: true });
  await page.getByTestId("otc-offer-ever").fill("1000");
  await page.getByTestId("otc-offer-usdt").fill("10");

  await expect(page.getByTestId("otc-offer-recipient")).toHaveCount(0);
  const connect = page.getByRole("button", { name: /Connect Ethereum.* wallet/ });
  await connect.click();
  const picker = page.getByRole("dialog", { name: "Connector selection" });
  await expect(picker.getByRole("button", { name: "Connect with MetaMask" })).toBeVisible();
  const search = picker.getByRole("searchbox", { name: "Search wallets" });
  await expect(picker.getByRole("button", { name: /^Connect with / }).first()).toBeFocused();
  await page.keyboard.press("ArrowUp");
  await expect(search).toBeFocused();
  if (process.env.PUBLIC_REOWN_PROJECT_ID?.trim()) {
    await expect(picker.getByRole("button", { name: "Connect with WalletConnect" })).toBeVisible();
  }
  await picker.getByRole("button", { name: "Close wallet dialog" }).last().click();
  await expect(picker).not.toBeVisible();
  expect(calls.filter(call => call.method === "POST" && call.path === "/offers")).toHaveLength(0);
  await connect.click();
  await search.fill("trust");
  await expect(picker.getByRole("button", { name: "Connect with MetaMask" })).toHaveCount(0);
  await picker.getByRole("button", { name: "Connect with Trust Wallet" }).click();
  await expect(picker).not.toBeVisible();
  expect(calls.filter(call => call.method === "POST" && call.path === "/offers")).toHaveLength(0);
  const walletCalls: string[] = await page.evaluate(() => (window as any).evmCalls);
  expect(walletCalls.some(method => /sign|sendTransaction|balance/i.test(method))).toBe(false);
  const publish = page.getByTestId("otc-publish-offer");
  await expect(publish).toHaveAccessibleName("Publish offer");
  await publish.click();
  await expect(page.getByTestId("otc-public-offer")).toHaveCount(1);

  const requests = calls.filter(call => call.method === "POST" && call.path === "/offers");
  expect(requests).toHaveLength(1);
  expect(requests[0].body.usdt_address.toLowerCase()).toBe(trustEth);
  expect(requests[0].body.stablecoin_network).toBe("ethereum");
});

test("USD input converts the EVER amount and shows the token value", async ({ page }) => {
  await setup(page, { signedIn: true });
  await page.getByTestId("otc-offer-ever").fill("1000");
  await expect(page.getByTestId("otc-market-value")).toHaveText("$1.05");

  const toggle = page.getByRole("button", { name: "Switch amount between USD and EVER", exact: true });
  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-pressed", "true");
  await expect(page.getByTestId("otc-offer-ever")).toHaveValue("1.05");

  await page.getByTestId("otc-offer-ever").fill("100");
  await expect(page.getByTestId("otc-offer-ever")).toHaveValue("100");
  await expect(page.getByTestId("otc-market-value")).toHaveText("95,213.61173793 EVER");

  await toggle.click();
  await expect(page.getByTestId("otc-offer-ever")).toHaveValue("95213.611737934");
  await expect(page.getByTestId("otc-market-value")).toHaveText("$100.00");
});


test("a P2P deal opens as a modal with both wallets and one confirmation", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  const deal = {
    id: "deal-1", offer_id: "offer-1", state: "delivery_pending", role: "owner",
    counterparty: "https://relay.example/actors/taker",
    terms: {
      direction: "sell", ever_amount: "100", usdt_amount: "11.889", ever_units: "100000000000", usdt_units: "11889000",
      usdt_payer: `0x${"c".repeat(40)}`, usdt_payee: eth,
      ever_payer: ever, ever_payee: `0:${"c".repeat(64)}`,
    },
    my_leg: "payout", counterparty_leg: "payment",
    my_ever: ever, counterparty_ever: `0:${"c".repeat(64)}`,
    my_confirmed: false, counterparty_confirmed: true,
    owner_confirmed: false, taker_confirmed: true,
    pay_by: "2099-01-01T00:00:00Z", payout_by: "2099-01-01T00:00:00Z",
    created_at: new Date().toISOString(), attempts: [],
  };
  await setup(page, { signedIn: true, verifiedEthereum: true, deals: [deal] });
  const modal = page.getByTestId("otc-p2p-modal");
  await expect(modal).toBeVisible();
  await expect(modal.locator(".flow .token.ever")).toHaveText("100");
  await expect(modal.locator(".flow .token.usdt")).toHaveText("11.889");
  await expect(modal.getByTestId("otc-stablecoin-destination")).toContainText("USDT recipient, ethereum");
  await modal.getByRole("button", { name: "Close window", exact: true }).click();
  await expect(modal).not.toBeVisible();
  await page.reload();
  await expect(page.getByTestId("otc-workspace")).toHaveAttribute("data-state", "connected");
  await expect(modal).not.toBeVisible();
  await page.getByRole("tab", { name: /^My orders/ }).click();
  await expect(modal).not.toBeVisible();
  const reopen = page.getByTestId("otc-open-active-deal");
  await expect(reopen).toBeVisible();
  await reopen.click();
  await expect(modal).toBeVisible();
  await expect(modal).toContainText("100");
  await expect(modal).toContainText("11.889");
  await expect(modal.getByTestId("otc-p2p-avatar-self")).toBeVisible();
  await expect(modal.getByTestId("otc-p2p-avatar-counterparty")).toBeVisible();
  await expect(modal.getByTestId("otc-p2p-confirm")).toBeEnabled();
  await expect(modal.getByTestId("otc-p2p-confirm")).toHaveText("Confirm");
  await expect(page.locator(".deals, otc-p2p-deal")).toHaveCount(0);
});

test("P2P deal details identify USDC as the ERC-20 payment leg", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  const deal = {
    id: "usdc-deal", offer_id: "usdc-offer", state: "delivery_pending", role: "owner",
    counterparty: "https://relay.example/actors/taker",
    terms: {
      direction: "sell", stablecoin: "USDC", ever_amount: "100", usdt_amount: "11.889",
      ever_units: "100000000000", usdt_units: "11889000",
      usdt_payer: `0x${"c".repeat(40)}`, usdt_payee: eth,
      ever_payer: ever, ever_payee: `0:${"c".repeat(64)}`,
    },
    my_leg: "payout", counterparty_leg: "payment",
    my_ever: ever, counterparty_ever: `0:${"c".repeat(64)}`,
    my_confirmed: false, counterparty_confirmed: true,
    owner_confirmed: false, taker_confirmed: true,
    pay_by: "2099-01-01T00:00:00Z", payout_by: "2099-01-01T00:00:00Z",
    created_at: new Date().toISOString(), attempts: [],
  };
  await setup(page, { signedIn: true, verifiedEthereum: true, deals: [deal] });
  const modal = page.getByTestId("otc-p2p-modal");
  const payment = modal.locator(".flow .token.usdt");
  await expect(payment).toHaveText("11.889");
  await expect(payment.locator("img")).toHaveAttribute("src", "/icons/assets/usdc.png");
  await expect(modal.getByTestId("otc-stablecoin-destination")).toContainText("USDC recipient, ethereum");
});

test("the delivery button names the EVER leg instead of a generic confirmation", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  const deal = {
    id: "deal-1", offer_id: "offer-1", state: "delivery_pending", role: "owner",
    counterparty: "https://relay.example/actors/taker",
    terms: {
      direction: "sell", ever_amount: "100", usdt_amount: "11.889", ever_units: "100000000000", usdt_units: "11889000",
      usdt_payer: `0x${"c".repeat(40)}`, usdt_payee: eth,
      ever_payer: ever, ever_payee: `0:${"c".repeat(64)}`,
    },
    my_leg: "payout", counterparty_leg: "payment",
    my_ever: ever, counterparty_ever: `0:${"c".repeat(64)}`,
    my_confirmed: true, counterparty_confirmed: true,
    owner_confirmed: true, taker_confirmed: true,
    fee_accrued: true,
    fee_policy: { net_units: "11889000", precision: 6 },
    pay_by: "2099-01-01T00:00:00Z", payout_by: "2099-01-01T00:00:00Z",
    created_at: new Date().toISOString(), attempts: [{ id: "fee-attempt", kind: "fee", state: "verified", reference: null, instructions: {} }],
  };
  // Auto-send is deliberately blocked so the primary action stays visible for inspection.
  await page.addInitScript(() => sessionStorage.setItem("pay3flow.otc.p2p.auto.deal-1:payout", "1"));
  await setup(page, { signedIn: true, verifiedEthereum: true, deals: [deal] });
  const modal = page.getByTestId("otc-p2p-modal");
  await expect(modal).toBeVisible();
  await expect(modal.locator(".flow .token.ever")).toHaveText("100");
  await expect(modal.getByRole("button", { name: "Send EVER", exact: true })).toBeEnabled();
});

for (const [label, rejection, expected] of [
  ["user decline", { code: 3, message: "Rejected by user", data: {}, stack: "RpcError" }, "You declined the transfer in your wallet."],
  ["wallet error", { code: 2, message: "Specified sender is not allowed", data: {}, stack: "RpcError" }, "Specified sender is not allowed"],
] as const) test(`EVER Wallet ${label} shows its real message in a P2P deal`, async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.addInitScript(() => sessionStorage.setItem("pay3flow.otc.p2p.auto.deal-1:payout", "1"));
  const recipient = `0:${"e".repeat(64)}`;
  const deal = {
    id: "deal-1", offer_id: "offer-1", state: "delivery_pending", role: "owner",
    counterparty: "https://relay.example/actors/taker",
    terms: {
      direction: "sell", ever_amount: "100", usdt_amount: "11.889", ever_units: "100000000000", usdt_units: "11889000",
      usdt_payer: `0x${"c".repeat(40)}`, usdt_payee: eth,
      ever_payer: ever, ever_payee: recipient,
    },
    my_leg: "payout", counterparty_leg: "payment",
    my_ever: ever, counterparty_ever: recipient,
    my_confirmed: true, counterparty_confirmed: true,
    owner_confirmed: true, taker_confirmed: true,
    fee_accrued: true,
    fee_policy: { net_units: "11889000", precision: 6 },
    pay_by: "2099-01-01T00:00:00Z", payout_by: "2099-01-01T00:00:00Z",
    created_at: new Date().toISOString(),
    attempts: [
      { id: "fee-attempt", kind: "fee", state: "verified", reference: null, instructions: {} },
      {
        id: "payout-attempt", kind: "payout", state: "prepared", reference: null,
        instructions: {
          leg: { chain: "everscale", sender: ever, recipient, amount: "100000000000", transfer_amount: "100000000000" },
          call: { family: "everscale", sender: ever, recipient, amount: "100000000000", bounce: false },
          submit_path: "/p2p/attempts/payout-attempt/reference",
        },
      },
    ],
  };
  await setup(page, { signedIn: true, verifiedEthereum: true, deals: [deal] });
  await page.evaluate(payload => {
    const provider = (window as any).__ever;
    const request = provider.request.bind(provider);
    provider.request = async (args: any) => {
      if (args.method === "sendMessage") throw payload;
      return request(args);
    };
  }, rejection);
  const modal = page.getByTestId("otc-p2p-modal");
  await modal.getByRole("button", { name: "Send EVER", exact: true }).click();
  await expect(modal.getByRole("alert")).toHaveText(expected);
  await expect(modal).toBeVisible();
});

for (const direction of ["sell","buy"] as const) test(`a lost ${direction} publication restores the exact draft and reuses its key after reload`, async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  const f = await setup(page, { signedIn: true, lostResponse: true });
  await setConnectedWallet(page, "evm", eth);
  await page.getByRole("group", { name: "Trade direction" }).getByRole("button", {
    name: direction === "buy" ? "Buy EVER" : "Sell EVER", exact: true,
  }).click();
  await page.getByTestId("otc-offer-ever").fill("10.000000001");
  await page.getByTestId("otc-offer-usdt").fill("1.000001");
  const publish = page.getByTestId("otc-publish-offer");
  await publish.click();
  await expect(page.getByRole("region", { name: "Create Order" }).getByRole("status")).toHaveText("Publication response lost");
  await page.reload();
  await expect(publish).toBeEnabled({ timeout: 20_000 });
  const original = f.calls.find(call => call.path === "/offers" && call.method === "POST")!;
  await expect(page.getByTestId("otc-offer-ever")).toHaveValue(original.body.ever_amount);
  await expect(page.getByTestId("otc-offer-usdt")).toHaveValue(original.body.usdt_amount);
  expect(original.body.usdt_address).toBe(eth);
  await publish.click();
  await expect(page.getByTestId("otc-public-offer")).toHaveCount(1);
  const sent = f.calls.filter(call => call.path === "/offers" && call.method === "POST");
  expect(sent).toHaveLength(2); expect(sent[0].key).toBeTruthy(); expect(sent[1].key).toBe(sent[0].key);
  expect(sent[1].body).toEqual(sent[0].body);
});

test("publication rejects zero, negative and over-cap amounts, floors extra digits, and fits an accessible 320px screen", async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 820 });
  const { calls } = await setup(page, { signedIn: true });
  await setConnectedWallet(page, "evm", eth);
  await fill(page);
  for (const value of ["0", "-10"]) {
    await page.getByTestId("otc-offer-ever").fill(value);
    await expect(page.getByTestId("otc-publish-offer")).toBeDisabled();
  }
  await page.getByTestId("otc-offer-ever").fill("1000000000001");
  await expect(page.getByTestId("otc-publish-offer")).toBeDisabled();
  await page.getByTestId("otc-offer-ever").fill("1.0000000001");
  await expect(page.getByTestId("otc-publish-offer")).toBeEnabled();
  await expect(page.locator(".priceHint")).toContainText("extra digits you typed were dropped");
  await setConnectedWallet(page, "evm", `0x${"0".repeat(40)}`);
  await expect(page.getByTestId("otc-connect-offer")).toHaveAccessibleName(/Connect Ethereum.* wallet/);
  expect(calls.filter(call => call.method === "POST" && call.path === "/offers")).toHaveLength(0);
  await setConnectedWallet(page, "evm", eth);
  await expect(page.getByTestId("otc-publish-offer")).toBeEnabled();
  await page.getByTestId("otc-publish-offer").click();
  await expect(page.getByTestId("otc-public-offer")).toHaveCount(1);
  // On mobile, publication switches tabs. Measure contrast after the new content fades in.
  await expect.poll(() => page.locator(".activityViewport > div").evaluate(node => node.getAnimations().length)).toBe(0);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  expect((await new AxeBuilder({ page }).include(".otcWorkspace").withTags(["wcag2a", "wcag2aa"]).analyze()).violations).toEqual([]);
});

test("sale publication uses the original Buy/Sell ticket, book and activity without another market screen", async ({ page }) => {
  await setup(page, { signedIn: true });
  await setConnectedWallet(page, "evm", eth);
  await useCustomPrice(page);
  await page.getByTestId("otc-offer-ever").fill("100");
  await page.getByTestId("otc-offer-usdt").fill("0.11889");
  await expect(page.getByRole("textbox", { name:"Price", exact:true })).toHaveValue("0.0011889");
  await expect(page.locator(".bridgeColumn .bridgeForm")).toBeVisible();
  await page.getByTestId("otc-publish-offer").click();
  const published = page.locator(".bookColumn .obRow");
  await expect(published).toHaveCount(1);
  await expect(published).toContainText("100");
  await expect(published).toContainText("0.11889");
  await expect(page.locator(".chartColumn .marketChart")).toHaveAttribute("data-points", "1");
  await page.setViewportSize({width:1440,height:1000});
  await expect.poll(async () => page.evaluate(() => {
    const grid=document.querySelector(".otcGrid")!.getBoundingClientRect();
    const chart=document.querySelector(".chartColumn")!.getBoundingClientRect();
    const book=document.querySelector(".bookColumn")!.getBoundingClientRect();
    const ticket=document.querySelector(".bridgeColumn")!.getBoundingClientRect();
    return Math.max(Math.abs(grid.right-chart.right), Math.abs(chart.right-ticket.right),
      Math.abs(book.top-ticket.top), Math.abs(chart.left-book.left), chart.bottom-book.top, book.right-ticket.left);
  })).toBeLessThan(1);
  await expect(page.getByRole("group", {name:"OTC mode",exact:true})).toHaveCount(0);
  await expect(page.locator(".otcGrid")).toHaveCount(1);
  await expect(page.locator(".bridgeForm")).toHaveCount(1);
  await page.locator(".bridgeForm .sideTabs").getByRole("button", { name:"Buy EVER", exact:true }).click();
  await expect(page.getByTestId("otc-publish-offer")).toBeVisible();
  await expect(page.locator("#otc-input")).toHaveAttribute("data-testid","otc-offer-ever");
  await page.locator(".bridgeForm .sideTabs").getByRole("button", { name:"Sell EVER", exact:true }).click();
  await expect(page.getByTestId("otc-offer-ever")).toHaveValue("100");
  await expect(page.getByTestId("otc-offer-usdt")).toHaveValue("0.11889");
  await expect(page.getByTestId("otc-public-offer")).toContainText("100");
  await expect(page.getByTestId("otc-public-offer")).toContainText("0.11889");
  await expect(page.locator(".bookColumn .obRow.own")).toContainText("0.11889");
});


for (const direction of ["buy","sell"] as const) test(`price and amount publish and cancel an exact ${direction} offer without silent blocking`, async ({ page }) => {
  const f=await setup(page,{signedIn:true});
  await setConnectedWallet(page, "evm", eth);
  await page.locator(".bridgeForm .sideTabs").getByRole("button",{name:direction === "buy" ? "Buy EVER" : "Sell EVER",exact:true}).click();
  await useCustomPrice(page, "0,11889");
  await page.locator("#otc-input").fill("100");
  await page.getByTestId("otc-offer-usdt").fill("11.889");
  await expect(page.getByTestId("otc-offer-ever")).toHaveValue("100");
  await expect(page.getByTestId("otc-offer-usdt")).toHaveValue("11.889");
  await expect(page.getByTestId("otc-publish-offer")).toBeEnabled();
  await page.getByTestId("otc-publish-offer").click();
  const offer=page.locator(`.bookColumn .obTable[data-side="${direction === "buy" ? "bids" : "asks"}"]`).getByTestId("otc-public-offer");
  await expect(offer).toHaveCount(1);
  await expect(offer).toContainText("0.11889");
  await expect(offer).toContainText("100");
  await expect(offer).toContainText("11.889");
  expect(f.calls.find(c=>c.path === "/offers" && c.method === "POST")?.body).toEqual({direction,stablecoin:"USDT",ever_amount:"100",usdt_amount:"11.889",usdt_address:eth,stablecoin_network:"ethereum"});
  await offer.getByTestId("otc-offer-take").click();
  await page.getByRole("button",{name:"Cancel offer",exact:true}).click();
  await expect(page.locator(".bookColumn").getByTestId("otc-public-offer")).toHaveCount(0);
  await page.getByRole("tab",{name:"History",exact:true}).click();
  await expect(page.locator(".tradeTables tbody tr[data-kind=offer]").first()).toContainText("Cancelled");
});

test("decimal commas, final totals, and price rounding remain explicit", async ({ page }) => {
  await setup(page,{signedIn:true});
  await setConnectedWallet(page, "evm", eth);
  await useCustomPrice(page, "0.123456789012");
  await page.getByTestId("otc-offer-ever").fill("1");
  await expect(page.getByTestId("otc-offer-usdt")).toHaveAttribute("placeholder", "≈ 0.123456");
  await expect(page.getByTestId("otc-offer-usdt")).toHaveValue("");
  await page.getByTestId("otc-offer-usdt").fill("1,25");
  await expect(page.getByTestId("otc-offer-price")).toHaveValue("0.123456789012");
  await expect(page.getByTestId("otc-offer-ever")).toHaveValue("1");
  await page.getByTestId("otc-offer-ever").fill("");
  await expect(page.getByTestId("otc-offer-ever")).toHaveAttribute("placeholder", "≈ 10.125000091");
  await page.getByTestId("otc-offer-ever").fill("1");
  await expect(page.getByTestId("otc-publish-offer")).toBeEnabled();
  await page.getByTestId("otc-offer-price").fill("0");
  await expect(page.getByTestId("otc-publish-offer")).toBeDisabled();
});


test("an already connected Ethereum wallet can publish without opening the picker", async ({ page }) => {
  const { calls } = await setup(page, { signedIn: true });
  await setConnectedWallet(page, "evm", eth);
  await useCustomPrice(page, "0.1");
  await page.getByTestId("otc-offer-ever").fill("100");
  await page.getByTestId("otc-offer-usdt").fill("10");
  await expect(page.getByTestId("otc-publish-offer")).toBeEnabled();
  await page.getByTestId("otc-publish-offer").click();
  await expect(page.getByTestId("otc-public-offer")).toHaveCount(1);
  await expect(page.getByRole("dialog", { name: "Connector selection" })).toHaveCount(0);
  expect(calls.find(call => call.path === "/offers" && call.method === "POST")?.body.usdt_address).toBe(eth);
});

for (const direction of ["buy","sell"] as const) test(`HEX-style ${direction} quantity keeps unit price identical in the ticket, book and chart`, async ({ page, isMobile }) => {
  const f=await setup(page,{signedIn:true});
  await setConnectedWallet(page, "evm", eth);
  await page.locator(".bridgeForm .sideTabs").getByRole("button",{name:direction === "buy" ? "Buy EVER" : "Sell EVER",exact:true}).click();
  await useCustomPrice(page, "0.205");
  await page.locator("#otc-input").fill("10");
  await page.getByTestId("otc-offer-usdt").fill("2.05");
  await expect(page.locator("#otc-input")).toHaveAttribute("data-testid","otc-offer-ever");
  await expect(page.getByTestId("otc-offer-usdt")).toHaveValue("2.05");
  await expect(page.getByTestId("otc-offer-price")).toHaveValue("0.205");
  await expect(page.locator(".marketStat.last")).toContainText("0.205 USDT / EVER");
  await page.getByTestId("otc-publish-offer").click();
  const row=page.locator(".bookColumn").getByTestId("otc-public-offer");
  await expect(row.getByTestId("otc-book-price")).toHaveText("0.205");
  await expect(row).toContainText("2.05");
  await expect(page.getByTestId("otc-chart-price")).toHaveText("0.205 $");
  await expect(page.locator(".chartColumn .marketChart")).toHaveAttribute("data-points", "1");
  expect(f.calls.find(c=>c.method === "POST" && c.path === "/offers")?.body).toEqual({direction,stablecoin:"USDT",ever_amount:"10",usdt_amount:"2.05",usdt_address:eth,stablecoin_network:"ethereum"});
  await page.reload();
  if (isMobile && direction === "sell") await page.getByRole("tab", { name: "Sell EVER", exact: true }).click();
  await expect(page.locator(".bookColumn").getByTestId("otc-book-price")).toHaveText("0.205");
  await expect(page.getByTestId("otc-chart-price")).toHaveText("0.205 $");
});

test("a cancelled publication replay is never reported as a newly published offer",async({page})=>{
  await page.emulateMedia({ reducedMotion: "reduce" });
  const f=await setup(page,{signedIn:true,cancelledReplay:true});
  await setConnectedWallet(page, "evm", eth);
  await page.getByTestId("otc-offer-ever").fill("10.000000001");
  await page.getByTestId("otc-offer-usdt").fill("1.000001");
  const publish = page.getByTestId("otc-publish-offer");
  await publish.click();
  await expect(page.getByRole("region", { name: "Create Order" }).getByRole("status")).toContainText("already cancelled or expired");
  await expect(page.getByTestId("otc-public-offer")).toHaveCount(0);
  await expect(publish).toHaveAccessibleName("Publish offer");
  await publish.click();
  await expect(page.getByTestId("otc-public-offer")).toHaveCount(1);
  const posts=f.calls.filter(c=>c.method === "POST" && c.path === "/offers");
  expect(posts).toHaveLength(2);expect(posts[0].key).not.toBe(posts[1].key);
});

test("a saved publication populates the book and chart even if the following public refresh fails",async({page})=>{
  await page.emulateMedia({ reducedMotion: "reduce" });
  await setup(page,{signedIn:true,failPublicRefresh:true});
  await setConnectedWallet(page, "evm", eth);
  await fill(page);
  await page.getByTestId("otc-publish-offer").click();
  await expect(page.getByRole("region", { name: "Create Order" }).getByRole("status")).toHaveText("Public offer refresh unavailable");
  await expect(page.locator(".bookColumn").getByTestId("otc-public-offer")).toHaveCount(1);
  await expect(page.locator(".chartColumn .marketChart")).toHaveAttribute("data-points", "1");
  await page.locator(".bookColumn").getByTestId("otc-offer-take").click();
  await page.getByRole("button",{name:"Cancel offer",exact:true}).click();
  await expect(page.locator(".bookColumn").getByTestId("otc-public-offer")).toHaveCount(0);
  await expect(page.locator(".chartColumn .marketChart")).toHaveAttribute("data-points", "1");
});

test("order rows show the owner's avatar, address and the three currencies beside the values", async ({ page, isMobile }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  const initialOffers: PublicOffer[] = ["open", "cancelled"].map((state, i) => ({
    id: `bid-${i}`, state, seller_ever: ever, seller_avatar: "/icons/assets/ever.svg",
    created_at: "2026-12-26T15:38:00Z", expires_at: "2099-01-01T00:00:00Z",
    terms: { direction: "buy", stablecoin: "USDC", ever_amount: "10000", usdt_amount: "2050", usdt_address: eth },
  }));
  await setup(page, { signedIn: true, initialOffers });
  const book = page.locator(".bookColumn");
  const row = book.locator(".obRow, tr[data-kind=offer]");
  const headers = book.locator(".obHead, thead");
  for (const tab of [isMobile ? "buy" : "trades", "orders", "history"]) {
    await page.locator(`#otc-${tab}-tab`).click();
    await expect(row).toHaveCount(1);
    await expect(headers.locator("img, small")).toHaveCount(0);
    await expect(row.getByText("You", { exact: true })).toHaveCount(0);
    const block = row.locator(".orderRoute");
    await expect(block).toHaveCount(1);
    await expect(block.locator(".obAvatar")).toBeVisible();
    await expect(block.locator(".orderValue")).toHaveCount(3);
    await expect(row.locator(".workflowArrow")).toHaveCount(0);
    await expect(row.locator(".action").getByRole("button")).toBeVisible();
    await expect(row.locator(".obAvatar")).toHaveAttribute("src", initialOffers[0].seller_avatar!);
    await expect(row.locator("code")).toHaveAttribute("title", ever);
    await expect(row.locator(".orderValue")).toHaveText(["0.205", "10,000", "2,050"]);
    const icons = row.locator(".orderValue img");
    expect(await icons.evaluateAll(nodes => nodes.map(node => node.getAttribute("alt")))).toEqual(["USDC", "EVER", "USDC"]);
    await icons.evaluateAll(async images => {
      await document.fonts.ready;
      await Promise.all(images.map(image => (image as HTMLImageElement).decode()));
    });
    for (const width of isMobile ? [390, 320, 520, 521] : [1500, 1530, 1280]) {
      await page.setViewportSize({ width, height: 900 });
      await expect.poll(() => row.evaluate(node => {
        const bounds = node.getBoundingClientRect();
        const owner = node.querySelector(".obOwner")!.getBoundingClientRect();
        const avatar = node.querySelector(".obAvatar")!.getBoundingClientRect();
        const action = node.querySelector(".action")!.getBoundingClientRect();
        const panel = node.closest(".obTable")!.getBoundingClientRect();
        const route = node.querySelector(".orderRoute")!.getBoundingClientRect();
        const price = node.querySelector(".price")!.getBoundingClientRect();
        const amount = node.querySelector(".amount")!.getBoundingClientRect();
        const total = node.querySelector(".total")!.getBoundingClientRect();
        const adjoining = owner.top > price.top
          ? owner.top === price.bottom && owner.right === action.left
          : owner.right === price.left && total.right === action.left;
        const centered = [...node.querySelectorAll(".orderValue")].every(value => {
          const cell = value.parentElement!.getBoundingClientRect();
          const content = value.getBoundingClientRect();
          return Math.abs(content.left + content.width / 2 - cell.left - cell.width / 2) < 1;
        });
        const contained = [...node.querySelectorAll(".orderValue img, .orderValue b, code, button")].every(element => {
          const rect = element.getBoundingClientRect();
          return rect.width > 0 && rect.left >= bounds.left && rect.right <= bounds.right;
        });
        return {
          inViewport: bounds.left >= 0 && bounds.right <= window.innerWidth,
          avatarLeft: avatar.left - panel.left <= 12,
          avatarCentered: Math.abs(avatar.top + avatar.height / 2 - owner.top - owner.height / 2) < 1,
          fullWidth: route.left === panel.left && route.right === panel.right,
          actionRight: Math.abs(action.right - route.right) < 2, // 1px border plus grid rounding
          adjacent: adjoining && price.right === amount.left && amount.right === total.left,
          centered, contained,
        };
      }), { message: `Expected one full-width ${tab} row with adjacent cells and centered values at ${width}px` }).toEqual({
        inViewport: true, fullWidth: true, avatarLeft: true, avatarCentered: true, actionRight: true,
        adjacent: true, centered: true, contained: true,
      });
    }
    if (tab === "orders" || tab === "history") {
      await row.getByRole("button", { name: /Details/ }).click();
      await expect(page.getByRole("dialog", { name: "Offer details" })).toBeVisible();
      await page.keyboard.press("Escape");
    }
  }
});

test("sell prices and actions have sufficient contrast on light order segments", async ({ page, isMobile }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.addInitScript(() => localStorage.setItem("pay3flow-theme", "light"));
  await setup(page, { initialOffers: (["buy", "sell"] as const).map(direction => ({
    id: direction, seller_ever: ever, state: "open", expires_at: "2099-01-01T00:00:00Z",
    terms: { direction, ever_amount: "10", usdt_amount: "1", usdt_address: eth },
  })) });
  await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
  for (const side of ["buy", "sell"]) {
    if (isMobile) await page.locator(`#otc-${side}-tab`).click();
    const table = side === "buy" ? '[data-side="bids"]' : '[data-side="asks"]';
    const action = page.locator(table).getByTestId("otc-offer-take");
    await expect(action).toHaveText(side === "buy" ? "Sell EVER" : "Buy EVER");
    await expect(action).toHaveCSS("border-radius", "7px");
    await expect(action).toHaveCSS("border-top-width", "1px");
    await expect(action).toHaveCSS("min-height", "32px");
    await action.scrollIntoViewIfNeeded();
    const scan = await new AxeBuilder({ page }).include(`${table} .obRow`).withRules(["color-contrast"]).analyze();
    expect(scan.violations).toEqual([]);
  }
});

test("the Russian action fits in the final order segment on narrow screens", async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 800 });
  await setup(page, { initialOffers: [{
    id: "bid", seller_ever: ever, state: "open", expires_at: "2099-01-01T00:00:00Z",
    terms: { direction: "buy", ever_amount: "10", usdt_amount: "1", usdt_address: eth },
  }] });
  await page.evaluate(async () => {
    const i18n = "/src/lib/i18n.ts";
    (await import(i18n)).setLocale("ru");
  });
  const action = page.getByTestId("otc-offer-take");
  await expect(action).toHaveText("Продать EVER");
  await page.evaluate(() => document.fonts.ready);
  expect(await action.evaluate(button => button.scrollWidth <= button.clientWidth)).toBe(true);
});

test("public book loads despite a failed private history, with asks ascending and bids descending",async({page,isMobile})=>{
  await page.emulateMedia({ reducedMotion: "reduce" });
  const pricesByOffer = [["ask-high", "sell", "3"], ["bid-low", "buy", "1"], ["ask-low", "sell", "2"], ["bid-high", "buy", "1.5"]] as const;
  const initialOffers = pricesByOffer.map(([id, direction, total]) => ({
    id, seller_ever: ever, state: "open", terms: { direction, ever_amount: "10", usdt_amount: total, usdt_address: eth },
    created_at: new Date().toISOString(), expires_at: "2099-01-01T00:00:00Z",
  }));
  await setup(page, { signedIn: true, failPrivateRefresh: true, initialOffers });
  await expect(page.getByRole("region", { name: "Create Order" }).getByRole("status")).toHaveText("Private offer list unavailable");
  const prices = page.locator(".bookColumn").getByTestId("otc-book-price");
  if (isMobile) {
    await expect(prices).toHaveText(["0.15", "0.1"]);
    await page.getByRole("tab", { name: "Sell EVER", exact: true }).click();
    await expect(prices).toHaveText(["0.2", "0.3"]);
  } else {
    await expect(prices).toHaveText(["0.2", "0.3", "0.15", "0.1"]);
  }
  await expect(page.locator(".chartColumn .marketChart")).toHaveAttribute("data-points", "4");
});

test("a shortfall on the funded leg warns beside the amount and still publishes", async ({ page }) => {
  const f = await setup(page, { signedIn: true, balances: { ever: "1.5", usdt: "900" } });
  await setConnectedWallet(page, "evm", eth);
  await fill(page);
  const warning = page.getByTestId("otc-shortfall-warning");
  await expect(warning).toHaveCount(1);
  await expect(page.locator("#otc-input")).toHaveClass(/shortfall/);
  await expect(page.locator("#otc-receive")).not.toHaveClass(/shortfall/);
  await expect(warning).toHaveAttribute("data-tooltip", "Not enough EVER in your wallet — available 1.5 EVER. You can still publish the offer.");
  await warning.hover();
  await expect(page.getByRole("tooltip")).toContainText("Not enough EVER in your wallet");
  await expect(page.getByTestId("otc-publish-offer")).toBeEnabled();
  await page.getByTestId("otc-publish-offer").click();
  await expect(page.getByTestId("otc-public-offer")).toHaveCount(1);
  expect(f.calls.filter(call => call.path === "/offers" && call.method === "POST")).toHaveLength(1);
});

test("selling EVER does not report a USDT shortfall", async ({ page }) => {
  await setup(page, { signedIn: true, balances: { ever: "1000", usdt: "0" } });
  await fill(page);
  await expect(page.getByTestId("otc-shortfall-warning")).toHaveCount(0);
  await expect(page.locator("#otc-input")).not.toHaveClass(/shortfall/);
  await expect(page.locator("#otc-receive")).not.toHaveClass(/shortfall/);
});

test("a buy offer warns on the USDT total and only for the verified paying wallet", async ({ page }) => {
  await setup(page, { signedIn: true, verifiedEthereum: true, balances: { ever: "1000", usdt: "2" } });
  await setConnectedWallet(page, "evm", eth);
  await page.locator(".bridgeForm .sideTabs").getByRole("button", { name: "Buy EVER", exact: true }).click();
  await page.getByTestId("otc-offer-ever").fill("100");
  await page.getByTestId("otc-offer-usdt").fill("11.889");
  const warning = page.getByTestId("otc-shortfall-warning");
  await expect(warning).toHaveCount(1);
  await expect(page.locator("#otc-receive")).toHaveClass(/shortfall/);
  await expect(page.locator("#otc-input")).not.toHaveClass(/shortfall/);
  await expect(warning).toHaveAttribute("data-tooltip", /Not enough USDT in your wallet — available 2 USDT/);
  await setConnectedWallet(page, "evm", trustEth);
  await expect(warning).toHaveCount(0);
});

test("buying EVER checks the selected network balance and its Max fills it", async ({ page }) => {
  await setup(page, {
    signedIn: true,
    verifiedEthereum: true,
    destinationAssets: [
      { symbol: "USDT", network: "ethereum", asset_id: "eth-usdt" },
      { symbol: "USDT", network: "bnb-smart-chain", asset_id: "bsc-usdt" },
    ],
    balances: {
      ever: "1000", usdt: "900",
      networks: [{ symbol: "USDT", network: "BNB Smart Chain", amount: "2" }],
    },
  });
  await setConnectedWallet(page, "evm", eth);
  await page.locator(".bridgeForm .sideTabs").getByRole("button", { name: "Buy EVER", exact: true }).click();
  await page.getByTestId("otc-offer-ever").fill("100");
  await page.getByTestId("otc-offer-usdt").fill("300");
  await expect(page.getByTestId("otc-shortfall-warning")).toHaveCount(0);

  await page.getByRole("button", { name: "Select recipient network: Ethereum (ERC-20)", exact: true }).click();
  await page.getByRole("dialog", { name: "Choose USDT network" }).getByRole("option").filter({ hasText: "BNB Smart Chain" }).click();

  const warning = page.getByTestId("otc-shortfall-warning");
  await expect(warning).toHaveCount(1);
  await expect(page.locator("#otc-receive")).toHaveClass(/shortfall/);
  await expect(warning).toHaveAttribute("data-tooltip", /Not enough USDT in your wallet — available 2 USDT/);

  await page.getByTestId("otc-stablecoin-max").click();
  await expect(page.getByTestId("otc-offer-usdt")).toHaveValue("2");
  await expect(warning).toHaveCount(0);
});

test("an amount below the server product floor is red and explained before connecting", async ({ page }) => {
  await setup(page, { minStablecoinAmount: "30" });
  await page.getByTestId("otc-offer-ever").fill("10.000000001");
  await page.getByTestId("otc-offer-usdt").fill("1.000001");
  await expect(page.locator("#otc-receive")).toHaveClass(/blocked/);
  const blocked = page.getByTestId("otc-offer-blocked");
  await expect(blocked).toHaveText("Minimum offer is 30 USDT.");
  await expect(page.getByTestId("otc-connect-offer")).toBeVisible();
  await page.getByTestId("otc-offer-usdt").fill("30");
  await expect(page.locator("#otc-receive")).not.toHaveClass(/blocked/);
  await expect(blocked).toHaveCount(0);
});

for (const [label, balances] of [["unverified", { state: "unverified" as const }], ["unavailable", { state: "unavailable" as const }], ["a failed reader", { fail: true }]] as const) test(`a balance that is ${label} warns nothing and stays out of the errors`, async ({ page }) => {
  await setup(page, { signedIn: true, balances });
  await setConnectedWallet(page, "evm", eth);
  await fill(page);
  await expect(page.getByTestId("otc-shortfall-warning")).toHaveCount(0);
  await expect(page.locator("#otc-input")).not.toHaveClass(/shortfall/);
  await expect(page.getByRole("alert")).toHaveCount(0);
  await expect(page.getByTestId("otc-publish-offer")).toBeEnabled();
});

for (const [phase, title] of [
  ["ever_underfunded", "EVER payout needs review"],
  ["intents_processing", "NEAR Intents settlement in progress"],
]) {
  test(`OTC settlement shows ${phase} without requesting a second transfer`, async ({ page }) => {
    await page.emulateMedia({ reducedMotion: "reduce" });
    const deal = {
      id: "deal-1", offer_id: "offer-1", state: "delivery_pending", role: "owner",
      counterparty: "https://relay.example/actors/taker",
      terms: {
        direction: "sell", ever_amount: "100", usdt_amount: "11.889", ever_units: "100000000000", usdt_units: "11889000",
        usdt_payer: `0x${"c".repeat(40)}`, usdt_payee: eth,
        ever_payer: ever, ever_payee: `0:${"c".repeat(64)}`,
      },
      my_leg: "payout", counterparty_leg: "payment",
      my_ever: ever, counterparty_ever: `0:${"c".repeat(64)}`,
      my_confirmed: true, counterparty_confirmed: true, owner_confirmed: true, taker_confirmed: true,
      pay_by: "2099-01-01T00:00:00Z", payout_by: "2020-01-01T00:00:00Z",
      created_at: new Date().toISOString(),
      temp_wallets: [{ role: "ever", chain: "everscale", status: "active" }],
      attempts: ["payment", "payout"].map(kind => ({ id: kind, kind, state: "verified", instructions: {} })),
      settlement_phase: phase,
    };
    await setup(page, { signedIn: true, verifiedEthereum: true, deals: [deal] });
    const modal = page.getByTestId("otc-p2p-modal");
    await expect(modal).toBeVisible();
    await expect(modal).toContainText(title);
    await expect(modal).toContainText("Do not send again");
    await expect(modal).not.toContainText("EVER delivered");
    await expect(modal).not.toContainText("You can still complete this transfer");
    await expect(modal.getByTestId("otc-p2p-confirm")).toHaveCount(0);
  });
}

test("background deposits publish after finality and mirror only the selected ask", async ({ page, browser, isMobile }) => {
  test.setTimeout(75_000);
  const review = async (target: Page, step: string) => {
    if (isMobile || !process.env.OTC_SCREENSHOTS) return;
    await target.evaluate(() => document.fonts.ready);
    await target.screenshot({ path: `../docs/screenshots/otc-background/${step}.png`, fullPage: true, animations: "disabled" });
  };
  if (!isMobile) await page.setViewportSize({ width: 1600, height: 1100 });
  const book: PublicOffer[] = ["sell","buy","sell","buy"].map((direction,i) => ({
    id: `order-${i}`, seller_ever: "0:" + ["e","c","4","d"][i].repeat(64), state:"open",
    created_at: new Date(Date.now() - (i+1)*3600000).toISOString(), expires_at: "2099-01-01T00:00:00Z",
    terms: { background: true, direction: direction as "sell" | "buy", ever_amount: ["18000","12000","5500","7200"][i],
      usdt_amount: ["19.8","12","6.6","6.84"][i], stablecoin:"USDT", stablecoin_network:"ethereum", usdt_address: trustEth },
  }));
  const common = { signedIn: true, verifiedEthereum: true, deals: [], destinationAssets: [
    { symbol: "USDT", network: "ethereum", asset_id: "eth-usdt" },
    { symbol: "USDT", network: "near", asset_id: "near-usdt" },
  ] };
  // Hold the mock wallet open so we can inspect the form before approving.
  const openWallet = async (target: Page, method: "sendMessage" | "eth_sendTransaction") => {
    await target.evaluate(() => {
      const fixture = window as any;
      fixture.walletConfirmation = new Promise(resolve => { fixture.approveTransfer = resolve; });
    });
    const form = target.locator("#otc-bridge .bridgeForm");
    const amount = await target.getByTestId("otc-offer-ever").inputValue();
    const button = form.getByTestId("otc-publish-offer");
    await button.click();
    await expect.poll(() => target.evaluate(name => {
      const fixture = window as any;
      return [...fixture.everCalls, ...fixture.evmCalls].filter(call => call === name).length;
    }, method), { timeout: 15000 }).toBe(1);
    await expect(button).toBeDisabled();
    await expect(form.getByTestId("otc-offer-ever")).toHaveValue(amount);
    await expect(target.getByTestId("otc-funding")).toHaveCount(0);
    await expect(target.getByText("Deposit details", { exact: true })).toHaveCount(0);
    await expect(target.getByTestId("otc-send-deposit")).toHaveCount(0);
    await expect(target.getByText("Review deposit", { exact: true })).toHaveCount(0);
  };
  const seller: FundingFixture = { book };
  await page.emulateMedia({ reducedMotion: "reduce" });
  const first = await setup(page, { ...common, funding: seller });
  await setConnectedWallet(page, "near", "seller.near");
  const selectNetwork = async (target: Page, name: string) => {
    await target.locator(".bridgeForm .networkButton").click();
    await target.getByRole("dialog", { name: "Choose USDT network" }).getByRole("option").filter({ hasText: name }).click();
  };
  await review(page, "00-after");
  await selectNetwork(page, "NEAR");
  await page.getByTestId("otc-offer-ever").fill("10000");
  await page.getByTestId("otc-offer-usdt").fill("10.5");
  await expect(page.getByTestId("otc-publish-offer")).toHaveText(/Create order/);
  await review(page, "01-sell");
  await openWallet(page, "sendMessage");
  await review(page, "02-ever-deposit");
  await page.evaluate(() => (window as any).approveTransfer());
  await expect(page.getByTestId("otc-funding")).toContainText("Waiting for confirmation", {timeout: 15000});
  await expect(page.getByTestId("otc-funding")).toContainText("10000.05 EVER");
  expect(first.calls.find(c => c.path.endsWith("/reference"))?.body.reference).toBe("8".repeat(64));
  expect(book).toHaveLength(4);
  await review(page, "03-confirming");
  const sale = seller.order;
  sale.state = "open";
  book.push({ id: sale.id, seller_ever: ever, terms: sale.terms, state: "open", created_at: new Date().toISOString(), expires_at: sale.expires_at });
  await expect(page.getByTestId("otc-funding")).toContainText("Order in the book", {timeout: 10000});
  await review(page, "04-open");
  await page.close();

  const buyer: FundingFixture = { buyer: true, book, lostReference: true };
  const second = await browser.newPage({ viewport: isMobile ? {width: 412,height: 915} : {width: 1600,height: 1100} });
  try {
    await second.emulateMedia({ reducedMotion: "reduce" });
    const {calls} = await setup(second, { ...common, funding: buyer });
    if (isMobile) await second.locator("#otc-sell-tab").click();
    await setConnectedWallet(second, "evm", eth);
    const line = second.locator(".obRow").filter({hasText: "10,000"});
    await expect(line.getByTestId("otc-offer-take")).toHaveText("Buy EVER");
    await review(second, "05-buyer");
    await line.getByTestId("otc-offer-take").click();
    await expect(second.getByTestId("otc-mirror")).toContainText(sale.id.slice(0,8));
    await expect(second.getByTestId("otc-offer-ever")).toHaveValue("10000");
    await expect(second.getByTestId("otc-offer-usdt")).toHaveValue("10.5");
    await expect(second.getByTestId("otc-offer-ever")).not.toBeEditable();
    await expect(second.locator(".bridgeForm .networkButton")).toContainText("NEAR");
    await expect(second.getByRole("dialog")).toHaveCount(0);
    await review(second, "06-mirror");
    await selectNetwork(second, "Ethereum");
    await expect(second.locator("body")).not.toContainText("Total including fees");
    await review(second, "07-network");
    await openWallet(second, "eth_sendTransaction");
    expect(calls.find(c => c.path === "/offers/funding")?.body).toMatchObject({
      target_id: sale.id, offer: {direction:"buy", stablecoin_network:"ethereum", ever_amount:"10000", usdt_amount:"10.5"},
    });
    await review(second, "08-usdt-deposit");
    await second.evaluate(() => (window as any).approveTransfer());
    await expect.poll(() => calls.filter(c => c.path.endsWith("/reference")).length, {timeout: 15000}).toBe(2);
    expect(await second.evaluate(() => (window as any).evmCalls.filter((m: string) => m === "eth_sendTransaction"))).toHaveLength(1);
    await second.reload();
    await expect(second.getByTestId("otc-funding")).toContainText("Waiting for confirmation");
    await expect(second.getByTestId("otc-funding")).toContainText("10.915 USDT");
    await expect(second.getByTestId("otc-offer-ever")).toHaveValue("10000");
    expect(await second.evaluate(() => (window as any).evmCalls)).not.toContain("eth_sendTransaction");
    await expect(second.getByTestId("otc-send-deposit")).toHaveCount(0);
    await review(second, "09-confirming");
    book.find(o => o.id === sale.id)!.state = "taken";
    buyer.order.state = "taken";
    await expect(second.getByTestId("otc-funding")).toContainText("Matched", {timeout: 10000});
    await expect(line).toHaveCount(0);
    await review(second, "10-matched");
    buyer.order.state = "settled";
    await expect(second.getByTestId("otc-funding")).toContainText("Trade settled", {timeout: 10000});
    await review(second, "11-settled");
    await second.getByRole("button", {name: "New order"}).click();
    if (isMobile) await second.locator("#otc-buy-tab").click();
    await second.locator(".obRow").filter({hasText: "12,000"}).getByTestId("otc-offer-take").click();
    await expect(second.getByTestId("otc-mirror")).toContainText("order-1");
    await expect(second.getByTestId("otc-offer-ever")).toHaveValue("12000");
    await expect(second.locator(".sideTabs").getByRole("button",{name:"Sell EVER"})).toHaveAttribute("aria-pressed","true");
    await review(second, "12-sell-mirror");
    expect([...first.calls,...calls].filter(c => c.path.endsWith("/accept") || c.path === "/offers" && c.method === "POST")).toHaveLength(0);
  } finally { await second.close(); }
});

test("reloading during a wallet request recovers the deposit without signing twice", async ({ page }) => {
  const { calls } = await setup(page, { signedIn: true, verifiedEthereum: true, funding: { book: [] } });
  await setConnectedWallet(page, "evm", eth);
  await page.getByTestId("otc-offer-ever").fill("10000");
  await page.getByTestId("otc-offer-usdt").fill("10.5");
  await page.evaluate(() => { (window as any).walletConfirmation = new Promise(() => {}); });
  await page.getByTestId("otc-publish-offer").click();
  await expect.poll(() => page.evaluate(() => (window as any).everCalls)).toContain("sendMessage");
  await page.reload();
  await expect(page.getByTestId("otc-funding")).toContainText("Checking transfer");
  await expect(page.getByTestId("otc-publish-offer")).toBeDisabled();
  await page.getByPlaceholder("Transaction hash").fill("8".repeat(64));
  await page.getByRole("button", { name: "Track transfer" }).click();
  await expect(page.getByTestId("otc-funding")).toContainText("Waiting for confirmation");
  expect(calls.filter(c => c.path === "/offers/funding")).toHaveLength(1);
  expect(calls.filter(c => c.path.endsWith("/reference"))).toHaveLength(1);
  expect(await page.evaluate(() => (window as any).everCalls)).not.toContain("sendMessage");
});

test("My orders opens the buyer's funded mirror without a live deal or another transfer", async ({ page }) => {
  const bid = "buyer-deposit";
  const terms = { background: true, direction: "buy", stablecoin: "USDT", ever_amount: "10000", usdt_amount: "10.5" };
  const funding: FundingFixture = { buyer: true, book: [], order: {
    id: bid, terms, state: "taken", target_id: "sale",
    attempt: { id: "payment", state: "verified", instructions: {
      leg: { chain: "ethereum", amount: "10815000", transfer_amount: "10815000", recipient: eth },
    } },
  } };
  const deal = {
    id: "deal", offer_id: "sale", state: "delivery_pending", role: "taker", counterparty: "seller",
    terms: { ...terms, direction: "sell", mirror_offer_id: bid, ever_payer: ever },
    my_leg: "payment", counterparty_leg: "payout", my_confirmed: true, counterparty_confirmed: true,
    created_at: new Date().toISOString(), attempts: [],
  };
  await setup(page, { signedIn: true, verifiedEthereum: true, funding, deals: [deal] });
  await page.locator("#otc-orders-tab").click();
  await expect(page.getByTestId("otc-active-deal-row")).toContainText("Settling");
  await expect(page.getByTestId("otc-active-deal-row")).toHaveAttribute("data-direction", "buy");
  const active = page.getByTestId("otc-active-deal-row");
  await expect(active.locator("code")).toHaveAttribute("title", ever);
  await expect(active.getByRole("img", { name: "USDT" })).toHaveCount(2);
  await expect(active.getByRole("img", { name: "EVER" })).toHaveCount(1);
  await page.getByTestId("otc-open-active-deal").click();
  await expect(page.getByTestId("otc-funding")).toContainText("Matched");
  await expect(page.getByTestId("otc-p2p-modal")).toBeHidden();
  await expect(page.getByTestId("otc-send-deposit")).toHaveCount(0);
});

test("TON and Everscale AML badges use distinct native addresses and individual scores", async ({ page, isMobile }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await setup(page, { initialOffers: [{
    id: "ton-bid", seller_ever: ever, state: "open", expires_at: "2099-01-01T00:00:00Z",
    terms: { direction: "buy", ever_amount: "10", usdt_amount: "1", stablecoin_network: "ton",
      usdt_address: "0:b83d6c42b9c83e8ec0c80fa8c7aef6841502f4098f4ddcdab88e92d20576a7a2" },
    ever_aml_score: 4, stablecoin_aml_score: 9,
  }] });
  const badges = page.getByTestId("otc-public-offer").locator(".aml");
  await expect(badges.first()).toHaveAccessibleName(new RegExp(`Everscale · ${ever} · AML 4/10`));
  const ton = badges.nth(1);
  await ton.scrollIntoViewIfNeeded();
  if (isMobile) await ton.tap();
  else await ton.hover();
  const tooltip = page.getByRole("tooltip");
  await expect(tooltip).toContainText("TON · UQC4PWxCucg-jsDID6jHrvaEFQL0CY9N3Nq4jpLSBXanotqc · AML 9/10");
  await expect(tooltip).toContainText("AML data is indicative and may be inaccurate.");
});

test("AML shows two wallet assessments without blocking the order or connection", async ({ page, isMobile }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await setup(page, { initialOffers: [{
    id: "near-bid", seller_ever: ever, state: "open", expires_at: "2099-01-01T00:00:00Z",
    terms: { direction: "buy", ever_amount: "10", usdt_amount: "1", usdt_address: "alice.near", stablecoin_network: "near" },
    ever_aml_score: 3, stablecoin_aml_score: 7,
  }] });
  const row = page.getByTestId("otc-public-offer");
  await expect(row).toBeVisible();
  await row.scrollIntoViewIfNeeded();
  await page.evaluate(() => document.fonts.ready);
  const badges = row.locator(".aml");
  await expect(badges).toHaveText(["D", "M"]);
  const tooltip = page.getByRole("tooltip");
  for (const [index, name, icon, score] of [
    [0, "Everscale · " + ever, "ever.svg", "3/10 · Danger"],
    [1, "NEAR · alice.near", "near.png", "7/10 · Mistrust"],
  ] as const) {
    const badge = badges.nth(index);
    if (isMobile) await badge.tap();
    else await badge.hover();
    await expect(tooltip).toContainText(name);
    await expect(tooltip).toContainText(score);
    await expect(tooltip).toContainText("Higher scores indicate a safer wallet.");
    await expect(tooltip).toContainText("AML data is indicative and may be inaccurate.");
    await expect(tooltip.locator("img")).toHaveAttribute("src", "/icons/assets/" + icon);
  }
  if (isMobile) {
    await page.setViewportSize({ width: 320, height: 700 });
    const owner = row.locator(".obOwner");
    expect(await owner.evaluate(node => node.scrollWidth <= node.clientWidth)).toBe(true);
    await expect(owner.locator("code")).toBeVisible();
  }
  await expect(row.getByTestId("otc-offer-take")).toBeEnabled();
  let score = 0;
  const lookups: unknown[] = [];
  await page.route("**/api/otc/wallet/aml", route => {
    const body = route.request().postDataJSON();
    lookups.push(body);
    return route.fulfill({ json: { ...body, aml_score: score } });
  });
  await setConnectedWallet(page, "near", "alice.near");
  await expect.poll(() => lookups.length).toBeGreaterThan(0);
  expect(lookups[0]).toEqual({ network: "near", address: "alice.near" });
  await page.getByRole("button", { name: "Wallets (1)" }).click();
  const wallet = page.locator(".walletChoice.connected");
  await expect(wallet.locator(".spinner")).toBeVisible();
  await expect(wallet.getByRole("button", { name: /Disconnect NEAR/ })).toBeEnabled();
  score = 8;
  await expect(wallet.locator(".aml")).toHaveText("S", { timeout: 8000 });
  const accent = await page.evaluate(() => {
    const probe = document.createElement("span");
    probe.style.color = "var(--color-accent)";
    document.body.append(probe);
    const color = getComputedStyle(probe).color;
    probe.remove();
    return color;
  });
  await expect(wallet.locator(".aml span")).toHaveCSS("background-color", accent);
  await expect(wallet.locator(".aml span")).toHaveCSS("color", "rgb(21, 32, 22)");
  await wallet.locator(".aml").focus();
  await expect(wallet.locator(".aml")).toHaveAccessibleName(/alice.near.*8\/10 · Safe/);
  score = 1;
  await setConnectedWallet(page, "near", "bob.near");
  await expect(wallet.locator(".aml")).toHaveAccessibleName(/bob.near.*1\/10 · Danger/);
  const requests = lookups.length;
  await setConnectedWallet(page, "near", "alice.near");
  await expect(wallet.locator(".aml")).toHaveText("S");
  expect(lookups).toHaveLength(requests);
});

const qrReader = "9dd83cb1-3f08-4ebd-a7cf-17cd7cd66121";
const qrWriter = "58b98879-655b-45fa-9181-bc6988aa822a";

async function cameraQr(page: Page, image: Buffer) {
  await page.addInitScript(base64 => {
    Object.defineProperty(navigator, "mediaDevices", { value: {
      async getUserMedia() {
        const qr = new Image();
        qr.src = "data:image/png;base64," + base64;
        await qr.decode();
        const canvas = document.createElement("canvas");
        canvas.width = qr.width;
        canvas.height = qr.height;
        const stream = canvas.captureStream(5);
        (window as any).camera = stream.getVideoTracks()[0];
        canvas.getContext("2d")!.drawImage(qr, 0, 0);
        return stream;
      }
    } });
  }, image.toString("base64"));
}

async function pasteQr(input: Locator, image: Buffer) {
  await input.evaluate((el, base64) => {
    const transfer = new DataTransfer();
    transfer.items.add(new File([Uint8Array.from(atob(base64), c => c.charCodeAt(0))], "scan.png", { type: "image/png" }));
    el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: transfer, bubbles: true, cancelable: true }));
  }, image.toString("base64"));
}

async function decodeQr(page: Page, code: Locator) {
  const image = await code.screenshot();
  await page.addScriptTag({ path: "node_modules/jsqr/dist/jsQR.js" });
  return page.evaluate(async base64 => {
    const qr = new Image();
    qr.src = "data:image/png;base64," + base64;
    await qr.decode();
    const canvas = document.createElement("canvas");
    canvas.width = qr.width;
    canvas.height = qr.height;
    const ctx = canvas.getContext("2d")!;
    ctx.drawImage(qr, 0, 0);
    return (window as any).jsQR(ctx.getImageData(0, 0, qr.width, qr.height).data, qr.width, qr.height)?.data;
  }, image.toString("base64"));
}

async function scanWithPhone(page: Page, code: Locator, fragment: string, address: string) {
  let suggested: string | null = null;
  await page.route("**/api/otc/wallet/qr", route => {
    const body = route.request().postDataJSON();
    if (body.action === "start") return route.fallback();
    expect(body).toEqual({ action: "read", reader: qrReader });
    return route.fulfill({ json: { address: suggested } });
  });
  const link = await decodeQr(page, code);
  expect(link).toBe(new URL("/otc/receive#" + fragment + "/" + qrWriter, page.url()).href);
  const phone = await page.context().newPage();
  await phone.addInitScript(() => Object.defineProperty(navigator, "mediaDevices", { value: undefined }));
  await phone.route("**/api/otc/wallet/qr", route => {
    const body = route.request().postDataJSON();
    expect(body).toEqual({ action: "send", writer: qrWriter, network: fragment, address });
    suggested = body.address;
    return route.fulfill({ json: { sent: true } });
  });
  await phone.goto(link);
  return phone;
}

async function emptyQrAboveInput(dialog: Locator) {
  const code = dialog.getByTestId("phone-qr").getByTestId("address-qr");
  await expect(code).toBeVisible();
  await expect(dialog.getByText("Open image")).toHaveCount(0);
  const field = dialog.getByRole("textbox");
  await expect(field).toHaveValue("");
  const box = (await code.boundingBox())!;
  expect(box.y + box.height).toBeLessThan((await field.boundingBox())!.y);
  return code;
}

async function qrAmounts(page: Page) {
  await page.getByTestId("otc-offer-ever").fill("10000");
  await page.getByTestId("otc-offer-usdt").fill("10.5");
}

async function qrScreenshot(page: Page, name: string, mobile: boolean) {
  if (!process.env.OTC_QR_SHOTS || mobile) return;
  await page.evaluate(() => document.fonts.ready);
  await page.screenshot({ path: `../docs/screenshots/otc-qr/${name}.png`, animations: "disabled" });
}

test("without QR funding the old wallet connection gate remains", async ({ page, isMobile }) => {
  await setup(page, { funding: { book: [] } });
  await qrAmounts(page);
  await expect(page.getByTestId("otc-connect-offer")).toHaveText(/Connect EVER Wallet/);
  await qrScreenshot(page, "before", isMobile);
});

for (const buy of [false, true]) {
  test(`guest QR ${buy ? "buy" : "sell"} copies the full address, resumes and requires a reviewed payout`, async ({ page, isMobile }) => {
    const funding: FundingFixture = { qr: true, buyer: buy, book: [] };
    const { calls } = await setup(page, { funding });
    if (buy) await page.locator(".bridgeForm .sideTabs").getByRole("button", { name: "Buy EVER" }).click();
    await setConnectedWallet(page, "evm", "");
    await qrAmounts(page);
    await page.getByTestId("otc-publish-offer").click();
    const dialog = page.getByTestId("otc-qr");
    await expect(dialog).toContainText(buy ? "10.915 USDT" : "10000.05 EVER");
    const offer = calls.find(call => call.path === "/offers/funding")!.body;
    expect(offer.qr).toEqual({ deposit: true, ever_address: "" });
    expect(offer.offer.payment_walletconnect).toBeUndefined();
    expect(calls.filter(call => call.path === "/session/guest")).toHaveLength(1);
    const full = funding.order.attempt.instructions.leg.recipient;
    await expect(dialog.locator("code")).not.toHaveText(full);
    await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
    await dialog.getByTestId("qr-copy").click();
    expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(full);
    await expect(dialog.getByTestId("address-qr").locator("img")).toHaveCount(2);
    const png = await dialog.getByTestId("address-qr").screenshot();
    await qrScreenshot(page, buy ? "buy" : "sell", isMobile);
    await dialog.getByRole("button", { name: "I’ve sent the transfer" }).click();
    await expect(dialog.getByRole("textbox")).toBeVisible();
    await page.reload();
    await expect(dialog.getByRole("textbox")).toBeVisible();
    await expect(dialog.getByRole("alert")).toContainText("Camera unavailable");
    await emptyQrAboveInput(dialog);
    // Decode an actual rendered code. This one is for the opposite network.
    await pasteQr(dialog.getByRole("textbox"), png);
    await expect(dialog.getByRole("textbox")).toHaveValue(full);
    await expect(dialog.getByRole("button", { name: "Confirm address" })).toBeDisabled();
    await dialog.getByRole("textbox").fill(buy ? ever : eth);
    const preview = dialog.getByTestId("address-qr");
    await expect(preview.getByAltText(buy ? "EVER" : "USDT", { exact: true })).toBeVisible();
    await expect(preview.getByAltText(buy ? "Everscale" : "Ethereum")).toBeVisible();
    expect(calls.some(call => call.path.endsWith("/address"))).toBe(false);
    await dialog.getByRole("button", { name: "Confirm address" }).click();
    await expect(dialog).toHaveCount(0);
    expect(calls.find(call => call.path.endsWith("/address"))?.body).toEqual(
      buy ? { network: "everscale", address: ever } : { network: "ethereum", address: eth });
    expect(calls.filter(call => call.path === "/offers/funding")).toHaveLength(1);
    expect(calls.some(call => call.path.endsWith("/reference"))).toBe(false);
  });

  for (const connected of ["ever", "stable", "both"]) {
    test(`QR ${buy ? "buy" : "sell"} with ${connected} connected asks only for the missing leg`, async ({ page }) => {
      const funding: FundingFixture = { qr: true, buyer: buy, book: [] };
      const { calls } = await setup(page, { funding, signedIn: connected !== "stable", verifiedEthereum: connected === "both" });
      if (buy) await page.locator(".bridgeForm .sideTabs").getByRole("button", { name: "Buy EVER" }).click();
      await setConnectedWallet(page, "evm", connected === "ever" ? "" : eth);
      if (connected !== "stable") await setConnectedWallet(page, "everscale", buy ? "0:" + "f".repeat(64) : ever);
      await qrAmounts(page);
      await page.getByTestId("otc-publish-offer").click();
      const dialog = page.getByTestId("otc-qr");
      if (connected === "stable") {
        await expect.poll(() => calls.filter(call => call.path === "/session/proof")).toHaveLength(1);
        expect(calls.some(call => call.path === "/session/guest")).toBe(false);
      }
      const direct = connected === "both" || connected === (buy ? "stable" : "ever");
      if (direct) {
        await expect.poll(() => calls.filter(call => call.path.endsWith("/reference")).length).toBe(1);
        await expect(page.getByTestId("otc-funding")).toBeVisible();
        if (connected === "both") {
          await expect(dialog).toHaveCount(0);
          await expect(page.getByTestId("address-qr")).toHaveCount(0);
        } else await emptyQrAboveInput(dialog);
      } else {
        await expect(dialog.getByTestId("address-qr")).toBeVisible();
        await dialog.getByRole("button", { name: "I’ve sent the transfer" }).click();
        await expect(dialog).toHaveCount(0);
        expect(calls.some(call => call.path.endsWith("/reference"))).toBe(false);
      }
    });
  }
}

test("sharing a payout address is separate from wallet connection and still checks AML", async ({ page, isMobile }) => {
  if (process.env.OTC_QR_SHOTS) await page.emulateMedia({ reducedMotion: "reduce" });
  const { calls } = await setup(page, { funding: { qr: true, book: [] } });
  await page.locator('[aria-controls="wallet-connections"]').click();
  const picker = page.locator("#wallet-connections");
  await expect(picker.getByRole("button", { name: /QR/ })).toHaveCount(0);
  await picker.getByRole("button", { name: "Connect Everscale wallet" }).click();
  await expect(picker.getByRole("button", { name: "Connect with EVER Wallet" })).toBeVisible();
  await expect(picker.getByRole("button", { name: "Connect with QR code" })).toHaveCount(0);
  await picker.getByRole("button", { name: "Share payout address only" }).click();
  await expect(picker.getByRole("textbox")).toHaveCount(0);
  await expect(picker.locator("video")).toHaveCount(0);
  await expect(picker.getByRole("button", { name: "Use for payouts" })).toHaveCount(0);
  const code = picker.getByTestId("address-qr");
  await expect(code.locator("img")).toHaveCount(1);
  await expect(code.getByAltText("Everscale")).toBeVisible();
  await qrScreenshot(page, "wallet-qr", isMobile);
  const phone = await scanWithPhone(page, code, "everscale", ever);
  await phone.getByRole("textbox").fill(ever);
  await phone.getByRole("button", { name: "Share address" }).click();
  await expect(phone.getByRole("status")).toContainText("confirm");
  await phone.close();
  await expect(picker).toHaveCount(0);
  await expect.poll(() => calls.some(c => c.path === "/wallet/aml" && c.body.address === ever)).toBe(true);
  expect(calls.some(c => c.path.startsWith("/session"))).toBe(false);
  await page.locator('[aria-controls="wallet-connections"]').click();
  await expect(picker.getByRole("button", { name: "Remove payout address" })).toBeVisible();
  await page.keyboard.press("Escape");
  await page.locator(".bridgeForm .sideTabs").getByRole("button", { name: "Buy EVER" }).click();
  await setConnectedWallet(page, "evm", "");
  await qrAmounts(page);
  await page.getByTestId("otc-publish-offer").click();
  const modal = page.getByTestId("otc-qr");
  await modal.getByText("I’ve sent the transfer").click();
  await expect(modal.getByRole("textbox")).toHaveValue(ever);
  await expect(modal.getByTestId("address-qr")).toBeVisible();
  await expect(modal.locator("video")).toHaveCount(0);
  await expect(modal.getByText(/Camera unavailable/)).toHaveCount(0);
  await modal.getByRole("textbox").clear();
  await emptyQrAboveInput(modal);
});

test("legacy connect links cannot request a browser wallet or forward a public address", async ({ page }) => {
  const { calls } = await setup(page, { funding: { qr: true, book: [] } });
  await page.goto("/otc/receive#connect/everscale/" + qrWriter);
  await expect(page.getByRole("alert")).toContainText("Scan a new code");
  await expect(page.getByRole("button", { name: "Connect wallet" })).toHaveCount(0);
  await expect(page.getByRole("textbox")).toHaveCount(0);
  expect(await page.evaluate(() => (window as any).everCalls)).toEqual([]);
  expect(calls.some(c => c.path === "/wallet/qr" || c.path === "/wallet/aml")).toBe(false);
});

test("the empty payout opens the QR scanner immediately and waits for address confirmation", async ({ page }) => {
  const { calls } = await setup(page, { funding: { qr: true, buyer: true, book: [] } });
  await page.locator(".bridgeForm .sideTabs").getByRole("button", { name: "Buy EVER" }).click();
  await setConnectedWallet(page, "evm", "");
  await qrAmounts(page);
  await page.getByTestId("otc-publish-offer").click();
  const modal = page.getByTestId("otc-qr");
  await modal.getByText("I’ve sent the transfer").click();
  // Reload the order without saving the address, using its QR as a camera feed.
  await modal.getByRole("textbox").fill(ever);
  const image = await modal.getByTestId("address-qr").screenshot();
  await cameraQr(page, image);
  await page.reload();
  await expect(modal.getByRole("textbox")).toHaveValue(ever);
  expect(await page.evaluate(() => (window as any).camera.readyState)).toBe("ended");
  await expect(modal.getByTestId("address-qr")).toBeVisible();
  expect(calls.some(call => call.path.endsWith("/address"))).toBe(false);
  await modal.getByText("Confirm address").click();
  await expect(modal).toHaveCount(0);
});

test("TON QR starts a TON Connect DApp request with this site's manifest", async ({ page, isMobile }) => {
  // Use the real SDK with its bundled registry and no live bridge.
  await page.route(/^https:\/\//, route => route.abort());
  const { calls } = await setup(page, { funding: { qr: true, book: [] } });
  await page.locator('[aria-controls="wallet-connections"]').click();
  const picker = page.locator("#wallet-connections");
  await picker.getByRole("button", { name: "Connect TON wallet" }).click();
  await picker.getByRole("button", { name: "Connect with QR code" }).click();
  const pairing = picker.getByTestId("wallet-pairing");
  const code = pairing.getByTestId("address-qr");
  await expect(code).toBeVisible();
  await expect(page.locator("[data-tc-wallets-modal-universal-mobile], [data-tc-wallets-modal-universal-desktop]")).toHaveCount(0);
  const uri = new URL(await decodeQr(page, code));
  expect(uri.protocol).toBe("tc:");
  expect(uri.searchParams.get("id")).toMatch(/^[a-f0-9]{64}$/);
  const request = JSON.parse(uri.searchParams.get("r")!);
  expect(request.manifestUrl).toBe(new URL("/tonconnect-manifest.json", page.url()).href);
  expect(request.items).toContainEqual({ name: "ton_addr", network: "-239" });
  if (isMobile) {
    await expect(pairing.getByRole("link", { name: "Open in Tonkeeper" })).toHaveAttribute("href", uri.href.replace("tc://", "tonkeeper-tc://"));
    await page.evaluate(() => document.dispatchEvent(new Event("visibilitychange")));
    await expect(code).toBeVisible();
  }
  await picker.getByRole("button", { name: "Back to wallets" }).click();
  await expect(code).toHaveCount(0);
  await picker.getByRole("button", { name: isMobile ? "Connect with Mobile wallet apps" : "Connect with QR code" }).click();
  await expect(code).toBeVisible();
  expect(new URL(await decodeQr(page, code)).searchParams.get("id")).not.toBe(uri.searchParams.get("id"));
  expect(calls.some(c => c.path === "/wallet/qr" || c.path === "/wallet/aml")).toBe(false);
});

test("TON QR pairs through the scanned session after a declined attempt and disconnects the wallet", async ({ page }) => {
  // Keep the real SDK and EventSource. Deliver wallet events to the bridge
  // subscription matching the session ID scanned from Pay3Flow's QR.
  const subscriptions = new Map<string, Route>();
  const headers = { "access-control-allow-origin": "*" };
  await page.route(/^https:\/\//, route => {
    const req = route.request();
    const params = new URL(req.url()).searchParams;
    const id = params.get("client_id");
    if (req.resourceType() === "eventsource" && id && !subscriptions.has(id)) {
      if (process.env.DEBUG_TON_QR) console.debug("TON bridge subscribed", subscriptions.size + 1);
      subscriptions.set(id, route);
      return;
    }
    if (params.get("topic") === "disconnect") return route.fulfill({ headers, json: {} });
    return route.abort();
  });
  const { calls } = await setup(page, { funding: { qr: true, book: [] } });
  await page.locator('[aria-controls="wallet-connections"]').click();
  const picker = page.locator("#wallet-connections");
  await picker.getByRole("button", { name: "Connect TON wallet" }).click();
  const qr = picker.getByRole("button", { name: "Connect with QR code" });
  const wallet = new SessionCrypto();
  const address = "0:" + "7".repeat(64);
  let session = "";
  for (const approve of [false, true]) {
    await qr.click();
    const uri = new URL(await decodeQr(page, picker.getByTestId("wallet-pairing").getByTestId("address-qr")));
    const id = uri.searchParams.get("id")!;
    expect(id).toMatch(/^[a-f0-9]{64}$/);
    expect(id).not.toBe(session);
    session = id;
    await expect.poll(() => subscriptions.has(id)).toBe(true);
    expect(calls.some(c => c.path === "/wallet/aml")).toBe(false);
    const event: ConnectEvent = approve ? {
      event: "connect", id: 2, payload: {
        device: { platform: "android", appName: "tonkeeper", appVersion: "1", maxProtocolVersion: 2, features: [{ name: "SendTransaction", maxMessages: 4 }] },
        items: [{ name: "ton_addr", address, network: "-239", publicKey: "33".repeat(32), walletStateInit: "" }],
      },
    } : { event: "connect_error", id: 1, payload: { code: 300, message: "Declined" } };
    const message = Base64.encode(wallet.encrypt(JSON.stringify(event), hexToByteArray(id)));
    await subscriptions.get(id)!.fulfill({
      headers, contentType: "text/event-stream",
      body: `id: ${event.id}\ndata: ${JSON.stringify({ from: wallet.sessionId, message })}\n\n`,
    });
    if (!approve) await expect(qr).toBeEnabled();
  }
  await expect.poll(() => calls.find(c => c.path === "/wallet/aml")?.body).toMatchObject({ network: "ton", address });
  const sent = page.waitForRequest(req => req.method() === "POST" && new URL(req.url()).searchParams.get("topic") === "disconnect");
  await picker.getByRole("button", { name: "Disconnect TON wallet" }).click();
  const disconnect = await sent;
  const params = new URL(disconnect.url()).searchParams;
  expect(params.get("client_id")).toBe(session);
  expect(params.get("to")).toBe(wallet.sessionId);
  const request = wallet.decrypt(Base64.decode(disconnect.postData()!).toUint8Array(), hexToByteArray(session));
  expect(JSON.parse(request)).toMatchObject({ method: "disconnect", params: [] });
  await expect(picker.getByRole("button", { name: "Connect TON wallet" })).toBeVisible();
  expect(calls.some(c => c.path === "/wallet/qr")).toBe(false);
});

test("NEAR QR encodes HERE's authentication request for this host without adding a key", async ({ page, isMobile }) => {
  let id = "";
  let request: { type: string; network: string; recipient: string } | undefined;
  await page.route(/^https:\/\//, route => route.abort());
  await page.route("https://h4n.app/**", route => {
    if (route.request().method() === "POST") {
      id = new URL(route.request().url()).pathname.split("/")[1];
      request = JSON.parse(new TextDecoder().decode(bs58.decode(route.request().postDataJSON().data)));
    }
    return route.fulfill({ json: { data: "{}" } });
  });
  const { calls } = await setup(page);
  await page.locator('[aria-controls="wallet-connections"]').click();
  const picker = page.locator("#wallet-connections");
  await picker.getByRole("button", { name: "Connect NEAR wallet" }).click();
  await picker.getByRole("button", { name: "Connect with QR code" }).click();
  const code = picker.getByTestId("wallet-pairing").getByTestId("address-qr");
  await expect(code).toBeVisible();
  expect(request).toMatchObject({ type: "sign", network: "mainnet", recipient: new URL(page.url()).host });
  expect(id).toBeTruthy();
  const link = "https://my.herewallet.app/request/" + encodeURIComponent(id);
  expect(await decodeQr(page, code)).toBe(link);
  if (isMobile) await expect(picker.getByRole("link", { name: "Open in HERE Wallet" })).toHaveAttribute("href", link);
  await picker.getByRole("button", { name: "Back to wallets" }).click();
  await expect(code).toHaveCount(0);
  expect(calls.some(c => c.path === "/wallet/qr" || c.path.startsWith("/session/"))).toBe(false);
});

test("NEAR QR requests HERE Wallet sign-in through Wallet Selector", async ({ page }) => {
  await page.route(/\/(?:@near-wallet-selector_here-wallet\.js|@near-wallet-selector\/here-wallet\/index\.js)(?:\?|$)/, route => route.fulfill({
    contentType: "application/javascript",
    body: `
      export const setupHereWallet = () => async () => ({
        id: "here-wallet", type: "injected", metadata: { name: "HERE Wallet", available: true },
        init: async ({ emitter }) => {
          let accounts = [];
          return {
            getAccounts: async () => accounts,
            signIn: async ({ contractId, strategy, signal }) => {
              window.hereContract = contractId;
              await strategy.onRequested("request-id");
              await new Promise(resolve => window.approveHere = resolve);
              signal.throwIfAborted();
              accounts = [{ accountId: "qr-user.near" }];
              emitter.emit("signedIn", { accounts, contractId, methodNames: [] });
              return accounts;
            },
            signOut: async () => { accounts = []; }
          };
        }
      });
    `,
  }));
  const { calls } = await setup(page, { funding: { qr: true, book: [] } });
  await page.locator('[aria-controls="wallet-connections"]').click();
  const picker = page.locator("#wallet-connections");
  await picker.getByRole("button", { name: "Connect NEAR wallet" }).click();
  await expect(picker.getByRole("button", { name: "Connect with NEAR Wallet Selector" })).toBeVisible();
  await picker.getByRole("button", { name: "Connect with QR code" }).click();
  const code = picker.getByTestId("wallet-pairing").getByTestId("address-qr");
  await expect(code).toBeVisible();
  expect(await decodeQr(page, code)).toBe("https://my.herewallet.app/request/request-id");
  expect(calls.some(c => c.path === "/wallet/aml")).toBe(false);
  await page.evaluate(() => (window as any).approveHere());
  await expect(picker.getByRole("button", { name: "Disconnect NEAR wallet" })).toBeVisible({ timeout: 15_000 });
  expect(await page.evaluate(() => (window as any).hereContract)).toBe("");
  await expect.poll(() => calls.find(c => c.path === "/wallet/aml")?.body).toMatchObject({ network: "near", address: "qr-user.near" });
  expect(calls.some(c => c.path === "/wallet/qr")).toBe(false);
});

test("EVM QR is offered alongside WalletConnect only when a relay is configured", async ({ page, isMobile }) => {
  const { calls } = await setup(page, { advertiseWallets: true, funding: { qr: true, book: [] } });
  await page.locator('[aria-controls="wallet-connections"]').click();
  const picker = page.locator("#wallet-connections");
  await picker.getByRole("button", { name: "Select EVM network" }).click();
  await expect(picker.getByRole("button", { name: /QR/ })).toHaveCount(0);
  await picker.getByRole("button", { name: "Connect Ethereum wallet" }).click();
  const choice = picker.getByRole("button", { name: "Connect with QR code" });
  await expect(picker.getByRole("button", { name: "Share payout address only" })).toBeVisible();
  await expect(picker.getByRole("button", { name: /Connect with .*MetaMask/ })).toBeVisible();
  if (process.env.PUBLIC_REOWN_PROJECT_ID?.trim()) {
    await expect(choice).toBeVisible();
    await expect(picker.getByRole("button", { name: "Connect with WalletConnect" })).toBeVisible();
    await qrScreenshot(page, "wallet-menu", isMobile);
  } else {
    await expect(choice).toHaveCount(0);
    await expect(picker.getByRole("button", { name: "Connect with WalletConnect" })).toHaveCount(0);
  }
  await expect(picker.getByTestId("phone-qr")).toHaveCount(0);
  expect(calls.some(call => call.path === "/wallet/qr" || call.path === "/wallet/aml" || call.path.startsWith("/session"))).toBe(false);
});

const wcProposal = "wc:" + "a".repeat(64) + "@2?relay-protocol=irn&symKey=" + "b".repeat(64) + "&expiryTimestamp=2000000000";

test("EVM QR renders the live WalletConnect URI and signs the OTC challenge through the approved relay", async ({ page, isMobile }) => {
  test.skip(!process.env.PUBLIC_REOWN_PROJECT_ID?.trim(), "A configured Reown project enables the relay choice");
  // Keep the real Wagmi account and signing code, replacing just the remote transport and AppKit modal.
  await page.route(/\/@reown_appkit-adapter-wagmi\.js(?:\?|$)/, route => route.fulfill({
    contentType: "application/javascript",
    body: `
      export class WagmiAdapter {
        constructor({ networks }) {
          this.wagmiConfig = {
            chains: networks, subscribe: () => () => {},
            state: { connections: new Map(), current: "wc", status: "disconnected" },
          };
        }
      }
    `,
  }));
  await page.route(/\/@reown_appkit\.js(?:\?|$)/, route => route.fulfill({
    contentType: "application/javascript",
    body: `
      export function createAppKit({ adapters, projectId, metadata }) {
        const { state } = adapters[0].wagmiConfig;
        return {
          async ready() {},
          resetWalletConnectUri() { this.uri = null; },
          resetConnectingWallet() {},
          subscribeWalletConnectUri(cb) { this.changed = cb; return () => { this.changed = null; }; },
          getWalletConnectUri() { return { wcUri: this.uri }; },
          async getUniversalProvider() { return { session: { pairingTopic: this.topic } }; },
          async prefetchWalletConnectUri() {
            if (!projectId || metadata.url !== location.origin) throw new Error("Missing DApp config");
            this.uri = "${wcProposal}";
            this.changed();
            const type = await new Promise(resolve => window.respond = resolve);
            delete window.respond;
            if (!type) throw new Error("Declined");
            this.topic = type === "stale" ? "d".repeat(64) : "a".repeat(64);
            const address = "${eth}";
            const connector = {
              type: type === "stale" ? "walletConnect" : type, getChainId: async () => 1,
              getProvider: async () => ({
                request: async ({ method }) => {
                  window.relayMethod = method;
                  return "0x" + "1".repeat(130);
                }
              })
            };
            state.connections.set("wc", { accounts: [address], chainId: 1, connector });
            state.status = "connected";
          }
        };
      }
    `,
  }));
  const { calls } = await setup(page, { advertiseWallets: true, funding: { qr: true, book: [] } });
  await page.locator('[aria-controls="wallet-connections"]').click();
  const picker = page.locator("#wallet-connections");
  await picker.getByRole("button", { name: "Select EVM network" }).click();
  await picker.getByRole("button", { name: "Connect Ethereum wallet" }).click();
  const qr = picker.getByRole("button", { name: "Connect with QR code" });
  for (const answer of ["", "injected", "stale", "walletConnect"]) {
    await qr.click();
    await page.waitForFunction(() => !!(window as any).respond);
    const pairing = picker.getByTestId("wallet-pairing");
    await expect(pairing).toBeVisible();
    expect(await decodeQr(page, pairing.getByTestId("address-qr"))).toBe(wcProposal);
    if (isMobile) await expect(pairing.getByRole("link", { name: "Open in MetaMask" })).toHaveAttribute("href", "metamask://wc?uri=" + encodeURIComponent(wcProposal));
    expect(calls.some(c => c.path.startsWith("/session"))).toBe(false);
    await page.evaluate(type => (window as any).respond(type), answer);
    if (answer !== "walletConnect") await expect(qr).toBeEnabled();
  }
  await expect.poll(() => calls.find(c => c.path === "/session/proof")?.body).toMatchObject({ challenge_id: "challenge", signature: "0x" + "1".repeat(130) });
  expect(calls.find(c => c.path === "/session/challenge")?.body).toEqual({ chain: "ethereum", address: eth });
  expect(await page.evaluate(() => (window as any).relayMethod)).toBe("personal_sign");
  expect(await page.evaluate(() => (window as any).evmCalls)).not.toContain("eth_requestAccounts");
  expect(await page.evaluate(() => localStorage.getItem("pay3flow.evm-connector"))).toBe("walletconnect");
  expect(calls.some(c => c.path === "/wallet/qr")).toBe(false);
});

test("Solana QR only accepts the active mainnet WalletConnect proposal", async ({ page, isMobile }) => {
  test.skip(!process.env.PUBLIC_REOWN_PROJECT_ID?.trim(), "A configured Reown project enables the relay choice");
  await page.route(/\/@walletconnect_sign-client\.js(?:\?|$)/, route => route.fulfill({
    contentType: "application/javascript",
    body: `
      export default class SignClient {
        static async init({ projectId, metadata }) {
          if (!projectId || metadata.url !== location.origin) throw new Error("Missing Solana config");
          window.approvals = [];
          return new SignClient();
        }
        async connect({ requiredNamespaces: { solana } }) {
          const chain = "solana:5eykt4UsFv8P8NJdTREpY1vzqKqZKvdp";
          if (solana.chains[0] !== chain || !solana.methods.includes("solana_signMessage") || !solana.methods.includes("solana_signTransaction")) throw new Error("Missing Solana methods");
          const account = chain + ":GPcpfFvrycKRemZR4DHKAFVenxtoRhTVjJ5S4AxUjhBU";
          return {
            uri: "${wcProposal}",
            approval: () => new Promise(resolve => window.approvals.push(topic =>
              resolve({ topic, namespaces: { solana: { ...solana, accounts: [account] } } })))
          };
        }
        on() {}
        off() {}
        async disconnect({ topic }) { window.closedTopic = topic; }
        async request(data) {
          window.signed = data;
          return { signature: "1".repeat(64) };
        }
      }
    `,
  }));
  const { calls } = await setup(page, { loginChains: ["solana"], funding: { qr: true, book: [] } });
  await page.locator('[aria-controls="wallet-connections"]').click();
  const picker = page.locator("#wallet-connections");
  await picker.getByRole("button", { name: "Connect Solana wallet" }).click();
  await picker.getByRole("button", { name: "Connect with QR code" }).click();
  const pairing = picker.getByTestId("wallet-pairing");
  await expect(pairing.getByTestId("address-qr")).toBeVisible();
  expect(await decodeQr(page, pairing.getByTestId("address-qr"))).toBe(wcProposal);
  if (isMobile) await expect(pairing.getByRole("link", { name: "Open in Trust Wallet" })).toHaveAttribute("href", "trust://wc?uri=" + encodeURIComponent(wcProposal));
  await page.keyboard.press("Escape");
  await picker.getByRole("button", { name: "Connect with QR code" }).click();
  await expect(pairing.getByTestId("address-qr")).toBeVisible();
  await page.evaluate(() => (window as any).approvals[0]("stale"));
  await expect.poll(() => page.evaluate(() => (window as any).closedTopic)).toBe("stale");
  expect(calls.some(c => c.path === "/wallet/aml" || c.path.startsWith("/session/"))).toBe(false);
  await page.evaluate(() => (window as any).approvals[1]("active"));
  await expect.poll(() => calls.find(c => c.path === "/session/proof")?.body).toMatchObject({
    challenge_id: "challenge", proof: { kind: "solana" },
  });
  expect(await page.evaluate(() => localStorage.getItem("pay3flow.extra-wallet.solana"))).toBe("walletconnect");
  expect(await page.evaluate(() => (window as any).signed)).toEqual({
    topic: "active", chainId: "solana:5eykt4UsFv8P8NJdTREpY1vzqKqZKvdp",
    request: { method: "solana_signMessage", params: {
      pubkey: "GPcpfFvrycKRemZR4DHKAFVenxtoRhTVjJ5S4AxUjhBU",
      message: bs58.encode(new TextEncoder().encode("Sign in only; no transfer")),
    } },
  });
  if (!await picker.isVisible()) await page.locator('[aria-controls="wallet-connections"]').click();
  await picker.getByRole("button", { name: "Disconnect Solana wallet" }).click();
  await expect.poll(() => page.evaluate(() => (window as any).closedTopic)).toBe("active");
  await expect(picker.getByRole("button", { name: "Connect Solana wallet" })).toBeVisible();
  expect(calls.some(c => c.path === "/wallet/qr")).toBe(false);
});

test("scanning the displayed QR on a phone fills the payout field and still requires review", async ({ page, isMobile }) => {
  const { calls } = await setup(page, { funding: { qr: true, book: [] } });
  await setConnectedWallet(page, "evm", "");
  await qrAmounts(page);
  await page.getByTestId("otc-publish-offer").click();
  const dialog = page.getByTestId("otc-qr");
  await dialog.getByText("I’ve sent the transfer").click();
  const code = await emptyQrAboveInput(dialog);
  await qrScreenshot(page, "receive-empty", isMobile);
  const phone = await scanWithPhone(page, code, "ethereum", eth);
  await phone.getByRole("textbox").fill(eth);
  await phone.getByRole("button", { name: "Share address" }).click();
  await expect(phone.getByRole("status")).toContainText("confirm");
  await phone.close();
  await expect(dialog.getByRole("textbox")).toHaveValue(eth);
  await expect(dialog.getByTestId("phone-qr")).toHaveCount(0);
  await expect(dialog.getByRole("button", { name: "Confirm address" })).toBeEnabled();
  await qrScreenshot(page, "receive", isMobile);
  expect(calls.some(call => call.path.endsWith("/address"))).toBe(false);
});

test("QR deposit does not try to reconnect previously verified wallets", async ({ page }) => {
  await setup(page, { funding: { qr: true, book: [] }, signedIn: true, verifiedEthereum: true });
  // Keep the account connected through Ethereum while the EVER provider is absent.
  await setConnectedWallet(page, "evm", eth);
  await setConnectedWallet(page, "everscale", "");
  await qrAmounts(page);
  await page.getByTestId("otc-publish-offer").click();
  await expect(page.getByTestId("address-qr")).toBeVisible();
  await page.getByText("I’ve sent the transfer").click();
  await expect(page.getByTestId("otc-qr")).toHaveCount(0);
  expect(await page.evaluate(() => (window as any).everCalls)).not.toContain("requestPermissions");
});

for (const network of ["ton", "near"]) {
  test(`QR ${network} deposits collect the sender and reference before asking for the payout`, async ({ page }) => {
    const { calls } = await setup(page, {
      funding: { qr: true, book: [] },
      destinationAssets: [
        { symbol: "USDT", network: "ethereum", asset_id: "eth-usdt" },
        { symbol: "USDT", network, asset_id: network + "-usdt" },
      ],
    });
    await page.locator(".bridgeForm .sideTabs").getByRole("button", { name: "Buy EVER" }).click();
    await page.getByRole("button", { name: /Select recipient network: Ethereum/ }).click();
    await page.getByRole("option").filter({ hasText: network.toUpperCase() }).click();
    await qrAmounts(page);
    await page.getByTestId("otc-publish-offer").click();
    const modal = page.getByTestId("otc-qr");
    const next = modal.getByText("I’ve sent the transfer");
    await expect(next).toBeDisabled();
    const address = network === "near" ? "payer.near" : "0:" + "3".repeat(64);
    await modal.getByLabel("Sender address").fill(address);
    await expect(next).toBeDisabled();
    const reference = network === "near" ? "1".repeat(32) : "a".repeat(64);
    await modal.getByPlaceholder("Transaction hash").fill(reference);
    await next.click();
    await expect(modal.getByLabel("Your payout address")).toBeVisible();
    expect(calls.filter(c => /\/(address|reference)$/.test(c.path)).map(c => c.body))
      .toEqual([{ network, address }, { reference }]);
  });
}

test("My orders mirrors the public book sides with only my offers and keeps cancellation history", async ({ page, isMobile }) => {
  if (!isMobile) await page.setViewportSize({width: 1800, height: 920});
  const book: PublicOffer[] = (["sell", "buy", "sell"] as const).map((direction, i) => ({
    id: ["ask", "bid", "foreign"][i], seller_ever: i === 2 ? "0:" + "f".repeat(64) : ever,
    state: "open", created_at: "2026-12-26T15:38:00Z", expires_at: "2099-01-01T00:00:00Z",
    terms: { direction, stablecoin: "USDT", ever_amount: "10000", usdt_amount: String(15-i), usdt_address: eth },
  }));
  await setup(page, { signedIn: true, funding: { book, qr: true } });
  await page.locator("#otc-orders-tab").click();
  await expect(page.getByTestId("otc-order-row")).toHaveCount(2);
  const sides = page.locator(".tradeTables section");
  await expect(sides.first()).toHaveAccessibleName("Buy EVER");
  await expect(sides.last()).toHaveAccessibleName("Sell EVER");
  await expect(sides.last().getByRole("button", {name:/Buy .*bid/})).toBeVisible();
  await sides.first().getByRole("button", {name:/Sell .*ask/}).click();
  await page.getByRole("button", {name:"Cancel offer", exact:true}).click();
  await expect(page.getByTestId("otc-order-row")).toHaveCount(1);
  await page.reload();
  await page.locator("#otc-history-tab").click();
  await expect(page.getByTestId("otc-order-row")).toContainText("Cancelled");
});

const restoredOffer: PublicOffer = {
  id: "saved-ask", seller_ever: ever, state: "open", expires_at: "2099-01-01T00:00:00Z",
  terms: { direction: "sell", ever_amount: "10000", usdt_amount: "15", usdt_address: eth },
};

for (const reason of ["disconnect", "account change", "cleared storage"] as const) {
  test(`private orders and the server avatar follow the wallet after ${reason}`, async ({ page }) => {
    await page.addInitScript(address => {
      localStorage.setItem("pay3flow.avatar.history.v1:" + address, JSON.stringify({
        index: 0, variants: [{ avatar: "data:image/svg+xml,stale", seed: "old", color: null, created_at: 1 }],
      }));
    }, ever);
    const { calls } = await setup(page, { signedIn: true, initialOffers: [structuredClone(restoredOffer)] });
    const picker = page.locator("#wallet-connections");
    const toggle = page.locator(".walletMenu .walletToggle");
    const row = page.getByTestId("otc-order-row");
    const avatar = page.locator(".walletMenu .walletAvatar");
    await page.locator("#otc-orders-tab").click();
    await expect(row).toHaveCount(1);
    await expect(avatar).toHaveAttribute("src", "/icons/assets/ever.svg");
    if (reason === "disconnect") {
      await toggle.click();
      await picker.getByRole("button", { name: "Disconnect Everscale wallet" }).click();
    } else if (reason === "account change") {
      await setConnectedWallet(page, "everscale", "0:" + "f".repeat(64));
    } else {
      await page.evaluate(() => localStorage.clear());
      const prior = calls.filter(c => c.path === "/offers/mine").length;
      await page.reload();
      await page.locator("#otc-orders-tab").click();
      await expect(page.getByTestId("otc-workspace")).toHaveAttribute("data-state", "connected");
      expect(calls.filter(c => c.path === "/offers/mine")).toHaveLength(prior);
    }
    await expect.poll(() => calls.filter(c => c.path === "/session/revoke")).toHaveLength(1);
    await expect(row).toHaveCount(0);
    await expect(avatar).not.toHaveAttribute("src", "/icons/assets/ever.svg");
    expect(await page.evaluate(() => sessionStorage.getItem("pay3flow.otc.session.v1"))).toBeNull();
    if (!await picker.isVisible()) await toggle.click();
    await picker.getByRole("button", {name:"Connect Everscale wallet", exact:true}).click();
    await expect(avatar).toHaveAttribute("src", "/icons/assets/ever.svg");
    await picker.locator(".closeButton").click();
    await expect(row).toHaveCount(1);
    expect(calls.filter(c => c.path === "/session/proof")).toHaveLength(1);
    await row.getByRole("button").click();
    await page.getByRole("button", {name:"Cancel offer", exact:true}).click();
    await expect(row).toHaveCount(0);
    expect(calls.filter(c => c.path.endsWith("/cancel"))).toHaveLength(1);
  });
}

test("a restored QR guest can explicitly sign out without any provider", async ({ page }) => {
  await page.addInitScript(() => sessionStorage.setItem("pay3flow.otc.session.v1", JSON.stringify({
    token:"guest-token", actor:"guest:fixture", guest:true, signing_wallet:null, wallets:[],
  })));
  const {calls} = await setup(page, {funding:{qr:true, book:[structuredClone(restoredOffer)]}});
  await page.locator("#otc-orders-tab").click();
  await expect(page.getByTestId("otc-order-row")).toHaveCount(1);
  await page.getByRole("button", {name:"Manage session"}).click();
  const picker = page.locator("#wallet-connections");
  await expect(picker.getByText(/Guest session/)).toBeVisible();
  await picker.getByRole("button", {name:"Sign out of OTC"}).click();
  await expect(page.getByTestId("otc-order-row")).toHaveCount(0);
  await expect.poll(() => calls.filter(c => c.path === "/session/revoke")).toHaveLength(1);
  expect(await page.evaluate(() => sessionStorage.getItem("pay3flow.otc.session.v1"))).toBeNull();
});

test("clearing tab storage ends the active session even if a wallet is still connected", async ({ page }) => {
  const { calls } = await setup(page, { signedIn: true, initialOffers: [structuredClone(restoredOffer)] });
  await page.locator("#otc-orders-tab").click();
  await expect(page.getByTestId("otc-order-row")).toHaveCount(1);
  await page.evaluate(() => {
    sessionStorage.clear();
    window.dispatchEvent(new Event("focus"));
  });
  await expect(page.getByTestId("otc-order-row")).toHaveCount(0);
  await expect.poll(() => calls.filter(c => c.path === "/session/revoke")).toHaveLength(1);
  await expect(page.getByRole("button", { name: "Sign in with your wallet" })).toHaveCount(0);
  await page.locator(".walletMenu .walletToggle").click();
  await expect(page.locator("#wallet-connections")).toBeVisible();
});

test("a temporary outage during restore retries the saved login without creating a guest", async ({ page }) => {
  const { calls } = await setup(page, { signedIn: true, initialOffers: [structuredClone(restoredOffer)] });
  await page.locator("#otc-orders-tab").click();
  await expect(page.getByTestId("otc-order-row")).toHaveCount(1);
  await page.route("**/api/otc/session", route => route.fulfill({status:503, json:{error:"Offline"}}), {times:1});
  await page.reload();
  await page.locator("#otc-orders-tab").click();
  await expect(page.getByTestId("otc-error")).toContainText("Offline");
  await expect(page.getByTestId("otc-order-row")).toHaveCount(1, {timeout:10000});
  await expect(page.getByTestId("otc-error")).toHaveCount(0);
  expect(calls.some(c => ["/session/guest", "/session/proof", "/session/revoke"].includes(c.path))).toBe(false);
});

test("orders can be viewed and cancelled while new publication is paused", async ({ page }) => {
  await setup(page, { signedIn: true, initialOffers: [structuredClone(restoredOffer)] });
  await page.route("**/api/otc/config", route => route.fulfill({json:{
    public_offers_available:false, wallet_login_available:true, enabled:false, available:false,
  }}));
  await page.reload();
  await page.locator("#otc-orders-tab").click();
  await page.getByTestId("otc-order-row").getByRole("button").click();
  await page.getByRole("button", {name:"Cancel offer", exact:true}).click();
  await page.locator("#otc-history-tab").click();
  await expect(page.getByTestId("otc-order-row")).toContainText("Cancelled");
});
