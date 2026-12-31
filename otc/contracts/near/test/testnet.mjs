// NEAR testnet end-to-end harness for the two OTC Intents contracts.
//
// It bootstraps throwaway wallets on testnet, tops up the deployer through
// https://near-faucet.io/ with Playwright, deploys test USDT and a mock
// Intents vault, deploys the pinned direct/swap contracts, then settles:
//   1. a direct NEAR USDT trade (seller payout, fee reserve, profit, costs),
//   2. an unmatched buy order refund,
//   3. a signed 1Click quote route through the swap contract (when fresh).
//
// Run from the repository root:
//   (cd otc/contracts/near/test && npm install --no-package-lock)
//   node otc/contracts/near/test/testnet.mjs
// The harness builds the testnet wasm variants itself (set
// OTC_TESTNET_SKIP_BUILD=1 to reuse existing artifacts).
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash, randomBytes, randomUUID } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const near = require("@near-js/transactions");
const { KeyPair } = require("@near-js/crypto");
const { baseDecode, baseEncode } = require("@near-js/utils");
const { chromium } = require("playwright-core");

const __dirname = dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = resolve(__dirname, "../../../..");
const CONTRACT_ROOT = resolve(__dirname, "..");
const STATE_FILE = process.env.OTC_TESTNET_STATE || join(__dirname, ".state", "testnet.json");
const RPC_URL = process.env.NEAR_TESTNET_RPC_URL || "https://test.rpc.fastnear.com";
const FAUCET_URL = process.env.NEAR_FAUCET_URL || "https://near-faucet.io/";
const HELPER_URL = process.env.NEAR_TESTNET_HELPER_URL || "https://helper.testnet.near.org/account";
const FIXTURE_FILE = join(REPO_ROOT, "experiments", "fixtures", "signed-sol.json");
const EMPTY_CODE_HASH = "11111111111111111111111111111111";
const TGAS = 10n ** 12n;
const NEAR = 10n ** 24n;

// Contract and wallet accounts are subaccounts of the deployer. The harness
// builds the `testnet` wasm variants with the deployer-derived token and
// Intents account IDs passed through OTC_TESTNET_USDT / OTC_TESTNET_INTENTS,
// while Intents asset IDs (and signed 1Click quote verification) stay
// identical to mainnet. Only the deployer itself needs helper.testnet.near.org
// and the faucet; subaccounts are created by the deployer directly.
let TOKEN = "";
let INTENTS = "";
let DIRECT = "";
let SWAP = "";
let FEES = "";
let COSTS = "";
let BUYER = "";
let BUYER_PAYMENT = "";
let SELLER = "";

function setAccounts(deployerId) {
  const sub = (name) => `${name}.${deployerId}`;
  TOKEN = sub("usdt");
  INTENTS = sub("intents");
  DIRECT = sub("direct");
  SWAP = sub("swap");
  FEES = sub("fees");
  COSTS = sub("costs");
  BUYER = sub("buyer");
  BUYER_PAYMENT = sub("buyer-payment");
  SELLER = sub("seller");
}

const BPS = 600n;
const EXECUTION = 1000n;
const NET = 5150000n;
const BUDGET = 5500000n;
const EVER = 1000000000n;
const SERVICE_FEE = (NET * BPS + 9999n) / 10000n;
const GROSS = BUDGET + SERVICE_FEE + EXECUTION;
const FUEL_MINIMUM = NEAR;
const FUEL_TARGET = NEAR + NEAR / 10n;
const FUEL_MAX_PRICE = "500000";

const action = near.actionCreators;
const sha256 = (bytes) => createHash("sha256").update(bytes).digest();
const tag = (bytes = 6) => randomBytes(bytes).toString("hex");
const call = (method, args, deposit = 0n, gas = 160n) =>
  action.functionCall(method, args, BigInt(gas) * TGAS, deposit);

function log(message) {
  console.log(`[testnet] ${message}`);
}

function mustExist(path, hint) {
  if (!existsSync(path)) throw new Error(`missing ${path}${hint ? ` (${hint})` : ""}`);
}

function wasmPaths() {
  return {
    direct: join(CONTRACT_ROOT, "target", "otc-direct-testnet.wasm"),
    swap: join(CONTRACT_ROOT, "target", "otc-swap-testnet.wasm"),
    token: join(CONTRACT_ROOT, "test-contracts", "target", "wasm32-unknown-unknown", "release", "test_ft.wasm"),
    intents: join(CONTRACT_ROOT, "test-contracts", "target", "wasm32-unknown-unknown", "release", "mock_intents.wasm"),
  };
}

