import { expect, test, type Page } from "@playwright/test";
import { getAddress } from "viem";

const ever = `0:${"a".repeat(64)}`, eth = `0x${"b".repeat(40)}`;
const sellerEver = `0:${"c".repeat(64)}`, sellerEth = `0x${"d".repeat(40)}`;
const nearPayer = "payer.near", nearDeposit = "custody.near", nearToken = "usdt.tether-token.near";
const nearHash = "7".repeat(44);
const ethHash = `0x${"8".repeat(64)}`;
const ethToken = `0x${"9".repeat(40)}`;
const custodyAddresses = {
  ethereum: `0x${"f".repeat(40)}`,
  near: nearDeposit,
  solana: "GPcpfFvrycKRemZR4DHKAFVenxtoRhTVjJ5S4AxUjhBU",
  ton: "UQC4PWxCucg-jsDID6jHrvaEFQL0CY9N3Nq4jpLSBXanotqc",
};

type Fixture = { receivingNetworks?: string[]; confirmation?: "direct" | "legacy" | "routed"; takerEver: string | null; takerUsdt: string | null; acceptError?: string; offerDirection?: "sell" | "buy"; offerNetwork?: string; sessionEver?: boolean; sessionEthereum?: boolean; bookedNearSource?: boolean; custodyNetwork?: keyof typeof custodyAddresses };

