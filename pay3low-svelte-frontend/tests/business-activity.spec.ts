import { expect, test } from "@playwright/test";

test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("pay3flow-locale", "en"));
});

test("the signed-out B2B workspace asks for a session before showing usage", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  const response = await page.goto("/business/activity");
  expect(response?.headers()["cache-control"]).toContain("no-store");
  await expect(page.getByRole("heading", { level: 1, name: "Activity" })).toBeVisible();
  // No rail, no merchant widgets and no zero totals before a session exists.
  await expect(page.getByRole("navigation", { name: "B2B workspace" })).toHaveCount(0);
  await expect(page.getByRole("heading", { name: "Period totals" })).toHaveCount(0);
  const signIn = page.getByRole("link", { name: "Go to Projects to sign in" });
  await expect(signIn).toBeVisible();
  await signIn.click();
  await expect(page).toHaveURL(/\/business\/projects$/);
  const panel = page.getByRole("region", { name: "Sign in to B2B Projects" });
  await expect(panel.getByRole("heading", { level: 1 })).toHaveText("Sign in to B2B Projects");
  await expect(panel.getByText("You’ll sign a message to verify your wallet.", { exact: true })).toHaveCount(0);
  const headerConnect = page.getByRole("banner").getByRole("button", { name: "Connect wallet", exact: true });
  const panelConnect = panel.getByRole("button", { name: "Connect wallet", exact: true });
  await expect(panelConnect).toBeEnabled({ timeout: 15_000 });
  await expect(headerConnect).toBeVisible();
  await expect(panelConnect.locator("img")).toHaveAttribute("src", "/icons/ui/wallet-connect.svg");
  await headerConnect.click();
  const walletDialog = page.getByRole("dialog", { name: "Wallet connections" });
  await expect(walletDialog).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(walletDialog).toBeHidden();
  await expect.poll(async () => {
    const box = await panel.boundingBox();
    const viewport = page.viewportSize();
    const header = await page.getByRole("banner").boundingBox();
    if (!box || !viewport || !header) return false;
    const centerY = (header.y + header.height + viewport.height) / 2;
    return Math.abs(box.x + box.width / 2 - viewport.width / 2) <= 1
      && Math.abs(box.y + box.height / 2 - centerY) <= 1;
  }).toBe(true);
  await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
});

test("/business opens the projects dashboard", async ({ page }) => {
  await page.goto("/business");
  await expect(page).toHaveURL(/\/business\/projects$/);
});