function buildTestnetWasm() {
  const env = { ...process.env, OTC_TESTNET_USDT: TOKEN, OTC_TESTNET_INTENTS: INTENTS };
  const output = join(CONTRACT_ROOT, "target", "wasm32-unknown-unknown", "release", "otc_intents.wasm");
  const targets = [
    ["testnet", join(CONTRACT_ROOT, "target", "otc-direct-testnet.wasm")],
    ["swap,testnet", join(CONTRACT_ROOT, "target", "otc-swap-testnet.wasm")],
  ];
  for (const [features, artifact] of targets) {
    log(`building wasm --features ${features} for ${TOKEN} / ${INTENTS}`);
    const result = spawnSync(
      process.env.CARGO_BIN || "cargo",
      ["build", "--locked", "--release", "--target", "wasm32-unknown-unknown", "--features", features],
      { cwd: CONTRACT_ROOT, env, stdio: "inherit" },
    );
    if (result.status !== 0) throw new Error(`cargo build --features ${features} failed`);
    copyFileSync(output, artifact);
  }
}

function loadState() {
  if (!existsSync(STATE_FILE)) return { network: "testnet", accounts: {} };
  return JSON.parse(readFileSync(STATE_FILE, "utf8"));
}

function saveState(state) {
  mkdirSync(dirname(STATE_FILE), { recursive: true });
  writeFileSync(STATE_FILE, JSON.stringify(state, null, 2));
}

async function rpc(method, params) {
  for (let attempt = 0; attempt < 6; ++attempt) {
    let response;
    try {
      response = await fetch(RPC_URL, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }),
      });
    } catch (error) {
      if (attempt === 5) throw error;
      await delay(1000 * (attempt + 1));
      continue;
    }
    if (response.status === 429 || response.status >= 500) {
      if (attempt === 5) throw new Error(`RPC ${method} HTTP ${response.status}`);
      await delay(1500 * (attempt + 1));
      continue;
    }
    const body = await response.json();
    if (body.error) {
      const error = new Error(`${method}: ${JSON.stringify(body.error)}`);
      error.rpcError = body.error;
      throw error;
    }
    return body.result;
  }
  throw new Error(`RPC ${method} failed`);
}

async function viewAccount(accountId) {
  try {
    return await rpc("query", { request_type: "view_account", finality: "final", account_id: accountId });
  } catch (error) {
    const serialized = JSON.stringify(error.rpcError || error.message);
    if (serialized.includes("UNKNOWN_ACCOUNT") || serialized.includes("does not exist while viewing")) return null;
    throw error;
  }
}

async function view(accountId, methodName, args = {}) {
  const result = await rpc("query", {
    request_type: "call_function",
    finality: "final",
    account_id: accountId,
    method_name: methodName,
    args_base64: Buffer.from(JSON.stringify(args)).toString("base64"),
  });
  const bytes = Array.isArray(result.result)
    ? Buffer.from(result.result)
    : Buffer.from(result.result || "", "base64");
  return bytes.length ? JSON.parse(bytes.toString("utf8")) : null;
}

async function accessKeys(accountId) {
  return (
    await rpc("query", {
      request_type: "view_access_key_list",
      finality: "final",
      account_id: accountId,
    })
  ).keys;
}

async function send(signer, receiver, actions, key) {
  const publicKey = key.getPublicKey();
  for (let attempt = 0; ; ++attempt) {
    const access = await rpc("query", {
      request_type: "view_access_key",
      finality: "optimistic",
      account_id: signer,
      public_key: publicKey.toString(),
    });
    const transaction = near.createTransaction(
      signer,
      publicKey,
      receiver,
      BigInt(access.nonce) + 1n,
      actions,
      baseDecode(access.block_hash),
    );
    const { signature } = key.sign(sha256(transaction.encode()));
    const signed = new near.SignedTransaction({
      transaction,
      signature: new near.Signature({ keyType: 0, data: signature }),
    });
    try {
      const result = await rpc("broadcast_tx_commit", [Buffer.from(signed.encode()).toString("base64")]);
      if (result.status?.Failure) throw new Error(JSON.stringify(result.status.Failure));
      return result.receipts_outcome.map((receipt) => receipt.outcome.status.Failure).filter(Boolean);
    } catch (error) {
      const text = JSON.stringify(error.rpcError || error.message);
      const transient = text.includes('"Expired"') || text.includes("InvalidNonce") || text.includes("Timeout");
      if (attempt < 5 && transient) {
        log(`retrying transaction after ${text.slice(0, 100)}`);
        await delay(1000 * (attempt + 1));
        continue;
      }
      throw error;
    }
  }
}

async function sendOk(signer, receiver, actions, key) {
  const failures = await send(signer, receiver, actions, key);
  assert.deepEqual(failures, [], JSON.stringify(failures));
}

async function expectFailure(promise, pattern) {
  let result;
  try {
    result = await promise;
  } catch (error) {
    result = error;
  }
  const text = result instanceof Error ? result.message : JSON.stringify(result);
  assert.match(text, pattern, `expected failure matching ${pattern}, got: ${text}`);
}

