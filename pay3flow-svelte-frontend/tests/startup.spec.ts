import { expect, test, type Page } from "@playwright/test";

async function prepare(page: Page) {
  await page.route("**/api/**", route => route.fulfill({ status: 503, contentType: "application/json", body: "{}" }));
  await page.addInitScript(() => {
    localStorage.setItem("pay3flow-locale", "en");
    sessionStorage.setItem("test.startup-modes", "[]");
    new MutationObserver(records => {
      for (const record of records) for (const node of record.addedNodes) {
        if (!(node instanceof Element)) continue;
        const overlay = node.matches(".introOverlay") ? node : node.querySelector(".introOverlay");
        if (overlay) {
          const modes = JSON.parse(sessionStorage.getItem("test.startup-modes")!);
          modes.push(overlay.getAttribute("data-startup-mode"));
          sessionStorage.setItem("test.startup-modes", JSON.stringify(modes));
        }
      }
    }).observe(document, { childList: true, subtree: true });
  });
}

const startupModes = (page: Page) => page.evaluate(() => JSON.parse(sessionStorage.getItem("test.startup-modes")!));

test("switching SWAP and OTC never repeats the startup animation", async ({ page }) => {
  await prepare(page);
  await page.goto("/");
  await expect(page.locator('.introOverlay[data-startup-mode="swap"]')).toBeVisible();
  await expect(page.locator(".introOverlay")).toHaveCount(0, { timeout: 6000 });
  for (let cycle = 0; cycle < 2; cycle++) {
    await page.getByRole("link", { name: "OTC EVER", exact: true }).click();
    await expect(page.getByTestId("otc-workspace")).toBeVisible();
    await expect(page.locator(".introOverlay")).toHaveCount(0);
    await page.getByRole("link", { name: "SWAP", exact: true }).click();
    await expect(page.locator(".workspace")).toBeVisible();
    await expect(page.locator(".introOverlay")).toHaveCount(0);
  }
  expect(await startupModes(page)).toEqual(["swap"]);
});

test("OTC shows its slogan once and keeps the requested market on reload", async ({ page }) => {
  await prepare(page);
  await page.route("**/api/hex/**", route => {
    const path = new URL(route.request().url()).pathname;
    return route.fulfill({ json: path.endsWith("/config") ? {
      execution_enabled:false,contract:"orderbook.fi.tg",
      base_token:"nep245:v2_1.omni.hot.tg:4444119_wyixUKCL",quote_token:"nep141:usdt.tether-token.near",
    } : path.endsWith("/snapshot") ? {book:{bids:[],asks:[]},fees:{maker_fee_collectors:[],taker_fee_collectors:[]},fetched_at:new Date().toISOString()} : {transactions:[]} });
  });
  await page.goto("/#/otc?market=GNK-USDT");
  const intro = page.locator(".introOverlay");
  await expect(intro).toHaveAttribute("data-startup-mode", "otc");
  await expect(intro.locator(".introTitle")).toHaveText("Trade on your terms.");
  for (let load = 0; load < 2; load++) {
    if (load === 1) await page.reload();
    await expect(page.getByRole("link", { name: "OTC EVER", exact: true })).toHaveAttribute("aria-current", "page");
    await expect(intro).toHaveCount(0, { timeout: 6000 });
    await expect(page.getByTestId("otc-workspace")).toBeVisible();
    await expect(page.getByTestId("otc-workspace")).toHaveAttribute("data-market", "GNK-USDT");
    await expect(page.getByRole("button", { name: "GNK / USDT" })).toBeVisible();
    await expect(page.locator(".workspace")).toHaveCount(0);
    expect(await startupModes(page)).toEqual(load === 0 ? ["otc"] : []);
  }
});

test("changing modes during the startup cancels it and cleans up the page", async ({ page }) => {
  await prepare(page);
  await page.goto("/");
  await expect(page.locator(".introOverlay")).toBeVisible();
  await page.getByRole("link", { name: "OTC EVER", exact: true }).click();
  await expect(page.getByTestId("otc-workspace")).toBeVisible();
  await expect(page.locator(".introOverlay")).toHaveCount(0);
  await expect(page.locator("html")).not.toHaveClass(/introPlaying/);
  await page.getByRole("link", { name: "SWAP", exact: true }).click();
  await expect(page.locator(".introOverlay")).toHaveCount(0);
  expect(await startupModes(page)).toEqual(["swap"]);
});

test("reduced motion opens OTC directly without a startup overlay", async ({ page }) => {
  await prepare(page);
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto("/#/otc");
  await expect(page.getByTestId("otc-workspace")).toBeVisible();
  await expect(page.locator(".introOverlay")).toHaveCount(0);
  await page.getByRole("link", { name: "SWAP", exact: true }).click();
  await expect(page.locator(".workspace")).toBeVisible();
  expect(await startupModes(page)).toEqual([]);
});
