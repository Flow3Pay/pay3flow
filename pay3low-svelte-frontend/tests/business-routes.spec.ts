import { randomBytes } from "node:crypto";
import { expect, test } from "@playwright/test";

test("the route comparison requires a pilot merchant session", async ({ page }) => {
  const response = await page.goto("/business/routes");
  expect(response?.status()).toBe(404);
  await expect(page.getByRole("button", { name: "Compare routes" })).toHaveCount(0);
});

test("compares direct and estimated cascade routes before creating a firm link", async ({ page, baseURL }) => {
  await page.context().addCookies([{
    name: "pay3flow_business_session",
    value: `b2b_wallet_${"c".repeat(64)}`,
    url: baseURL,
  }]);
  await page.goto("/business/routes");
  await page.getByLabel("Amount to receive in TON").fill("150");
  await page.getByLabel("Recipient address on TON").fill(`0:${randomBytes(32).toString("hex")}`);
  await page.getByLabel("Refund address on TRON").fill("TD5gsCwxykWsLN9aPrq2TAfNjByuZKYp4E");
  await page.getByRole("button", { name: "Compare routes" }).click();
  await expect(page.getByText("via USDC on Base")).toBeVisible();
  await expect(page.getByText("Estimate only")).toBeVisible();

  const request = page.waitForRequest(request => request.url().endsWith("/routes/checkout"));
  await page.getByRole("button", { name: "Create payment link" }).click();
  expect((await request).headers()["idempotency-key"]).toMatch(/^[a-f0-9-]+$/);
  await expect(page.getByRole("heading", { name: "Payment link is ready" })).toBeVisible();
  await expect(page.getByText("151.25 USDT → 150 TON via Relay")).toBeVisible();
  await expect(page.getByRole("link", { name: "Open payment link" })).toHaveAttribute("href", /^https:\/\/pay3flow.test\/pay\/[a-f0-9]{64}$/);
  await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
});