async function waitFor(check, timeoutMs, label) {
  const deadline = Date.now() + timeoutMs;
  let last;
  while (Date.now() < deadline) {
    last = await check();
    if (last) return last;
    await delay(1500);
  }
  throw new Error(`timeout waiting for ${label}`);
}

function findChromium() {
  const candidates = [
    process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE,
    "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe",
    "C:\\Program Files (x86)\\Google\\Chrome\\Application\\chrome.exe",
    "C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe",
    "C:\\Program Files\\Microsoft\\Edge\\Application\\msedge.exe",
    "/usr/bin/google-chrome",
    "/usr/bin/chromium",
    "/usr/bin/chromium-browser",
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  ].filter(Boolean);
  return candidates.find((candidate) => existsSync(candidate));
}

async function requestFaucet(accountId) {
  const executablePath = findChromium();
  const browser = await chromium.launch({
    headless: true,
    executablePath,
    args: ["--no-sandbox"],
  });
  try {
    const page = await browser.newPage();
    await page.goto(FAUCET_URL, { waitUntil: "networkidle", timeout: 60000 });
    // The amount field is populated by React after hydration. Waiting for it
    // avoids submitting the still-static form before the submit handler exists.
    await page.waitForFunction(
      () => document.querySelector("#amount")?.value === "2",
      null,
      { timeout: 30000 },
    );
    await page.locator("#account").fill(accountId);
    await page.locator("#amount").fill("2");
    await page.locator('form button[type="submit"]').click();
    try {
      await page.waitForFunction(() => /SUCCESS|ERROR/i.test(document.body.innerText), null, {
        timeout: 180000,
      });
    } catch (error) {
      const body = await page.locator("body").innerText().catch(() => "");
      throw new Error(`near-faucet.io did not report success: ${body.slice(0, 500)}`);
    }
    const bodyText = await page.locator("body").innerText().catch(() => "");
    if (!/SUCCESS/i.test(bodyText)) {
      throw new Error(`near-faucet.io did not report success: ${bodyText.slice(0, 500)}`);
    }
    const link = page.getByRole("link", { name: /Go to the transaction/i });
    const href = (await link.count()) ? await link.first().getAttribute("href") : null;
    return { txUrl: href };
  } finally {
    await browser.close();
  }
}

async function createViaHelper(accountId, publicKey) {
  let retries = 0;
  const maxRetries = 2;
  const baseDelay = 5000;
  
  while (retries <= maxRetries) {
    try {
      const response = await fetch(HELPER_URL, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ newAccountId: accountId, newAccountPublicKey: publicKey }),
      });
      const text = await response.text();
      if (!response.ok) throw new Error(`helper create ${accountId} failed: HTTP ${response.status} ${text.slice(0, 500)}`);
      await waitFor(() => viewAccount(accountId), 30000, `account ${accountId} visibility`);
      return;
    } catch (error) {
      if (retries >= maxRetries) {
        throw error;
      }
      const delay = baseDelay * Math.pow(2, retries);
      log(`Retry ${retries + 1}/${maxRetries} for helper creation of ${accountId} after ${delay}ms: ${error}`);
      await new Promise(resolve => setTimeout(resolve, delay));
      retries++;
    }
  }
}

async function ensureDeployer(state) {
  if (!state.deployer) {
    const accountId = `otc-wallet-${tag()}.testnet`;
    const key = KeyPair.fromRandom("ed25519");
    log(`creating deployer account ${accountId}`);
    await createViaHelper(accountId, key.getPublicKey().toString());
    state.deployer = { accountId, secret: key.toString() };
    saveState(state);

    const before = BigInt((await viewAccount(accountId)).amount);
    log(`requesting testnet NEAR through ${FAUCET_URL} with Playwright`);
    const faucet = await requestFaucet(accountId);
    await waitFor(
      async () => {
        const account = await viewAccount(accountId);
        return account && BigInt(account.amount) > before + NEAR;
      },
      90000,
      "faucet credit",
    );
    log(`faucet confirmed ${faucet.txUrl || ""}`.trim());
  }

  const accountId = state.deployer.accountId;
  const key = KeyPair.fromString(state.deployer.secret);
  setAccounts(accountId);
  const target = 21n * NEAR;
  let balance = BigInt((await viewAccount(accountId)).amount);
  log(`deployer ${accountId} balance ${Number(balance) / 1e24} NEAR`);
  for (let i = 0; balance < target && i < 10; ++i) {
    log(`requesting testnet NEAR through ${FAUCET_URL} (top-up ${i + 1})`);
    const before = balance;
    try {
      const faucet = await requestFaucet(accountId);
      await waitFor(
        async () => {
          balance = BigInt((await viewAccount(accountId)).amount);
          return balance > before;
        },
        60000,
        "faucet top-up",
      );
      log(`faucet confirmed ${faucet.txUrl || ""}`.trim());
    } catch (error) {
      log(`faucet top-up failed: ${error.message}`);
      break;
    }
  }
  assert.ok(balance >= 20n * NEAR, `deployer balance too low: ${balance}; fund ${accountId} with testnet NEAR`);
  return key;
}

