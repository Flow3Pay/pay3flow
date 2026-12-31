// NEAR testnet end-to-end harness for the two OTC Intents contracts.
//
// It funds throwaway wallets on testnet through the NEAR helper and requests
// a top-up at https://near-faucet.io/ with Playwright. It deploys the upstream
// Intents Verifier, test USDT and the pinned direct/swap contracts, then checks:
//   1. signed NEAR/USDT orders matched and paid by near/intents,
//   2. direct escrow payouts, reserve, profit, costs,
//   3. an unmatched buy order refund,
//   4. a signed 1Click quote route through the swap contract (when fresh).
//
// Run from the repository root:
//   (cd otc/contracts/near/test && npm install --no-package-lock)
//   node otc/contracts/near/test/testnet.mjs
// The harness builds the testnet wasm variants itself (set
// OTC_TESTNET_SKIP_BUILD=1 to reuse existing artifacts).
import assert from "node:assert/strict";
import { rpc, view } from "./rpc.mjs";
import { loadDefuse } from "./defuse.mjs";
import { message as fundingMessage } from "../../../../experiments/otc-intents-message.mjs";
import { execFileSync } from "node:child_process";
import { createHash, randomBytes, randomUUID } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const near = require("@near-js/transactions");
const { KeyPair } = require("@near-js/crypto");
const { baseDecode, baseEncode } = require("@near-js/utils");
const { chromium, request } = require("playwright-core");

const __dirname = dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = resolve(__dirname, "../../../..");
const CONTRACT_ROOT = resolve(__dirname, "..");
const STATE_FILE = process.env.OTC_TESTNET_STATE || join(__dirname, ".state", "testnet.json");
const FAUCET_URL = process.env.NEAR_FAUCET_URL || "https://near-faucet.io/";
const HELPER_URL = process.env.NEAR_TESTNET_HELPER_URL || "https://helper.testnet.near.org/account";
const FIXTURE_FILE = join(REPO_ROOT, "experiments", "fixtures", "signed-sol.json");
const EMPTY_CODE_HASH = "11111111111111111111111111111111";
const TGAS = 10n ** 12n;
const NEAR = 10n ** 24n;
const WRAP = "wrap.testnet";

// The harness builds the `testnet` wasm variants with the deployer-derived token and
// Intents account IDs passed through OTC_TESTNET_USDT / OTC_TESTNET_INTENTS,
// while Intents asset IDs (and signed 1Click quote verification) stay
// identical to mainnet.
let TOKEN = "";
let INTENTS = "";
let DIRECT = "";
let SWAP = "";
let FEES = "";
let COSTS = "";
let BUYER = "";
let SELLER = "";

function setAccounts(deployerId) {
  const sub = (name) => `${name}.${deployerId}`;
  TOKEN = sub("usdt");
  INTENTS = `intents-${deployerId}`;
  DIRECT = sub("direct");
  SWAP = sub("swap");
  FEES = sub("fees");
  COSTS = sub("costs");
  BUYER = sub("buyer");
  SELLER = `seller-${deployerId}`;
}

const BPS = 600n;
const EXECUTION = 1000n;
const NET = 5150000n;
const BUDGET = 5500000n;
const EVER = 1000000000n;
const SALE = NEAR / 20n;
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

async function buildTestnetWasm() {
  if (process.env.OTC_TESTNET_SKIP_BUILD !== "1") {
    execFileSync("sh", ["scripts/build-otc-intents.sh", "testnet"], {
      cwd: REPO_ROOT,
      env: { ...process.env, OTC_TESTNET_USDT: TOKEN, OTC_TESTNET_INTENTS: INTENTS },
      stdio: "inherit",
    });
  }
  const target = join(CONTRACT_ROOT, "target");
  const fixtures = join(target, "wasm32-unknown-unknown", "release");
  return {
    direct: readFileSync(join(target, "otc-direct-testnet.wasm")),
    swap: readFileSync(join(target, "otc-swap-testnet.wasm")),
    token: readFileSync(join(fixtures, "test_ft.wasm")),
    intents: await loadDefuse(),
  };
}

function loadState() {
  if (!existsSync(STATE_FILE)) return { network: "testnet", accounts: {} };
  return JSON.parse(readFileSync(STATE_FILE, "utf8"));
}