async function setup(page: Page, options: Fixture) {
  const session = {
    token: "taker-token", actor: "https://relay.example/actors/taker", desk: false, expires_at: "2099-01-01T00:00:00Z",
    signing_wallet: options.sessionEver === false
      ? { chain: "ethereum", address: eth }
      : { chain: "everscale", address: ever },
    wallets: [
      ...(options.sessionEver === false ? [] : [{ chain: "everscale", address: ever, verified_at: new Date().toISOString() }]),
      ...(options.sessionEthereum === false ? [] : [{ chain: "ethereum", address: eth, verified_at: new Date().toISOString() }]),
    ],
  };
  const offer = {
    id: "offer-foreign", seller_ever: sellerEver, seller_avatar: "", state: "open",
    created_at: new Date().toISOString(), expires_at: "2099-01-01T00:00:00Z",
    terms: {
      direction: options.offerDirection ?? "sell", stablecoin: "USDT", ever_amount: options.confirmation ? "10" : "100", usdt_amount: options.confirmation ? "1" : "10",
      usdt_address: options.bookedNearSource ? nearPayer : sellerEth,
      stablecoin_network: options.bookedNearSource ? "near" : options.offerNetwork ?? "ethereum",
      stablecoin_asset_id: options.bookedNearSource ? `nep141:${nearToken}` : undefined,
      ethereum_chain_id: 1,
    },
  };
  const deals: any[] = options.custodyNetwork ? [{
    id: "deal-1", offer_id: offer.id, state: "payment_pending", role: options.offerDirection === "buy" ? "owner" : "taker", counterparty: offer.seller_ever,
    my_leg: "payment", counterparty_leg: "payout", my_ever: ever, counterparty_ever: sellerEver,
    my_confirmed: !options.confirmation, counterparty_confirmed: true, owner_confirmed: true, taker_confirmed: !options.confirmation, attempts: [],
    fee_policy: options.confirmation ? {
      precision: 6, net_units: "1000000", service_fee_units: "30000",
      connection_fee_units: options.confirmation === "legacy" ? "500000" : "0",
      fee_units: options.confirmation === "legacy" ? "530000" : "30000",
      route_cost_units: options.confirmation === "routed" ? "116123" : undefined,
      gross_units: options.confirmation === "routed" ? "1146123" : options.confirmation === "direct" ? "1030000" : "1530000",
    } : undefined,
    terms: {
      ...offer.terms, stablecoin_asset_id: `nep141:${offer.terms.stablecoin_network}-usdt`,
      usdt_payer: eth, usdt_payee: options.confirmation ? custodyAddresses.solana : options.offerNetwork === "near" ? "recipient.near" : sellerEth,
      ever_payer: sellerEver, ever_payee: ever,
      payer_network: options.custodyNetwork,
      temp_wallet: { chain: options.custodyNetwork, role: "usd_in", address: custodyAddresses[options.custodyNetwork] },
    },
    pay_by: "2099-01-01T00:00:00Z", created_at: new Date().toISOString(),
  }] : [];
  const calls: { path: string; method: string; body: any }[] = [];
  await page.addInitScript(({ session }) => {
    localStorage.setItem("pay3flow-locale", "en");
    if (!sessionStorage.getItem("accept-offer-fixture-initialized")) {
      sessionStorage.setItem("pay3flow.otc.session.v1", JSON.stringify(session));
      sessionStorage.setItem("accept-offer-fixture-initialized", "1");
      const family = session.signing_wallet.chain === "ethereum" ? "evm" : "everscale";
      localStorage.setItem("pay3flow.wallet-families", JSON.stringify([family]));
    }
    const address = session.signing_wallet.address;
    if (session.signing_wallet.chain === "everscale") {
      Reflect.set(window, "__ever", {
        request: async () => ({ selectedConnection: "mainnet", networkId: 42, permissions: { accountInteraction: { address } } }),
        addListener() {}, removeListener() {},
      });
    } else if (!Reflect.get(window, "ethereum")) {
      Reflect.set(window, "ethereum", {
        isMetaMask: true, on() {}, removeListener() {},
        request: async ({method}: {method: string}) => method === "eth_chainId" ? "0x1" : [address],
      });
    }
  }, { session });
  await page.route("**/api/**", async route => {
    const req = route.request(), path = new URL(req.url()).pathname.replace("/api/otc", "");
    const body = req.postDataJSON();
    calls.push({ path, method: req.method(), body });
    let response: any = [], status = 200;
    if (path === "/config") response = {
      enabled: false, available: false, public_offers_available: true, public_offer_directions: ["buy", "sell"],
      p2p_available: true, p2p_fee: { connection_fee_units: "500000" }, wallet_login_available: true, wallet_login_chains: ["everscale", "ethereum"],
      demo: false, desk: "", desk_name: "", ever_resource: "", usdt_resource: "", ethereum_chain_id: 1,
    };
    else if (path === "/session" || path === "/session/proof") response = session;
    else if (path === "/session/revoke") response = { revoked: true };
    else if (path === "/listings") response = [];
    else if (path === "/trades") response = { trades: [], rfqs: [] };
    else if (path === "/offers") response = [offer];
    else if (path === "/offers/mine") response = [];
    else if (path === "/offers/history") response = [];
    else if (path === "/balances") response = {
      balances: [
        { chain: "everscale", symbol: "EVER", network: "Everscale", amount: options.takerEver, state: options.takerEver === null ? "unavailable" : "ok" },
        { chain: "wallet", symbol: "USDT", network: "Ethereum", amount: options.takerUsdt, state: options.takerUsdt === null ? "unavailable" : "ok" },
      ],
    };
    else if (path === "/p2p/assets") response = {
      ...(options.bookedNearSource ? {
        assets: [{
          asset: "USDT@near", symbol: "USDT", network: "near", asset_id: `nep141:${nearToken}`,
          destination_asset_ids: [`nep141:${nearToken}`],
        }],
        destination_assets: [
          { symbol: "USDT", network: "ethereum", asset_id: "nep141:eth-usdt" },
          { symbol: "USDT", network: "near", asset_id: `nep141:${nearToken}` },
        ],
      } : { assets: [] }),
      buy_destination_assets: options.receivingNetworks?.map(network => ({
        symbol: "USDT", network, asset_id: "nep141:" + network + "-usdt",
      })) ?? [
        { symbol: "USDT", network: "ethereum", asset_id: "nep141:eth-usdt" },
        { symbol: "USDT", network: "polygon-pos", asset_id: "nep141:pol-usdt" },
        { symbol: "USDT", network: "near", asset_id: `nep141:${nearToken}` },
        { symbol: "USDT", network: "tron", asset_id: "nep141:trx-usdt" },
      ],
    };
    else if (path === "/p2p/trades") response = { deals };
    else if (path === `/offers/${offer.id}/accept`) {
      if (options.acceptError) { status = 409; response = { error: options.acceptError }; }
      else {
        const buy = offer.terms.direction === "buy";
        const deal = {
          id: "deal-1", offer_id: offer.id, state: "payment_pending", role: "taker", counterparty: offer.seller_ever,
          my_leg: buy ? "payout" : "payment", counterparty_leg: buy ? "payment" : "payout",
          my_ever: ever, counterparty_ever: sellerEver,
          my_confirmed: false, counterparty_confirmed: false, attempts: [],
          terms: {
            ...offer.terms,
            usdt_payer: buy ? sellerEth : eth,
            usdt_payee: buy ? body.stablecoin_address : sellerEth,
            ever_payer: buy ? ever : sellerEver,
            ever_payee: buy ? sellerEver : body.taker_ever,
            stablecoin_network: buy ? body.stablecoin_network : offer.terms.stablecoin_network,
            stablecoin_asset_id: buy ? body.stablecoin_asset_id : null,
          },
          fee_accrued: false, pay_by: "2099-01-01T00:00:00Z", payout_by: null,
          expires_at: "2099-01-01T00:00:00Z", created_at: new Date().toISOString(),
        };
        deals.unshift(deal); response = deal;
      }
    } else if (path === "/p2p/trades/deal-1/prepare" && (options.custodyNetwork === "near" || options.custodyNetwork === "ethereum")) {
      const near = options.custodyNetwork === "near";
      const attempt = {
        id: near ? "near-payment" : "eth-payment", kind: "payment", state: "prepared",
        instructions: {
          leg: {
            chain: options.custodyNetwork, sender: near ? nearPayer : eth,
            recipient: custodyAddresses[options.custodyNetwork], transfer_amount: "10300000",
          },
          call: near
            ? { family: "near", to: nearDeposit, contract: nearToken, amount: "10300000" }
            : { family: "evm", to: ethToken, chain_id: 1, data: "0x1234", nonce: "0" },
          submit_path: `/p2p/attempts/${near ? "near-payment" : "eth-payment"}/reference`,
        },
      };
      deals[0].attempts = [attempt];
      response = { ...deals[0], attempt };
    } else if (path === deals[0]?.attempts[0]?.instructions.submit_path) {
      deals[0].attempts[0].state = "submitted";
      response = { tracked: true };
    } else if (path === "/p2p/trades/deal-1") response = { deal: deals.find(item => item.id === "deal-1"), attempts: [] };
    await route.fulfill({ status, json: response });
  });
  await page.goto("/#/otc?market=EVER-USDT&side=sell");
  await expect(page.getByTestId("otc-workspace")).toHaveAttribute("data-state", "connected", { timeout: 20_000 });
  return { calls, offer };
}