async function createSubAccount(state, deployerKey, accountId, balance) {
  const key = KeyPair.fromRandom("ed25519");
  log(`creating account ${accountId} with ${Number(balance) / 1e24} NEAR`);
  await sendOk(
    state.deployer.accountId,
    accountId,
    [
      action.createAccount(),
      action.transfer(BigInt(balance)),
      action.addKey(key.getPublicKey(), action.fullAccessKey()),
    ],
    deployerKey,
  );
  state.accounts[accountId] = { secret: key.toString() };
  saveState(state);
  return key;
}

async function ensureWallet(state, deployerKey, accountId, balance) {
  if (state.accounts[accountId]?.secret) return;
  if (await viewAccount(accountId)) {
    throw new Error(`account ${accountId} exists without a recorded key in ${STATE_FILE}`);
  }
  await createSubAccount(state, deployerKey, accountId, balance);
}

async function ensureSingleTxContract(state, deployerKey, { id, wasmPath, balance, initArgs }) {
  if (await viewAccount(id)) return false;
  const key = await createSubAccount(state, deployerKey, id, balance);
  log(`deploying ${id} (${(readFileSync(wasmPath).length / 1024).toFixed(0)} KiB)`);
  await sendOk(
    id,
    id,
    [action.deployContract(readFileSync(wasmPath)), call("new", initArgs, 0, 40)],
    key,
  );
  return true;
}

async function ensureSelfDeployedContract(state, deployerKey, { id, wasmPath, balance, initArgs, seal }) {
  const existing = await viewAccount(id);
  if (existing && existing.code_hash !== EMPTY_CODE_HASH) return;
  let key;
  if (state.accounts[id]?.secret) {
    key = KeyPair.fromString(state.accounts[id].secret);
  } else {
    if (existing) throw new Error(`account ${id} exists without a recorded key in ${STATE_FILE}`);
    key = await createSubAccount(state, deployerKey, id, balance);
  }
  const info = await waitFor(() => viewAccount(id), 30000, `created account ${id}`);
  if (info.code_hash === EMPTY_CODE_HASH) {
    log(`deploying and sealing ${id}`);
    const actions = [
      action.deployContract(readFileSync(wasmPath)),
      call("new", initArgs, 0, 50),
      ...(await seal(key)),
    ];
    await sendOk(id, id, actions, key);
    delete state.accounts[id];
    saveState(state);
  }
}

