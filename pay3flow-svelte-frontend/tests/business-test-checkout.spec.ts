import { expect, test } from "@playwright/test";

test("the public API reference does not offer project test keys", async ({ page }) => {
  await page.goto("/business/test-payment");
  await expect(page).toHaveURL(/\/business\/docs#test-checkout$/);
  await expect(page.getByRole("heading", { name: "API documentation" })).toBeVisible();
  await expect(page.getByLabel("Test API key")).toHaveCount(0);
});

test("creates a Sepolia checkout from API docs using a selected key ID", async ({ page, baseURL }) => {
  await page.context().addCookies([{
    name: "pay3flow_business_session", value: `b2b_wallet_${"c".repeat(64)}`, url: baseURL,
  }]);
  await page.goto("/business/docs#test-checkout");
  const keys = page.getByLabel("Test API key");
  await expect(keys.locator("option")).toHaveText(["Select a test key", "Checkout (sk_test_a1b2c3d4…)"]);
  await keys.selectOption("22222222-2222-4222-8222-222222222222");
  await page.getByLabel("Testnet route").selectOption("ethereum");
  await page.getByLabel("Recipient address on Base Sepolia").fill(`0x${"a".repeat(40)}`);
  await page.getByLabel("Refund address on Ethereum Sepolia").fill(`0x${"b".repeat(40)}`);
  const pendingRequest = page.waitForRequest(request => request.url().endsWith("/test-checkout"));
  await page.getByRole("button", { name: "Create test payment link" }).click();
  const request = await pendingRequest;
  expect(request.url()).toContain("/tokens/22222222-2222-4222-8222-222222222222/");
  expect(request.headers()["authorization"]).toBeUndefined();
  expect(request.headers()["idempotency-key"]).toMatch(/^[a-f0-9-]+$/);
  expect(request.postDataJSON()).toEqual({ source: "ethereum", amount: "2", recipient: `0x${"a".repeat(40)}`, refund_address: `0x${"b".repeat(40)}` });
  await expect(page.getByRole("link", { name: "Open checkout" })).toHaveAttribute("href", `${baseURL}/pay/${"d".repeat(64)}`);
  await expect(page.getByText("Send 2.02 test USDC on Ethereum Sepolia to deliver 2 test USDT on Base Sepolia.")).toBeVisible();
});