async function openOffer(page: Page, direction: "buy" | "sell" = "sell") {
  const side = page.getByRole("tab", { name: direction === "sell" ? "Sell EVER" : "Buy EVER", exact: true });
  if (await side.isVisible()) await side.click();
  await page.locator(".bookColumn").getByTestId("otc-offer-take").first().click();
  const dialog = page.getByRole("dialog", { name: "Offer details", exact: true });
  await expect(dialog).toBeVisible();
  return dialog;
}

test("a taker without USDT is warned before accepting and cannot book an unpayable deal", async ({ page }, testInfo) => {
  await setup(page, { takerEver: "2", takerUsdt: "0" });
  const dialog = await openOffer(page);
  await expect(dialog.locator(".addressRow").nth(1)).toContainText("USDT receiving wallet · Ethereum");
  const warning = dialog.getByTestId("otc-accept-shortfall");
  await expect(warning).toContainText("Not enough USDT");
  await expect(warning).toContainText("0 USDT available on Ethereum");
  await page.screenshot({ path: testInfo.outputPath("fee-preview.png"), animations: "disabled" });
  await expect(warning).toContainText("10.3 USDT needed");
  await expect(dialog.getByTestId("otc-accept-offer")).toBeDisabled();
});

test("accepting an offer opens the deal window for the taker", async ({ page }) => {
  const f = await setup(page, { takerEver: "2", takerUsdt: "500" });
  const dialog = await openOffer(page);
  await expect(dialog.getByTestId("otc-accept-shortfall")).toHaveCount(0);
  await dialog.getByTestId("otc-accept-offer").click();
  const dealId = page.getByTestId("otc-p2p-deal-id").getByRole("button", { name: "Copy deal ID" });
  await expect(dealId).toBeVisible();
  await expect(dealId).toHaveAttribute("title", "deal-1");
  expect(f.calls.find(call => call.path === "/offers/offer-foreign/accept")?.body).toEqual({ taker_ever: ever });
  await expect(page.getByTestId("otc-error")).toHaveCount(0);
});

