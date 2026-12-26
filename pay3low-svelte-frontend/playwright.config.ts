import { defineConfig, devices } from "@playwright/test";

const port = process.env.PLAYWRIGHT_PORT ?? "3000";
const baseURL = `http://127.0.0.1:${port}`;
const sharePort = process.env.PLAYWRIGHT_SHARE_PORT ?? "8091";
const b2bPort = process.env.PLAYWRIGHT_B2B_PORT ?? "8092";
const chromiumExecutable = process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE;

export default defineConfig({
  testDir: "./tests",
  fullyParallel: true,
  retries: process.env.CI ? 2 : 0,
  reporter: "list",
  use: {
    baseURL,
    trace: "on-first-retry",
    launchOptions: {
      executablePath: chromiumExecutable,
      // Anonymous registration must not contact the IP location service in browser tests.
      args: ["--host-resolver-rules=MAP ipwho.is ~NOTFOUND"],
    },
  },
  projects: [
    { name: "chromium", use: { ...devices["Desktop Chrome"] } },
    { name: "mobile", use: { ...devices["Pixel 7"] } },
  ],
  webServer: [{
    command: "node tests/share-backend-fixture.mjs",
    url: `http://127.0.0.1:${sharePort}/health`,
    reuseExistingServer: !process.env.CI,
    timeout: 30_000,
  }, {
    command: "node tests/b2b-portal-fixture.mjs",
    url: `http://127.0.0.1:${b2bPort}/health`,
    reuseExistingServer: !process.env.CI,
    timeout: 30_000,
  }, {
    env: {
      PUBLIC_TONCONNECT_MANIFEST_URL: `${baseURL}/tonconnect-manifest.json`,
      SHARE_API_URL: `http://127.0.0.1:${sharePort}`,
      B2B_API_URL: `http://127.0.0.1:${b2bPort}`,
      PUBLIC_AURORA_INTENTS_API_KEY: "playwright-widget-key",
    },

    command: process.env.PLAYWRIGHT_USE_PREBUILT_VENDOR === "1"
      ? `test -f static/vendor/hex-hot-kit.js && node node_modules/vite/bin/vite.js --host 127.0.0.1 --port ${port}`
      : `pnpm run dev --host 127.0.0.1 --port ${port}`,
    url: baseURL,
    reuseExistingServer: !process.env.CI,
    timeout: Number(process.env.PLAYWRIGHT_STARTUP_TIMEOUT ?? 120_000),
  }],
});