async function ensureContracts(state, deployerKey, wasm) {
  await ensureWallet(state, deployerKey, FEES, (NEAR * 2n) / 10n);
  await ensureWallet(state, deployerKey, COSTS, (NEAR * 2n) / 10n);
  await ensureWallet(state, deployerKey, BUYER, (NEAR * 2n) / 10n);
  await ensureWallet(state, deployerKey, BUYER_PAYMENT, NEAR / 20n);
  await ensureWallet(state, deployerKey, SELLER, (NEAR * 2n) / 10n);

  const tokenDeployed = await ensureSingleTxContract(state, deployerKey, {
    id: TOKEN,
    wasmPath: wasm.token,
    balance: 2n * NEAR,
    initArgs: { owner_id: state.deployer.accountId },
  });
  if (tokenDeployed) log(`deployed test USDT token at ${TOKEN}`);
  const metadata = await waitFor(
    async () => {
      try {
        return await view(TOKEN, "ft_metadata", {});
      } catch {
        return null;
      }
    },
    30000,
    `token metadata at ${TOKEN}`,
  );
  assert.equal(metadata.symbol, "USDT");
  assert.equal(metadata.decimals, 6);

  const intentsDeployed = await ensureSingleTxContract(state, deployerKey, {
    id: INTENTS,
    wasmPath: wasm.intents,
    balance: 2n * NEAR,
    initArgs: {},
  });
  if (intentsDeployed) log(`deployed mock Intents vault at ${INTENTS}`);
  await waitFor(
    async () => {
      try {
        return typeof (await view(INTENTS, "mt_balance_of", { account_id: BUYER, token_id: `nep141:${TOKEN}` })) === "string";
      } catch {
        return false;
      }
    },
    30000,
    `mock Intents state at ${INTENTS}`,
  );

  if (!state.commandKey) {
    state.commandKey = { secret: KeyPair.fromRandom("ed25519").toString() };
    saveState(state);
  }
  const commandKey = KeyPair.fromString(state.commandKey.secret);

  await ensureSelfDeployedContract(state, deployerKey, {
    id: SWAP,
    wasmPath: wasm.swap,
    balance: 4n * NEAR,
    initArgs: { escrow: DIRECT },
    seal: async (swapKey) => [action.deleteKey(swapKey.getPublicKey())],
  });
  const swapConfig = await waitFor(
    async () => {
      try {
        const config = await view(SWAP, "config", {});
        return config?.version === 5 ? config : null;
      } catch {
        return null;
      }
    },
    30000,
    `swap config at ${SWAP}`,
  );
  assert.deepEqual(swapConfig, { version: 5, escrow: DIRECT });
  await waitFor(async () => (await accessKeys(SWAP)).length === 0, 30000, "sealed swap keys");

  await ensureSelfDeployedContract(state, deployerKey, {
    id: DIRECT,
    wasmPath: wasm.direct,
    balance: 12n * NEAR,
    initArgs: {
      swap: SWAP,
      fee_recipient: FEES,
      costs_recipient: COSTS,
      execution: String(EXECUTION),
      fee_bps: Number(BPS),
      fuel: {
        minimum: String(FUEL_MINIMUM),
        target: String(FUEL_TARGET),
        max_price: FUEL_MAX_PRICE,
      },
    },
    seal: async (directKey) => [
      action.addKey(commandKey.getPublicKey(), action.functionCallAccessKey(DIRECT, ["command"])),
      action.deleteKey(directKey.getPublicKey()),
    ],
  });
  const directConfig = await waitFor(
    async () => {
      try {
        const config = await view(DIRECT, "config", {});
        return config?.version === 5 ? config : null;
      } catch {
        return null;
      }
    },
    30000,
    `direct config at ${DIRECT}`,
  );
  assert.equal(directConfig.version, 5);
  assert.equal(directConfig.fee_bps, Number(BPS));
  assert.equal(directConfig.swap, SWAP);
  assert.equal(directConfig.fee_recipient, FEES);
  assert.equal(directConfig.costs_recipient, COSTS);
  assert.equal(directConfig.execution, String(EXECUTION));
  assert.deepEqual(directConfig.fuel, {
    minimum: String(FUEL_MINIMUM),
    target: String(FUEL_TARGET),
    max_price: FUEL_MAX_PRICE,
  });

  const directKeys = await waitFor(
    async () => {
      const keys = await accessKeys(DIRECT);
      return keys.length === 1 ? keys : null;
    },
    30000,
    `sealed direct keys (${DIRECT})`,
  );
  assert.equal(directKeys.length, 1);
  assert.equal(directKeys[0].public_key, commandKey.getPublicKey().toString());
  assert.deepEqual(directKeys[0].access_key.permission, {
    FunctionCall: {
      allowance: null,
      receiver_id: DIRECT,
      method_names: ["command"],
    },
  });
  log("contracts deployed; direct and swap accounts sealed");
}

function fundingMessage(registration, locked) {
  const data = [
    registration.order,
    registration.target ?? null,
    registration.network,
    registration.net,
    registration.ever,
    registration.budget,
    registration.payer,
    registration.payee,
    registration.key ?? null,
  ];
  const hash = baseEncode(sha256(Buffer.from(JSON.stringify(data))));
  return `v5:${registration.symbol}:${locked}:${hash}`;
}

async function tokenBalance(accountId) {
  return BigInt(await view(TOKEN, "ft_balance_of", { account_id: accountId }));
}

async function intentsBalance(accountId) {
  return BigInt(
    await view(INTENTS, "mt_balance_of", { account_id: accountId, token_id: `nep141:${TOKEN}` }),
  );
}

async function order(id) {
  return view(DIRECT, "order", { id });
}

async function waitPhase(id, phase, timeoutMs = 90000) {
  return waitFor(
    async () => {
      const current = await order(id);
      return current?.phase === phase ? current : null;
    },
    timeoutMs,
    `order ${id} phase ${phase}`,
  );
}

async function topUpBuyer(state) {
  const buyerKey = KeyPair.fromString(state.accounts[BUYER].secret);
  const deployerKey = KeyPair.fromString(state.deployer.secret);
  const target = 100_000_000n; // 100 USDT in six-decimal units.
  const current = await intentsBalance(BUYER);
  if (current >= target) {
    log(`buyer Intents balance ${Number(current) / 1e6} USDT`);
    return;
  }
  const amount = target - current;
  log(`minting ${Number(amount) / 1e6} test USDT and depositing into mock Intents for ${BUYER}`);
  await sendOk(state.deployer.accountId, TOKEN, [call("mint", { account_id: BUYER, amount: String(amount) }, 0, 30)], deployerKey);
  await sendOk(
    BUYER,
    TOKEN,
    [call("ft_transfer_call", { receiver_id: INTENTS, amount: String(amount), msg: "" }, 1n, 100)],
    buyerKey,
  );
  await waitFor(async () => (await intentsBalance(BUYER)) === target, 60000, "buyer Intents balance after deposit");
}