for (const [network, label] of [["near", "NEAR"], ["solana", "Solana"], ["ton", "TON"]] as const) {
  test(`a custody sell order offers a single direct payment from ${label} without a route catalog`, async ({ page }) => {
    await setup(page, { takerEver: "2", takerUsdt: "500", custodyNetwork: network, offerNetwork: network === "near" ? "near" : "ethereum" });
    const modal = page.getByTestId("otc-p2p-modal");
    await expect(modal.getByTestId("otc-p2p-confirm")).toHaveText("Send directly");
    await expect(modal.getByRole("button", { name: "Send directly", exact: true })).toBeEnabled();
    await expect(modal.getByTestId("otc-payment-network-picker")).toHaveCount(0);
  });
}

test("only the payer using WalletConnect opts into the configured supplement", async ({ page }) => {
  const { calls } = await setup(page, { takerEver: "2", takerUsdt: "500" });
  const dialog = await openOffer(page);
  await expect(dialog.locator(".feeSummary")).toContainText("Total including fees 10.3 USDT");
  await page.evaluate(async address => {
    const path = "/src/lib/wallet-session.ts";
    const { wallets } = await import(path);
    wallets.set({ evm: { family: "evm", address, chainId: 1, walletConnect: true } });
  }, eth);
  await expect(dialog.locator(".feeSummary")).toContainText("WalletConnect 0.5 USDT");
  await expect(dialog.locator(".feeSummary")).toContainText("Total including fees 10.8 USDT");
  await dialog.getByTestId("otc-accept-offer").click();
  await expect(page.getByTestId("otc-p2p-deal-id")).toBeVisible();
  expect(calls.find(call => call.path === "/offers/offer-foreign/accept")?.body).toEqual({ taker_ever: ever, payment_walletconnect: true });
});

for (const confirmation of ["direct", "legacy"] as const) {
  test(`the ${confirmation} custody deal explains its booked fees before confirmation`, async ({ page }, testInfo) => {
    await setup(page, { takerEver: "2", takerUsdt: "500", custodyNetwork: "solana", offerNetwork: "solana", confirmation });
    const modal = page.getByTestId("otc-p2p-modal");
    await expect(modal.locator(".token.usdt b")).toHaveText(confirmation === "direct" ? "1.03" : "1.53");
    const fee = modal.getByTestId("otc-p2p-fee");
    await expect(fee).toContainText("service fee 0.03 USDT");
    if (confirmation === "legacy") await expect(fee).toContainText("connection fee 0.5 USDT");
    else await expect(fee).not.toContainText("connection fee");
    await expect(fee.getByRole("button")).toHaveCount(0);
    await page.screenshot({ path: testInfo.outputPath(confirmation + "-fee.png"), animations: "disabled" });
  });
}

test("the payer sees the NEAR Intents cost and full deposit before confirmation", async ({ page }) => {
  const { calls } = await setup(page, {
    takerEver: "2", takerUsdt: "500", custodyNetwork: "ethereum", offerNetwork: "solana", confirmation: "routed",
  });
  const modal = page.getByTestId("otc-p2p-modal");
  await expect(modal.locator(".token.usdt b")).toHaveText("1.146123");
  const fee = modal.getByTestId("otc-p2p-fee");
  await expect(fee).toContainText("Seller receives 1 USDT");
  await expect(fee).toContainText("service fee 0.03 USDT");
  await expect(fee).toContainText("NEAR Intents route cost 0.116123 USDT");
  await expect(modal.getByTestId("otc-p2p-confirm")).toHaveText("Confirm");
  expect(calls.some(call => call.path.endsWith("/prepare"))).toBe(false);
});