function saveState(state) {
  mkdirSync(dirname(STATE_FILE), { recursive: true, mode: 0o700 });
  writeFileSync(STATE_FILE, JSON.stringify(state, null, 2), { mode: 0o600 });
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
  // Re-submit only the same signed bytes on transport errors. A new nonce
  // after a timeout could execute a second payment.
  const result = await rpc("send_tx", {
    signed_tx_base64: Buffer.from(signed.encode()).toString("base64"),
    wait_until: "FINAL",
  });
  const hash = result.transaction.hash;
  const failures = result.receipts_outcome.map((r) => r.outcome.status.Failure).filter(Boolean);
  if (result.status.Failure || failures.length) {
    throw new Error(`${hash}: ${JSON.stringify(result.status.Failure || failures)}`);
  }
  assert.equal(result.final_execution_status, "FINAL");
  assert.ok(Object.hasOwn(result.status, "SuccessValue"));
  log(`${signer} → ${receiver} ${hash}`);
  return hash;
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

async function createViaHelper(accountId, key) {
  if (await viewAccount(accountId)) return;
  log(`creating ${accountId} via the testnet helper with Playwright`);
  const api = await request.newContext();
  try {
    const data = { newAccountId: accountId, newAccountPublicKey: key.getPublicKey().toString() };
    for (let attempt = 0; ; attempt++) {
      try {
        const response = await api.post(HELPER_URL, { data });
        if (!response.ok()) {
          throw new Error(`helper create ${accountId} failed: HTTP ${response.status()} ${(await response.text()).slice(0, 500)}`);
        }
        break;
      } catch (error) {
        if (attempt === 2) throw error;
        await delay(5000 * 2 ** attempt);
        // The account may have been created despite a lost response.
        if (await viewAccount(accountId)) return;
      }
    }
  } finally {
    await api.dispose();
  }
  await waitFor(() => viewAccount(accountId), 30000, `account ${accountId} visibility`);
}

async function nearBalance(accountId) {
  return BigInt((await viewAccount(accountId)).amount);
}

async function ensureDeployer(state) {
  assert.equal(state.network, "testnet");
  assert.equal((await rpc("status", [])).chain_id, "testnet", "refusing non-testnet RPC");
  if (!state.deployer) {
    const key = KeyPair.fromRandom("ed25519");
    state.deployer = { accountId: `otc-wallet-${tag()}.testnet`, secret: key.toString() };
    saveState(state);
  }
  const { accountId, secret } = state.deployer;
  const key = KeyPair.fromString(secret);
  setAccounts(accountId);
  await createViaHelper(accountId, key);
  const before = await nearBalance(accountId);
  log(`deployer ${accountId} balance ${before} yoctoNEAR`);
  if (!state.faucet && !state.accounts[SELLER]) {
    log(`requesting testnet NEAR through ${FAUCET_URL} with Playwright`);
    try {
      const faucet = await requestFaucet(accountId);
      await waitFor(async () => (await nearBalance(accountId)) > before, 90000, "faucet credit");
      state.faucet = faucet;
      log(`faucet confirmed ${faucet.txUrl || ""}`.trim());
    } catch (error) {
      log(`faucet unavailable: ${error.message}. Using the testnet helper balances.`);
    }
    saveState(state);
  }
  return key;
}

async function ensureWallet(state, deployerKey, accountId, balance) {
  const existing = await viewAccount(accountId);
  if (!state.accounts[accountId]) {
    if (existing) throw new Error(`${accountId} exists without a recorded key in ${STATE_FILE}`);
    state.accounts[accountId] = { secret: KeyPair.fromRandom("ed25519").toString() };
    saveState(state);
  }
  const key = KeyPair.fromString(state.accounts[accountId].secret);
  if (!existing && !accountId.endsWith(`.${state.deployer.accountId}`)) {
    await createViaHelper(accountId, key);
  } else if (!existing) {
    log(`creating ${accountId} with ${balance} yoctoNEAR`);
    await send(state.deployer.accountId, accountId, [
      action.createAccount(),
      action.transfer(balance),
      action.addKey(key.getPublicKey(), action.fullAccessKey()),
    ], deployerKey);
  } else if (BigInt(existing.amount) < balance) {
    const difference = balance - BigInt(existing.amount);
    log(`restoring ${accountId} balance with ${difference} yoctoNEAR`);
    await send(state.deployer.accountId, accountId, [action.transfer(difference)], deployerKey);
  }
  return key;
}

async function ensureContract(state, deployerKey, id, code, initArgs, commandKey) {
  const existing = await viewAccount(id);
  const codeHash = baseEncode(sha256(code));
  if (existing && existing.code_hash !== EMPTY_CODE_HASH) {
    assert.equal(existing.code_hash, codeHash, `${id} runs different code, use fresh OTC_TESTNET_STATE`);
    return;
  }
  // Storage costs 1 NEAR per 100,000 bytes. Leave extra for state, fees and payouts.
  const reserve = id === DIRECT ? NEAR : NEAR / 5n;
  const key = await ensureWallet(state, deployerKey, id, BigInt(code.length) * (NEAR / 100_000n) + reserve);
  const actions = [action.deployContract(code), call("new", initArgs, 0n, 50)];
  if (commandKey) {
    actions.push(action.addKey(commandKey.getPublicKey(), action.functionCallAccessKey(id, ["command"])));
  }
  actions.push(action.deleteKey(key.getPublicKey()));
  await send(id, id, actions, key);
  assert.equal((await viewAccount(id)).code_hash, codeHash);
  delete state.accounts[id];
  saveState(state);
}

async function ensureContracts(state, deployerKey, wasm) {
  // The 1.46 MB upstream Wasm alone needs >14 NEAR for storage. Share the
  // cost between the funded Verifier and seller accounts, once per deployment.
  const sellerKey = await ensureWallet(state, deployerKey, SELLER, NEAR / 5n);
  if (((await viewAccount(INTENTS))?.code_hash ?? EMPTY_CODE_HASH) === EMPTY_CODE_HASH) {
    await ensureWallet(state, deployerKey, INTENTS, 0n);
    const missing = 16n * NEAR - await nearBalance(INTENTS);
    if (missing > 0n) await send(SELLER, INTENTS, [action.transfer(missing)], sellerKey);
  }
  await ensureContract(state, deployerKey, INTENTS, wasm.intents, {
    config: { wnear_id: WRAP, fees: { fee: 0, fee_collector: FEES } },
  });
  assert.deepEqual(await accessKeys(INTENTS), []);
  await ensureWallet(state, deployerKey, FEES, NEAR / 20n);
  await ensureWallet(state, deployerKey, COSTS, NEAR / 20n);
  await ensureWallet(state, deployerKey, BUYER, NEAR / 5n);
  await ensureContract(state, deployerKey, TOKEN, wasm.token, { owner_id: state.deployer.accountId });
  const metadata = await view(TOKEN, "ft_metadata");
  assert.equal(metadata.symbol, "USDT");
  assert.equal(metadata.decimals, 6);
  assert.ok((await intentsBalance(BUYER)) >= 0n);

  if (!state.commandKey) {
    state.commandKey = { secret: KeyPair.fromRandom("ed25519").toString() };
    saveState(state);
  }
  const commandKey = KeyPair.fromString(state.commandKey.secret);

  await ensureContract(state, deployerKey, SWAP, wasm.swap, { escrow: DIRECT });
  assert.deepEqual(await view(SWAP, "config"), { version: 5, escrow: DIRECT });
  await ensureContract(state, deployerKey, DIRECT, wasm.direct, {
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
  }, commandKey);
  const directConfig = await view(DIRECT, "config");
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

async function tokenBalance(accountId) {
  return BigInt(await view(TOKEN, "ft_balance_of", { account_id: accountId }));
}

async function intentsBalance(accountId, token = TOKEN) {
  return BigInt(
    await view(INTENTS, "mt_balance_of", { account_id: accountId, token_id: `nep141:${token}` }),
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
  log(`minting ${Number(amount) / 1e6} test USDT and depositing into Intents for ${BUYER}`);
  await send(state.deployer.accountId, TOKEN, [call("mint", { account_id: BUYER, amount: String(amount) }, 0n, 30)], deployerKey);
  await send(
    BUYER,
    TOKEN,
    [call("ft_transfer_call", { receiver_id: INTENTS, amount: String(amount), msg: "" }, 1n, 100)],
    buyerKey,
  );
  await waitFor(async () => (await intentsBalance(BUYER)) === target, 60000, "buyer Intents balance after deposit");
}

async function signOrder(account_id, key, intents) {
  const public_key = key.getPublicKey().toString();
  if (!await view(INTENTS, "has_public_key", { account_id, public_key })) {
    await send(account_id, INTENTS, [call("add_public_key", { public_key }, 1n, 30)], key);
  }
  const payload = JSON.stringify({
    signer_id: account_id,
    verifying_contract: INTENTS,
    deadline: new Date(Date.now() + 10 * 60_000).toISOString(),
    nonce: randomBytes(32).toString("base64"),
    intents,
  });
  const signature = baseEncode(key.sign(Buffer.from(payload)).signature);
  return { standard: "raw_ed25519", payload, public_key, signature: `ed25519:${signature}` };
}

async function runIntentsDeal(state, deployerKey) {
  log("--- signed OTC orders on near/intents ---");
  const relayer = state.deployer.accountId;
  const sellerKey = KeyPair.fromString(state.accounts[SELLER].secret);
  const buyerKey = KeyPair.fromString(state.accounts[BUYER].secret);
  for (const account_id of [INTENTS, SELLER]) {
    if (!await view(WRAP, "storage_balance_of", { account_id })) {
      await send(relayer, WRAP, [
        call("storage_deposit", { account_id, registration_only: true }, NEAR / 100n, 30),
      ], deployerKey);
    }
  }
  const before = await intentsBalance(SELLER, WRAP);
  const deposit = await send(SELLER, WRAP, [
    call("near_deposit", {}, SALE, 30),
    call("ft_transfer_call", { receiver_id: INTENTS, amount: String(SALE), msg: "" }, 1n, 100),
  ], sellerKey);
  assert.equal(await intentsBalance(SELLER, WRAP), before + SALE);

  // Publish signed orders in separate testnet transactions. simulate_intents
  // validates signatures and reports unmatched deltas without consuming nonces.
  const publish = async (account, key, signed, matched) => {
    const hash = await send(account, INTENTS, [call("simulate_intents", { signed }, 0n, 80)], key);
    const tx = await rpc("tx", { tx_hash: hash, sender_account_id: account, wait_until: "FINAL" });
    const result = JSON.parse(Buffer.from(tx.status.SuccessValue, "base64"));
    assert.equal(result.intents_executed.length, signed.length);
    assert.equal(!result.invariant_violated, matched);
    return hash;
  };
  const order = randomUUID();
  const diff = (near, usdt) => ({ [`nep141:${WRAP}`]: String(near), [`nep141:${TOKEN}`]: String(usdt) });
  const ask = await signOrder(SELLER, sellerKey, [
    { intent: "token_diff", diff: diff(-SALE, NET), memo: order },
    { intent: "ft_withdraw", token: TOKEN, receiver_id: SELLER, amount: String(NET) },
  ]);
  const sale = await publish(SELLER, sellerKey, [ask], false);
  await topUpBuyer(state);
  const bid = await signOrder(BUYER, buyerKey, [
    { intent: "token_diff", diff: diff(SALE, -NET), memo: `mirror:${order}` },
    { intent: "native_withdraw", receiver_id: BUYER, amount: String(SALE) },
  ]);
  const signed = [ask, bid];
  const mirror = await publish(BUYER, buyerKey, signed, true);
  const sellerBefore = await tokenBalance(SELLER);
  const buyerBefore = await nearBalance(BUYER);
  const funds = await intentsBalance(BUYER);
  const execute = () => send(relayer, INTENTS, [call("execute_intents", { signed }, 0n, 250)], deployerKey);
  const execution = await execute();
  assert.equal(await intentsBalance(SELLER, WRAP), before);
  assert.equal(await intentsBalance(BUYER), funds - NET);
  assert.equal(await tokenBalance(SELLER) - sellerBefore, NET);
  assert.equal(await nearBalance(BUYER) - buyerBefore, SALE);
  await assert.rejects(execute(), /FunctionCallError/);
  log(`near/intents exchanged ${SALE} yoctoNEAR for ${NET} micro-USDT and rejected replay`);
  return { verifier: INTENTS, relayer, deposit, sale, mirror, execution };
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
  const deposit = await send(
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

  const publication = await command("register", registration.id, { registration });
  assert.deepEqual(await view(DIRECT, "registration", { id: registration.id }), registration);
  return { command, deposit, publication };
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
  await command("register", payload.id, { registration: payload, payee, signature });
}

async function runDirectDeal(state, intents) {
  log("--- sell native NEAR for test USDT ---");
  const sellerKey = KeyPair.fromString(state.accounts[SELLER].secret);
  const sellerOrder = randomUUID();
  const offer = { order: sellerOrder, net: String(NET) };
  // Registration has no outgoing calls. Reserving the full 160 Tgas plus
  // 0.05 NEAR can exceed the funded seller wallet's 0.2 NEAR balance.
  const sale = (amount) => send(SELLER, DIRECT, [call("sell_near", offer, amount, 30)], sellerKey);
  const registration = (id) => view(DIRECT, "registration", { id });
  await assert.rejects(sale(0n), /FunctionCallError/);
  assert.equal(await registration(sellerOrder), null);
  const sellerStart = await nearBalance(SELLER);
  const sellTx = await sale(SALE);
  assert.ok(sellerStart - (await nearBalance(SELLER)) >= SALE);
  const ask = await registration(sellerOrder);
  assert.equal(ask.buy, false);
  assert.equal(ask.payer, SELLER);
  assert.equal(ask.payee, SELLER);
  assert.equal(ask.net, String(NET));
  assert.equal(ask.ever, String(SALE));
  log(`published sell order ${sellerOrder}, ${ask.ever} yoctoNEAR`);

  const paymentId = `buyer-${tag()}`;
  const bid = {
    ...makeBuyerRegistration(randomUUID(), paymentId, BUYER),
    target: sellerOrder,
    ever: ask.ever,
    payee: BUYER,
  };
  const { command, deposit, publication } = await fundAndRegisterBuyer(state, bid);
  log(`published mirror ${bid.order} for ${bid.target}`);
  const terms = {
    network: bid.network,
    symbol: bid.symbol,
    deposit,
    payer: BUYER,
    ever_payee: BUYER,
    net: bid.net,
    ever: bid.ever,
    budget: bid.budget,
    mirror: {
      wallet: sellerOrder,
      deposit: sellTx,
      payer: ask.payer,
      payee: ask.payee,
      network: ask.network,
      net: ask.net,
      ever: ask.ever,
      output: bid.budget,
    },
  };
  await assert.rejects(
    command("lock", paymentId, { terms: { ...terms, mirror: { ...terms.mirror, payee: FEES } } }),
    /FunctionCallError/,
  );
  assert.equal(await order(paymentId), null);
  const match = await command("lock", paymentId, { terms });
  assert.deepEqual((await waitPhase(paymentId, "Matched")).terms, terms);
  assert.equal(await registration(sellerOrder), null);
  assert.equal(await registration(paymentId), null);
  const buyerBefore = await nearBalance(BUYER);
  const nearPayout = await command("release", paymentId);
  await waitPhase(paymentId, "PayoutDue");
  await assert.rejects(command("release", paymentId), /FunctionCallError/);
  assert.equal((await nearBalance(BUYER)) - buyerBefore, SALE);

  const sellerBefore = await tokenBalance(SELLER);
  const feesBefore = await tokenBalance(FEES);
  const costsBefore = await tokenBalance(COSTS);
  const directBefore = await tokenBalance(DIRECT);
  const fuelBefore = BigInt((await view(DIRECT, "fuel_status", {})).fuel.usdt);

  log("paying seller, collecting fee split and routing costs");
  const usdtPayout = await command("progress", paymentId);
  await waitPhase(paymentId, "FeeDue");
  await command("progress", paymentId);
  await waitPhase(paymentId, "CostsDue");
  const settlement = await command("progress", paymentId);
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
  log(JSON.stringify({
    intents,
    escrow: DIRECT, seller: SELLER, buyer: BUYER, sellerOrder, buyerOrder: bid.order,
    paymentId, sellTx, deposit, publication, match, nearPayout, usdtPayout, settlement,
    phase: "Settled", buyerReceivedYoctoNEAR: String(SALE), sellerReceivedMicroUSDT: String(NET),
  }));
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
  await command("lock", paymentId, { terms });
  await waitPhase(paymentId, "RefundDue");
  await command("progress", paymentId);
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
  await command("lock", paymentId, { terms });
  await waitPhase(paymentId, "Pricing");

  const tampered = { ...fields, depositAddress: "f".repeat(64) };
  await assert.rejects(
    command("route", paymentId, { quote: { fields: tampered, signature: fixture.signature } }),
    /FunctionCallError/,
  );
  await waitPhase(paymentId, "Pricing");
  log("tampered signed quote rejected");

  if (!fresh || request.refundTo !== DIRECT) {
    await assert.rejects(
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
  await command("route", paymentId, { quote: { fields, signature: fixture.signature } });
  await waitPhase(paymentId, "Matched");
  await command("release", paymentId, { receipt: `ever${random}` });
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
  await command("progress", paymentId);
  await waitPhase(paymentId, "Bridging");
  await command("delivered", paymentId, { receipt: `delivery${random}` });
  await waitPhase(paymentId, "FeeDue");
  await command("progress", paymentId);
  await waitPhase(paymentId, "CostsDue");
  await command("progress", paymentId);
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
  await assert.rejects(
    send(state.deployer.accountId, DIRECT, [call("command", { op: "progress", id: "missing" })], deployerKey),
    /FunctionCallError|private/i,
  );
  await assert.rejects(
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
  const wasm = await buildTestnetWasm();
  await ensureContracts(state, deployerKey, wasm);
  await runAccessChecks(state);
  const intents = await runIntentsDeal(state, deployerKey);
  await runDirectDeal(state, intents);
  await runRefundDeal(state);
  await runSignedRouteDeal(state);
  log("ALL NEAR TESTNET OTC CHECKS PASSED");
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