function makeBuyerRegistration(orderId, id, payer) {
  return {
    id,
    order: orderId,
    target: null,
    buy: true,
    network: "near",
    symbol: "USDT",
    net: String(NET),
    ever: String(EVER),
    gross: String(GROSS),
    budget: String(BUDGET),
    payer,
    payee: "0:" + "a".repeat(64),
    key: null,
  };
}

async function fundAndRegisterBuyer(state, registration) {
  const buyerKey = KeyPair.fromString(state.accounts[BUYER].secret);
  const msg = fundingMessage(registration, GROSS);
  const beforeDirect = await tokenBalance(DIRECT);
  const beforeBuyerIntents = await intentsBalance(BUYER);
  log(`buyer ${BUYER} withdraws ${Number(GROSS) / 1e6} USDT from Intents to ${DIRECT}`);
  await sendOk(
    BUYER,
    INTENTS,
    [
      call(
        "ft_withdraw",
        { token: TOKEN, receiver_id: DIRECT, amount: String(GROSS), msg },
        1n,
        140,
      ),
    ],
    buyerKey,
  );
  await waitFor(
    async () => (await tokenBalance(DIRECT)) === beforeDirect + GROSS,
    60000,
    "direct token credit",
  );
  await waitFor(
    async () => (await intentsBalance(BUYER)) === beforeBuyerIntents - GROSS,
    60000,
    "buyer Intents debit",
  );
  await waitFor(async () => (await view(DIRECT, "credited", { id: msg })) === true, 60000, "credited message");

  const commandKey = KeyPair.fromString(state.commandKey.secret);
  const command = (op, id, data = {}) =>
    send(DIRECT, DIRECT, [call("command", { op, id, ...data })], commandKey);

  assert.deepEqual(await command("register", registration.id, { registration }), []);
  return { command, msg };
}

function sellerRegistration({ orderId, wallet, payer, network, symbol = "USDT" }) {
  return {
    id: wallet,
    order: orderId,
    target: null,
    buy: false,
    network,
    symbol,
    net: String(NET),
    ever: String(EVER),
    gross: String(GROSS),
    budget: String(BUDGET),
    payer,
    payee: "",
    key: null,
  };
}

async function registerSeller(command, registration, qr, payee) {
  const payload = { ...registration, key: Buffer.from(qr.getPublicKey().data).toString("base64") };
  const message = ["pay3flow/otc/v3", payload.order, payload.id, payee].join("\n");
  const signature = Buffer.from(qr.sign(Buffer.from(message)).signature).toString("base64");
  assert.deepEqual(
    await command("register", payload.id, { registration: payload, payee, signature }),
    [],
  );
  return payload;
}

async function runDirectDeal(state) {
  log("--- direct NEAR USDT trade ---");
  const random = tag();
  const paymentId = `buyer-${random}`;
  const buyerOrder = randomUUID();
  const sellerOrder = randomUUID();
  const sellerWallet = "0:" + randomBytes(32).toString("hex");
  const sellerPayer = "0:" + "b".repeat(64);
  const buyerRegistration = makeBuyerRegistration(buyerOrder, paymentId, BUYER);
  const { command } = await fundAndRegisterBuyer(state, buyerRegistration);

  const qr = KeyPair.fromRandom("ed25519");
  const sale = await registerSeller(
    command,
    sellerRegistration({ orderId: sellerOrder, wallet: sellerWallet, payer: sellerPayer, network: "near" }),
    qr,
    SELLER,
  );

  const terms = {
    network: "near",
    symbol: "USDT",
    deposit: `buy${random}`,
    payer: BUYER,
    ever_payee: "0:" + "a".repeat(64),
    net: String(NET),
    ever: String(EVER),
    budget: String(BUDGET),
    mirror: {
      wallet: sellerWallet,
      deposit: `sale${random}`,
      payer: sellerPayer,
      payee: SELLER,
      network: "near",
      net: String(NET),
      ever: String(EVER),
      output: String(BUDGET),
    },
  };
  await expectFailure(
    command("lock", paymentId, { terms: { ...terms, mirror: { ...terms.mirror, payee: "attacker.near" } } }),
    /FunctionCallError/,
  );
  assert.equal(await order(paymentId), null);
  assert.deepEqual(await command("lock", paymentId, { terms }), []);
  await waitPhase(paymentId, "Matched");
  assert.deepEqual(await command("release", paymentId, { receipt: `ever${random}` }), []);
  await waitPhase(paymentId, "PayoutDue");

  const sellerBefore = await tokenBalance(SELLER);
  const feesBefore = await tokenBalance(FEES);
  const costsBefore = await tokenBalance(COSTS);
  const directBefore = await tokenBalance(DIRECT);
  const fuelBefore = BigInt((await view(DIRECT, "fuel_status", {})).fuel.usdt);

  log("paying seller, collecting fee split and routing costs");
  assert.deepEqual(await command("progress", paymentId), []);
  await waitPhase(paymentId, "FeeDue");
  assert.equal((await order(paymentId)).ever_reference, `ever${random}`);
  assert.deepEqual(await command("progress", paymentId), []);
  await waitPhase(paymentId, "CostsDue");
  assert.deepEqual(await command("progress", paymentId), []);
  await waitPhase(paymentId, "Settled");

  const status = await view(DIRECT, "fuel_status", {});
  assert.equal(status.fuel.job, null);
  const reserveDelta = BigInt(status.fuel.usdt) - fuelBefore;
  assert.ok(reserveDelta >= 0n && reserveDelta <= SERVICE_FEE);
  const profit = SERVICE_FEE - reserveDelta;
  const costs = EXECUTION + BUDGET - NET;
  assert.equal((await tokenBalance(SELLER)) - sellerBefore, NET);
  assert.equal((await tokenBalance(FEES)) - feesBefore, profit);
  assert.equal((await tokenBalance(COSTS)) - costsBefore, costs);
  assert.equal((await tokenBalance(DIRECT)) - directBefore, -GROSS + reserveDelta);
  assert.equal(BigInt(await view(TOKEN, "ft_balance_of", { account_id: INTENTS })) > 0n, true);
  log(
    `seller +${Number(NET) / 1e6} USDT, fee recipient +${Number(profit) / 1e6}, ` +
      `costs +${Number(costs) / 1e6}, reserve +${Number(reserveDelta) / 1e6}`,
  );
  return sale;
}