test("a direct NEAR payment lets a disconnected payer use and dismiss the wallet selector", async ({ page }, testInfo) => {
  const { calls } = await setup(page, { takerEver: "2", takerUsdt: "500", custodyNetwork: "near", offerNetwork: "near" });
  const modal = page.getByTestId("otc-p2p-modal");
  const send = modal.getByRole("button", { name: "Send directly", exact: true });
  await send.click();

  const selector = page.locator("#near-wallet-selector-modal .nws-modal-wrapper.open");
  await expect(selector).toBeVisible({ timeout: 15_000 });
  await expect(modal).toBeVisible();
  await page.screenshot({ path: testInfo.outputPath("near-wallet-selector.png"), animations: "disabled" });
  await selector.locator(".close-button").click({ timeout: 5_000 });
  await expect(selector).toHaveCount(0);
  await expect(send).toBeVisible();
  await expect(send).toBeEnabled();
  await expect(modal.getByRole("alert")).toHaveText("NEAR wallet connection was cancelled");
  expect(calls.filter(call => call.path === "/p2p/trades/deal-1/prepare")).toHaveLength(0);
});

test("one direct NEAR payment click prepares the deposit, signs once and submits its reference", async ({ page }, testInfo) => {
  await page.addInitScript(() => { Reflect.set(window, "nearPaymentSignatures", 0); });
  await mockNearWallet(page);
  await page.route("https://rpc.mainnet.near.org/", route => route.fulfill({
    json: { result: { result: [...new TextEncoder().encode('{"total":"1000000000000000000000","available":"0"}')] } },
  }));
  const { calls } = await setup(page, { takerEver: "2", takerUsdt: "500", custodyNetwork: "near", offerNetwork: "near" });
  const modal = page.getByTestId("otc-p2p-modal");
  await modal.getByRole("button", { name: "Send directly", exact: true }).click();
  await expect.poll(() => page.evaluate(() => typeof Reflect.get(window, "finishSigning"))).toBe("function");
  await expect(modal).toBeVisible();
  await page.screenshot({ path: testInfo.outputPath("order-signing.png"), animations: "disabled" });
  await modal.getByRole("button", { name: "Close window", exact: true }).click();
  await page.getByRole("tab", { name: /^My orders/ }).click();
  await page.getByTestId("otc-open-active-deal").click();
  await expect(modal).toBeVisible();
  await expect(modal.getByTestId("otc-p2p-confirm")).toBeDisabled();
  await page.evaluate(() => Reflect.get(window, "finishSigning")());
  await expect.poll(() => calls.filter(call => call.path === "/p2p/attempts/near-payment/reference").map(call => call.body))
    .toEqual([{ reference: nearHash }]);
  expect(calls.filter(call => call.path === "/p2p/trades/deal-1/prepare").map(call => call.body))
    .toEqual([{ kind: "payment", source_address: nearPayer }]);
  expect(await page.evaluate(() => Reflect.get(window, "nearPaymentSignatures"))).toBe(1);
  await expect(modal.getByTestId("otc-payment-network-picker")).toHaveCount(0);
});

test("an Ethereum payer can fund a deal with a NEAR recipient using only MetaMask", async ({ page }) => {
  await page.addInitScript(({ address, hash, reown }) => {
    // With Reown enabled, resume the direct browser wallet chosen earlier.
    if (reown) localStorage.setItem("pay3flow.evm-connector", "pay3flow-injected");
    const transactions: object[] = [];
    Reflect.set(window, "ethPaymentTransactions", transactions);
    Reflect.set(window, "ethereum", {
      isMetaMask: true,
      on() {},
      removeListener() {},
      async request({ method, params }: { method: string; params?: object[] }) {
        switch (method) {
          case "eth_accounts":
          case "eth_requestAccounts": return [address];
          case "eth_chainId": return "0x1";
          case "eth_sendTransaction":
            transactions.push(params![0]);
            return hash;
          default: throw new Error(`Unexpected MetaMask method: ${method}`);
        }
      },
    });
  }, { address: eth, hash: ethHash, reown: !!process.env.PUBLIC_REOWN_PROJECT_ID?.trim() });
  const { calls } = await setup(page, {
    takerEver: null, takerUsdt: "500", custodyNetwork: "ethereum", offerNetwork: "near",
    offerDirection: "buy", sessionEver: false,
  });
  const modal = page.getByTestId("otc-p2p-modal");
  await modal.getByRole("button", { name: "Send directly", exact: true }).click();
  await expect.poll(() => calls.filter(call => call.path === "/p2p/attempts/eth-payment/reference").map(call => call.body))
    .toEqual([{ reference: ethHash }]);
  expect(calls.filter(call => call.path === "/p2p/trades/deal-1/prepare").map(call => call.body))
    .toEqual([{ kind: "payment" }]);
  expect(await page.evaluate(() => Reflect.get(window, "ethPaymentTransactions"))).toEqual([
    expect.objectContaining({ from: getAddress(eth), to: ethToken, data: "0x1234" }),
  ]);
  await expect(page.locator("#near-wallet-selector-modal .nws-modal-wrapper.open")).toHaveCount(0);
});