test("the API docs search, show examples and export the B2B contract", async ({ page }) => {
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  await page.goto("/business/docs");
  await expect(page.getByRole("heading", { name: "API documentation", level: 1 })).toBeVisible();
  await expect(page.getByRole("heading", { name: "Create a hosted checkout" })).toBeVisible();
  await expect(page.getByText("input.amount", { exact: true })).toBeVisible();
  await expect(page.getByText("Project test token", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Copy cURL" }).click();
  await expect(page.getByRole("status")).toHaveText("Copied");
  const command = await page.evaluate(() => navigator.clipboard.readText());
  expect(command).toContain('curl -X POST "${PAY3FLOW_API_URL}/api/v1/payments"');
  expect(command).toContain('Authorization: Bearer ${PAY3FLOW_TOKEN}');
  expect(command).toContain('"amount": "12.5"');

  const search = page.getByRole("searchbox", { name: "Search endpoints" });
  await search.fill("GET /api/v1/transfers");
  await expect(page.getByRole("heading", { name: "Get a transfer" })).toBeVisible();
  await expect(page.getByText("path · string · required")).toBeVisible();
  await search.fill("Service health");
  await expect(page.getByRole("heading", { name: "No matching endpoints" })).toBeVisible();
  await page.getByRole("button", { name: "Clear search" }).click();
  await expect(page.getByRole("heading", { name: "Create a hosted checkout" })).toBeVisible();
  await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);

  const download = page.getByRole("link", { name: "Download OpenAPI JSON" });
  const response = await page.request.get((await download.getAttribute("href"))!);
  expect(response.ok()).toBe(true);
  const spec = await response.json();
  expect(Object.keys(spec.paths)).toEqual(["/api/v1/payments", "/api/v1/transfers/{id}"]);
  expect(Object.keys(spec.components.schemas).sort()).toEqual(["Asset", "Checkout", "CheckoutRequest"]);

  await page.goto("/business/docs#get-api-v1-transfers-id");
  await expect(page.getByRole("heading", { name: "Get a transfer" })).toBeVisible();
});

test("B2B signs in with the selected Ethereum wallet after declining another", async ({ page }) => {
  const firstAddress = `0x${"11".repeat(20)}`;
  const secondAddress = `0x${"22".repeat(20)}`;
  await page.addInitScript(({ firstAddress, secondAddress }) => {
    const wallets = [
      { name: "First Wallet", address: firstAddress, uuid: "1b22b147-92ce-4166-8a13-c7c03994c101" },
      { name: "Second Wallet", address: secondAddress, uuid: "1b22b147-92ce-4166-8a13-c7c03994c102" },
    ];
    for (const [index, { name, address, uuid }] of wallets.entries()) {
      let connected = false;
      const provider = {
        on() {},
        removeListener() {},
        async request({ method, params }: { method: string; params?: string[] }) {
          if (method === "eth_chainId") return "0x1";
          if (method === "eth_accounts") return connected ? [address] : [];
          if (method === "eth_requestAccounts") { connected = true; return [address]; }
          if (method === "personal_sign") {
            const message = (params?.[0]?.slice(2).match(/.{2}/g) ?? [])
              .map(byte => String.fromCharCode(parseInt(byte, 16))).join("");
            if (params?.[1] !== address || !message.includes(`Chain: ethereum\nAddress: ${address}`)) {
              throw new Error("Wrong sign-in challenge");
            }
            if (index === 0) throw Object.assign(new Error("Sign-in declined"), { code: 4001 });
            return `0x${"11".repeat(65)}`;
          }
          throw Object.assign(new Error(`Unsupported RPC method: ${method}`), { code: 4200 });
        },
      };
      window.addEventListener("eip6963:requestProvider", () => {
        window.dispatchEvent(new CustomEvent("eip6963:announceProvider", { detail: {
          info: { uuid, name, rdns: `test.wallet${index}`, icon: "data:image/svg+xml,<svg/>" },
          provider,
        } }));
      });
    }
  }, { firstAddress, secondAddress });

  await page.goto("/business/projects");
  const connect = page.getByRole("region", { name: "Sign in to B2B Projects" })
    .getByRole("button", { name: "Connect wallet", exact: true });
  const walletDialog = page.getByRole("dialog", { name: "Wallet connections" });
  const ethereum = walletDialog.getByRole("button", { name: "Connect Ethereum wallet", exact: true });
  const picker = walletDialog.getByRole("region", { name: "Choose a compatible wallet" });
  await connect.click();
  await expect(walletDialog.getByRole("button", { name: "Connect BNB Smart Chain wallet" })).toHaveCount(0);
  await ethereum.click();
  await expect(picker.getByRole("button", { name: "First Wallet" })).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(picker).toBeHidden();
  await expect(ethereum).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(walletDialog).toBeHidden();
  await expect(connect).toBeFocused();

  const firstChallenge = page.waitForRequest(request => request.url().endsWith("/wallet/challenge"));
  await connect.click();
  await ethereum.click();
  await picker.getByRole("button", { name: "First Wallet" }).click();
  expect((await firstChallenge).postDataJSON()).toEqual({ address: firstAddress });
  await expect(page.getByRole("alert")).toContainText("Sign-in declined");

  const secondChallenge = page.waitForRequest(request => request.url().endsWith("/wallet/challenge"));
  await connect.click();
  await ethereum.click();
  await picker.getByRole("button", { name: "Second Wallet" }).click();
  expect((await secondChallenge).postDataJSON()).toEqual({ address: secondAddress });
  await expect(page.getByRole("navigation", { name: "B2B workspace" })).toBeVisible();
});

/** Signed in against the B2B portal fixture: the keys table and usage charts. */
test.describe("merchant dashboard with data", () => {
  test.beforeEach(async ({ page }) => {
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.addInitScript(() => {
      const address = "T9yD14Nj9j7xAB4dbGeiX9h8unkKHxuWwb";
      Object.defineProperty(window, "tronLink", { value: {
        tronWeb: {
          ready: true,
          defaultAddress: { base58: address },
          fullNode: { host: "https://api.trongrid.io" },
          trx: {
            async signMessageV2(message: string) {
              if (!message.includes(`Chain: tron\nAddress: ${address}`)) throw new Error("Wrong sign-in challenge");
              return `0x${"11".repeat(65)}`;
            },
          },
        },
      } });
    });
    await page.goto("/business/projects");
    await page.getByRole("region", { name: "Sign in to B2B Projects" })
      .getByRole("button", { name: "Connect wallet", exact: true }).click();
    await page.getByRole("dialog", { name: "Wallet connections" })
      .getByRole("button", { name: "Connect TRON wallet", exact: true }).click();
    await expect(page.getByRole("navigation", { name: "B2B workspace" })).toBeVisible();
  });

  test("the keys table shows the daily limit, today's usage and last use", async ({ page }) => {
    const workspace = page.getByRole("navigation", { name: "B2B workspace" });
    await expect(page.getByRole("heading", { name: "Dashboard", level: 1 })).toBeVisible();
    await expect(workspace.getByRole("link", { name: "Projects", exact: true })).toHaveAttribute("aria-current", "page");
    const menu = await workspace.boundingBox();
    const content = await page.getByRole("main").boundingBox();
    const viewport = page.viewportSize();
    if (!menu || !content || !viewport) throw new Error("The dashboard layout was not rendered.");
    if (viewport.width >= 960) {
      expect(menu.x + menu.width).toBeLessThan(content.x);
    } else {
      expect(menu.y + menu.height).toBeLessThan(content.y);
    }
    await expect(page.getByRole("banner").getByRole("link", { name: "B2B", exact: true })).toBeVisible();
    await expect(page.getByRole("main").getByText("B2B", { exact: true })).toHaveCount(0);
    await expect(workspace.getByText("B2B", { exact: true })).toHaveCount(0);
    const table = page.getByRole("table", { name: "Project API tokens" });
    await expect(table).toBeVisible();
    const checkout = table.getByRole("row", { name: /Checkout/ });
    await expect(checkout).toContainText("sk_test_a1b2c3d4…");
    await expect(checkout).toContainText("5,000");
    await expect(checkout).toContainText("4,200");
    await expect(checkout).toContainText("2026-12-10 07:30 UTC");
    await expect(page.getByRole("meter", { name: "Checkout requests today" }))
      .toHaveAttribute("aria-valuenow", "4200");
    await expect(table.getByRole("row", { name: /Status reader/ })).toContainText("No limit");
    await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await workspace.getByRole("link", { name: "API docs", exact: true }).click();
    await expect(page.getByRole("heading", { name: "API documentation", level: 1 })).toBeVisible();
    await expect(workspace.getByRole("link", { name: "API docs", exact: true })).toHaveAttribute("aria-current", "page");
    if (viewport.width >= 960) {
      await page.setViewportSize({ width: viewport.width, height: 480 });
      await page.evaluate(() => window.scrollTo(0, 300));
      const sidebar = page.locator(".workspaceControls");
      await expect.poll(async () => Math.abs((await sidebar.boundingBox())!.y - 24)).toBeLessThan(2);
    }
  });

  test("Projects offers only the configured key environment", async ({ page }) => {
    await page.getByRole("button", { name: "Create API token" }).click();
    const environment = page.getByLabel("Environment", { exact: true });
    await expect(environment).toHaveValue("test");
    await expect(environment.locator('option[value="live"]')).toBeDisabled();
  });

  test("activity charts the request mix, latency and per-key limits", async ({ page }) => {
    const activityLink = page.getByRole("link", { name: "Activity", exact: true });
    await expect(activityLink).toHaveCount(1);
    await activityLink.click();
    await expect(page.getByRole("heading", { level: 1, name: "Activity" })).toBeVisible();
    await expect(activityLink).toHaveAttribute("aria-current", "page");
    await expect(page.getByRole("main").getByText("B2B", { exact: true })).toHaveCount(0);

    const totals = page.getByRole("region", { name: "Period totals" });
    await expect(totals.getByText("2,800", { exact: true })).toBeVisible();
    await expect(totals.getByText("3.0%", { exact: true })).toBeVisible();
    await expect(totals.getByText("120 ms", { exact: true })).toBeVisible();
    await expect(totals.getByText("p95 480 ms")).toBeVisible();

    // Seven day columns, each announcing its own status breakdown.
    const columns = page.getByRole("button", { name: /requests ·/ });
    await expect(columns).toHaveCount(7);
    await expect(columns.last()).toHaveAccessibleName(/\(partial\)/);
    await columns.first().hover();
    await expect(page.getByRole("status")).toContainText("2xx/3xx 88");

    await expect(page.getByText("Aggregated through")).toBeVisible();
    await expect(page.getByRole("meter", { name: "Checkout requests today" }))
      .toHaveAttribute("aria-valuemax", "5000");
    await expect(page.getByText("800 left today")).toBeVisible();

    await page.getByRole("button", { name: "24 hours" }).click();
    await expect(page.getByRole("button", { name: /requests ·/ })).toHaveCount(24);
    await expect(totals.getByText("240", { exact: true })).toBeVisible();

    await page.getByRole("button", { name: "Sign out", exact: true }).click();
    await expect(page.getByRole("heading", { name: "Sign in to B2B Projects", exact: true })).toBeVisible();
    await expect(page.getByRole("navigation", { name: "B2B workspace" })).toHaveCount(0);
  });
});
