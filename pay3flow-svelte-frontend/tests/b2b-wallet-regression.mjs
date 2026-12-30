// Run against an isolated, enabled B2B backend with a simulated quote provider.
// node tests/b2b-wallet-regression.mjs http://127.0.0.1:18080 <dashboard-origin>
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { generatePrivateKey, privateKeyToAccount } from "viem/accounts";

const [apiOrigin, dashboardOrigin] = process.argv.slice(2);
assert(apiOrigin && dashboardOrigin, "Pass the B2B test API and dashboard origins");
const wallets = Array.from({ length: 2 }, () => privateKeyToAccount(generatePrivateKey()));
const projects = "/api/b2b/projects";
const sessions = "/api/b2b/session";

function request(path, { method = "GET", data, token } = {}) {
  const headers = {};
  if (data) headers["Content-Type"] = "application/json";
  if (token) headers.Authorization = `Bearer ${token}`;
  return fetch(new URL(path, apiOrigin), {
    method, headers, body: data && JSON.stringify(data), signal: AbortSignal.timeout(10000),
  });
}

async function expectStatus(path, status, options) {
  const response = await request(path, options);
  assert.equal(response.status, status, `${options?.method ?? "GET"} ${path}`);
  return response;
}

async function challenge(wallet) {
  const response = await expectStatus(`${sessions}/challenge`, 200, {
    method: "POST", data: { address: wallet.address },
  });
  assert.equal(response.headers.get("cache-control"), "private, no-store");
  const body = await response.json();
  assert.equal(body.origin, dashboardOrigin);
  assert(body.message.includes(dashboardOrigin));
  assert(body.message.includes(wallet.address.toLowerCase()));
  return body;
}

async function proof(wallet, { id, message }) {
  return {
    method: "POST",
    data: { challenge_id: id, signature: await wallet.signMessage({ message }) },
  };
}

const [owner, other] = wallets;
const ownerChallenge = await challenge(owner);
await expectStatus(`${sessions}/proof`, 401, await proof(other, ownerChallenge));
const ownerProof = await proof(owner, ownerChallenge);
const proofs = await Promise.all([request(`${sessions}/proof`, ownerProof), request(`${sessions}/proof`, ownerProof)]);
assert.deepEqual(proofs.map(({ status }) => status).sort(), [200, 401], "Only one redemption succeeds");
const signedIn = proofs.find(({ ok }) => ok);
assert.equal(signedIn.headers.get("cache-control"), "private, no-store");
const { token } = await signedIn.json();
assert(/^b2b_wallet_[0-9a-f]{64}$/.test(token));

const project = await (await expectStatus(projects, 201, {
  method: "POST", data: { name: `Wallet regression ${randomUUID()}` }, token,
})).json();
const tokens = `${projects}/${project.id}/tokens`;
const issued = await (await expectStatus(tokens, 201, {
  method: "POST", data: { name: "Test checkouts", scopes: ["orders:read", "orders:write"] }, token,
})).json();
assert(issued.secret.startsWith("sk_test_"));
const checkout = await (await expectStatus("/api/v1/payments", 200, {
  method: "POST",
  token: issued.secret,
  data: {
    input: { asset: "TRX", network: "tron" },
    output: { asset: "USDT", network: "tron", amount: "25.00" },
    recipient: "TBXSw8fM4jpQkGc6zZjsVABFpVN7UvXPdV",
    refund_address: "TD5gsCwxykWsLN9aPrq2TAfNjByuZKYp4E",
  },
})).json();
const transferPath = `/api/v1/transfers/${checkout.order_id}`;
const transfer = await (await expectStatus(transferPath, 200, { token: issued.secret })).json();
assert.equal(transfer.env, "test");
await expectStatus("/api/v1/transfers", 401, { token });
await expectStatus(projects, 401, { token: issued.secret });

const otherSession = await expectStatus(`${sessions}/proof`, 200, await proof(other, await challenge(other)));
const otherToken = (await otherSession.json()).token;
assert.deepEqual(await (await expectStatus(projects, 200, { token: otherToken })).json(), []);
await expectStatus(tokens, 404, { token: otherToken });
await expectStatus(`${tokens}/${issued.token.id}`, 404, { method: "DELETE", token: otherToken });
await expectStatus(sessions, 204, { method: "DELETE", token: otherToken });

await expectStatus(sessions, 204, { method: "DELETE", token });
await expectStatus(projects, 401, { token });
const nextSession = await expectStatus(`${sessions}/proof`, 200, await proof(owner, await challenge(owner)));
const nextToken = (await nextSession.json()).token;
const owned = await (await expectStatus(projects, 200, { token: nextToken })).json();
assert(owned.some(({ id }) => id === project.id));
await expectStatus(`${tokens}/${issued.token.id}`, 204, { method: "DELETE", token: nextToken });
await expectStatus(transferPath, 401, { token: issued.secret });
await expectStatus(sessions, 204, { method: "DELETE", token: nextToken });
console.log("B2B wallet ownership, replay protection, project isolation, test token and sign-out passed");