test("a sell offer accepts a typed EVER address when no EVER wallet is available", async ({ page }) => {
  const f = await setup(page, { takerEver: null, takerUsdt: "500", sessionEver: false });
  const dialog = await openOffer(page);
  const address = dialog.getByTestId("otc-ever-payout-address");
  await expect(address).toHaveValue("");
  await expect(dialog.getByTestId("otc-accept-offer")).toBeDisabled();
  await address.fill(`0:${"f".repeat(64)}`);
  await expect(dialog.getByTestId("otc-accept-offer")).toBeEnabled();
  await dialog.getByTestId("otc-accept-offer").click();
  expect(f.calls.find(call => call.path === "/offers/offer-foreign/accept")?.body).toEqual({ taker_ever: `0:${"f".repeat(64)}` });
});

test("a buy offer names the seller's actual stablecoin network and warns about the EVER leg", async ({ page }) => {
  await setup(page, { takerEver: "2", takerUsdt: "500", offerDirection: "buy", offerNetwork: "polygon-pos" });
  const dialog = await openOffer(page, "buy");
  await expect(dialog.locator(".addressRow").nth(1)).toContainText("USDT paying wallet · Polygon");
  const warning = dialog.getByTestId("otc-accept-shortfall");
  await expect(warning).toContainText("Not enough EVER");
  await expect(warning).toContainText("100 EVER needed");
  await expect(dialog.getByTestId("otc-accept-offer")).toBeDisabled();
});

test("the receiving network picker excludes TRON and keeps the verified EVM address", async ({ page }) => {
  await setup(page, { takerEver: "500", takerUsdt: "500", offerDirection: "buy" });
  const dialog = await openOffer(page, "buy");
  const choices = dialog.getByTestId("otc-buy-destination-network");
  await expect(choices).toHaveCount(3);
  await expect(choices.nth(0)).toHaveText("Ethereum");
  await expect(choices.nth(1)).toHaveText("Polygon");
  await expect(choices.nth(0)).toHaveAttribute("aria-pressed", "true");
  expect(await choices.nth(0).locator("img").getAttribute("src")).toContain("eth");
  await expect(dialog.getByTestId("otc-buy-destination-address")).toHaveCount(0);
  const address = dialog.getByTestId("otc-buy-destination-wallet-filled");
  await expect(address).toHaveText(eth);
  await expect(dialog.getByTestId("otc-accept-offer")).toBeEnabled();
  await choices.nth(1).click();
  await expect(choices.nth(1)).toHaveAttribute("aria-pressed", "true");
  await expect(dialog.locator(".feeSummary")).toContainText("Subtotal before route costs 10.3 USDT");
  await expect(address).toHaveText(eth);
  await expect(choices.getByText("TRON")).toHaveCount(0);
});

test("an EVER payer accepts a buy offer with a NEAR receiving address and only an EVER session", async ({ page }) => {
  await mockNearWallet(page);
  const { calls } = await setup(page, {
    takerEver: "500", takerUsdt: null, offerDirection: "buy", sessionEthereum: false,
  });
  const dialog = await openOffer(page, "buy");
  await dialog.getByRole("button", { name: "NEAR", exact: true }).click();
  await expect(dialog.getByTestId("otc-buy-destination-wallet-filled")).toHaveText(nearPayer);
  await dialog.getByTestId("otc-accept-offer").click();
  await expect(page.getByTestId("otc-p2p-deal-id")).toBeVisible();
  expect(calls.find(call => call.path === "/offers/offer-foreign/accept")?.body).toEqual({
    stablecoin_network: "near",
    stablecoin_asset_id: `nep141:${nearToken}`,
    stablecoin_address: nearPayer,
  });
  expect(calls.some(call => call.path.endsWith("/challenge") || call.path.endsWith("/proof"))).toBe(false);
  await expect(page.locator("#near-wallet-selector-modal .nws-modal-wrapper.open")).toHaveCount(0);
});