async function runRefundDeal(state) {
  log("--- unmatched order refund ---");
  const random = tag();
  const paymentId = `buyer-${random}`;
  const buyerOrder = randomUUID();
  await topUpBuyer(state);
  const registration = makeBuyerRegistration(buyerOrder, paymentId, BUYER);
  const { command } = await fundAndRegisterBuyer(state, registration);
  const buyerBefore = await tokenBalance(BUYER);
  const directBefore = await tokenBalance(DIRECT);
  const terms = {
    network: "near",
    symbol: "USDT",
    deposit: `refund${random}`,
    payer: BUYER,
    ever_payee: "0:" + "a".repeat(64),
    net: String(NET),
    ever: String(EVER),
    budget: String(BUDGET),
    mirror: null,
  };
  assert.deepEqual(await command("lock", paymentId, { terms }), []);
  await waitPhase(paymentId, "RefundDue");
  assert.deepEqual(await command("progress", paymentId), []);
  await waitPhase(paymentId, "Refunded");
  await waitFor(async () => (await tokenBalance(BUYER)) - buyerBefore === GROSS, 60000, "buyer refund");
  await waitFor(async () => (await tokenBalance(DIRECT)) === directBefore - GROSS, 60000, "direct refund debit");
  log(`refund returned ${Number(GROSS) / 1e6} USDT to ${BUYER}`);
}