test("a buy offer shows only destinations available from its booked stablecoin source", async ({ page }) => {
  await mockNearWallet(page);
  const { calls } = await setup(page, {
    takerEver: "500", takerUsdt: null, offerDirection: "buy", bookedNearSource: true,
  });
  const dialog = await openOffer(page, "buy");
  const networks = dialog.getByTestId("otc-buy-destination-network");
  await expect(networks).toHaveCount(1);
  await expect(networks.first()).toHaveText("NEAR");
  await expect(networks.first()).toHaveAttribute("aria-pressed", "true");
  await networks.first().click();
  await expect(dialog.getByTestId("otc-buy-destination-wallet-filled")).toHaveText(nearPayer);
  await dialog.getByTestId("otc-accept-offer").click();
  await expect(page.getByTestId("otc-p2p-deal-id")).toBeVisible();
  expect(calls.find(call => call.path === "/offers/offer-foreign/accept")?.body).toMatchObject({
    stablecoin_network: "near",
    stablecoin_asset_id: `nep141:${nearToken}`,
  });
});

test("a rejected acceptance reports why instead of closing silently", async ({ page }) => {
  await setup(page, { takerEver: "2", takerUsdt: "500", acceptError: "offer is no longer open" });
  const dialog = await openOffer(page);
  await dialog.getByTestId("otc-accept-offer").click();
  await expect(page.getByTestId("otc-error")).toHaveText("offer is no longer open");
  await expect(page.getByTestId("otc-p2p-deal-id")).toHaveCount(0);
});

async function mockNearWallet(page: Page) {
  await page.route(/\/node_modules\/\.vite\/deps\/@near-wallet-selector_core\.js(?:\?|$)/, route => route.fulfill({
    contentType: "application/javascript",
    body: `
      export async function setupWalletSelector() {
        return {
          store: {
            getState: () => ({ accounts: [{ active: true, accountId: ${JSON.stringify(nearPayer)} }] }),
            observable: { subscribe: () => ({ unsubscribe() {} }) },
          },
          wallet: async () => ({
            signAndSendTransaction: async () => {
              window.nearPaymentSignatures += 1;
              await new Promise(resolve => { window.finishSigning = resolve; });
              return { transaction: { hash: ${JSON.stringify(nearHash)} } };
            },
          }),
        };
      }
    `,
  }));
}

test("the original four receiving networks open the Solana picker and return the selected account", async ({ page }, testInfo) => {
  await page.addInitScript(address => {
    window.addEventListener("wallet-standard:app-ready", event => {
      for (const name of ["Trust Wallet", "MetaMask"]) {
        const account = { address, chains: ["solana:mainnet"] };
        (event as CustomEvent).detail.register({
          name, chains: account.chains, accounts: [],
          features: { "standard:connect": { connect: async () => ({ accounts: [account] }) } },
        });
      }
    });
  }, custodyAddresses.solana);
  const { calls } = await setup(page, {
    takerEver: "500", takerUsdt: null, offerDirection: "buy",
    receivingNetworks: ["ethereum", "near", "solana", "ton"],
  });
  const dialog = await openOffer(page, "buy");
  await expect(dialog.getByTestId("otc-buy-destination-network")).toHaveText(["Ethereum", "NEAR", "Solana", "TON"]);
  await expect(dialog.getByRole("textbox")).toHaveCount(0);
  await dialog.getByTestId("otc-accept-offer").scrollIntoViewIfNeeded();
  await page.screenshot({ path: testInfo.outputPath("recipient.png"), animations: "disabled" });
  await dialog.getByRole("button", { name: "Solana", exact: true }).click();
  const picker = page.locator("#wallet-connections");
  await expect(picker.getByRole("button", { name: "Connect with MetaMask" })).toBeVisible();
  await picker.getByRole("button", { name: "Connect with Trust Wallet" }).click();
  await expect(dialog.getByTestId("otc-buy-destination-wallet-filled")).toHaveText(custodyAddresses.solana);
  await dialog.getByTestId("otc-accept-offer").click();
  await expect(page.getByTestId("otc-p2p-deal-id")).toBeVisible();
  expect(calls.find(call => call.path === "/offers/offer-foreign/accept")?.body).toEqual({
    stablecoin_network: "solana", stablecoin_asset_id: "nep141:solana-usdt", stablecoin_address: custodyAddresses.solana,
  });
});