async function runSignedRouteDeal(state) {
  log("--- signed 1Click quote route through swap contract ---");
  const fixture = JSON.parse(readFileSync(FIXTURE_FILE, "utf8"));
  const { depositMode, appFees, insured, confidentiality, ...request } = fixture.quoteRequest;
  const fields = { ...request, ...fixture.quote, timestamp: fixture.timestamp };
  const expiry = Math.min(Date.parse(fixture.quote.deadline), Date.parse(fixture.quote.timeWhenInactive));
  const fresh = expiry > Date.now() + 15 * 60 * 1000;
  const random = tag();
  const paymentId = `buyer-${random}`;
  const buyerOrder = randomUUID();
  const sellerOrder = randomUUID();
  const sellerWallet = "0:" + randomBytes(32).toString("hex");
  const sellerPayer = "0:" + "c".repeat(64);
  const buyerRegistration = makeBuyerRegistration(buyerOrder, paymentId, BUYER);
  const { command } = await fundAndRegisterBuyer(state, buyerRegistration);

  const qr = KeyPair.fromRandom("ed25519");
  await registerSeller(
    command,
    sellerRegistration({
      orderId: sellerOrder,
      wallet: sellerWallet,
      payer: sellerPayer,
      network: "solana",
    }),
    qr,
    request.recipient,
  );
  const terms = {
    network: "near",
    symbol: "USDT",
    deposit: `route${random}`,
    payer: BUYER,
    ever_payee: "0:" + "a".repeat(64),
    net: String(NET),
    ever: String(EVER),
    budget: String(BUDGET),
    mirror: {
      wallet: sellerWallet,
      deposit: `sale${random}`,
      payer: sellerPayer,
      payee: request.recipient,
      network: "solana",
      net: String(NET),
      ever: String(EVER),
      output: String(BUDGET),
    },
  };
  assert.deepEqual(await command("lock", paymentId, { terms }), []);
  await waitPhase(paymentId, "Pricing");

  const tampered = { ...fields, depositAddress: "f".repeat(64) };
  await expectFailure(
    command("route", paymentId, { quote: { fields: tampered, signature: fixture.signature } }),
    /FunctionCallError/,
  );
  await waitPhase(paymentId, "Pricing");
  log("tampered signed quote rejected");

  if (!fresh || request.refundTo !== DIRECT) {
    await expectFailure(
      command("route", paymentId, { quote: { fields, signature: fixture.signature } }),
      /FunctionCallError/,
    );
    await waitPhase(paymentId, "Pricing");
    log(
      !fresh
        ? "recorded quote is past its booking deadline; stale rejection verified, settlement skipped"
        : `recorded quote is bound to ${request.refundTo}; testnet rejection verified, settlement skipped`,
    );
    return;
  }
  assert.deepEqual(
    await command("route", paymentId, { quote: { fields, signature: fixture.signature } }),
    [],
  );
  await waitPhase(paymentId, "Matched");
  assert.deepEqual(await command("release", paymentId, { receipt: `ever${random}` }), []);
  await waitPhase(paymentId, "PayoutDue");

  const route = await order(paymentId);
  const input = BigInt(route.route.input);
  assert.ok(input > 0n && input <= BUDGET);
  const depositAddress = fixture.quote.depositAddress;
  const feesBefore = await tokenBalance(FEES);
  const costsBefore = await tokenBalance(COSTS);
  const directBefore = await tokenBalance(DIRECT);
  const depositBefore = await tokenBalance(depositAddress);
  const fuelBefore = BigInt((await view(DIRECT, "fuel_status", {})).fuel.usdt);

  log(`signed route accepted; paying ${Number(input) / 1e6} USDT to ${depositAddress}`);
  assert.deepEqual(await command("progress", paymentId), []);
  await waitPhase(paymentId, "Bridging");
  assert.deepEqual(await command("delivered", paymentId, { receipt: `delivery${random}` }), []);
  await waitPhase(paymentId, "FeeDue");
  assert.deepEqual(await command("progress", paymentId), []);
  await waitPhase(paymentId, "CostsDue");
  assert.deepEqual(await command("progress", paymentId), []);
  await waitPhase(paymentId, "Settled");

  const status = await view(DIRECT, "fuel_status", {});
  const reserveDelta = BigInt(status.fuel.usdt) - fuelBefore;
  const profit = SERVICE_FEE - reserveDelta;
  const costs = EXECUTION + BUDGET - input;
  assert.equal((await tokenBalance(depositAddress)) - depositBefore, input);
  assert.equal((await tokenBalance(FEES)) - feesBefore, profit);
  assert.equal((await tokenBalance(COSTS)) - costsBefore, costs);
  assert.equal((await tokenBalance(DIRECT)) - directBefore, -GROSS + reserveDelta);
  log(`signed route settled; deposit +${Number(input) / 1e6} USDT, costs +${Number(costs) / 1e6}`);
}

async function runAccessChecks(state) {
  log("--- access control checks ---");
  const deployerKey = KeyPair.fromString(state.deployer.secret);
  const commandKey = KeyPair.fromString(state.commandKey.secret);
  await expectFailure(
    send(state.deployer.accountId, DIRECT, [call("command", { op: "progress", id: "missing" })], deployerKey),
    /FunctionCallError|private/i,
  );
  await expectFailure(
    send(DIRECT, DIRECT, [call("progress", { id: "missing" })], commandKey),
    /MethodNameMismatch|FunctionCallError/,
  );
  assert.deepEqual(await accessKeys(SWAP), []);
  assert.equal((await accessKeys(DIRECT)).length, 1);
  log("restricted command key and sealed swap checks passed");
}

async function main() {
  const state = loadState();
  const deployerKey = await ensureDeployer(state);
  const wasm = wasmPaths();
  if (process.env.OTC_TESTNET_SKIP_BUILD !== "1") buildTestnetWasm();
  mustExist(wasm.direct, "build the testnet wasm variant (see docs/otc-intents.md)");
  mustExist(wasm.swap, "build the testnet wasm variant (see docs/otc-intents.md)");
  mustExist(wasm.token, "run cargo build --release --target wasm32-unknown-unknown in otc/contracts/near/test-contracts");
  mustExist(wasm.intents, "run cargo build --release --target wasm32-unknown-unknown in otc/contracts/near/test-contracts");

  await ensureContracts(state, deployerKey, wasm);
  await topUpBuyer(state);
  await runAccessChecks(state);
  await runDirectDeal(state);
  await runRefundDeal(state);
  await runSignedRouteDeal(state);
  log("ALL NEAR TESTNET OTC CHECKS PASSED");
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
