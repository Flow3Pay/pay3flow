import assert from "node:assert/strict";
import test from "node:test";

import { isPortalResource, isWalletAction, portalQuery, walletChallengeBody } from "../src/lib/business/portal-routes.ts";

const project = "6f2a2a3c-1111-4111-8111-111111111111";
const token = "6f2a2a3c-2222-4222-8222-222222222222";

test("the proxy forwards only the portal's own resources and methods", () => {
  assert.equal(isPortalResource("GET", "projects"), true);
  assert.equal(isPortalResource("POST", "projects"), true);
  assert.equal(isPortalResource("DELETE", "projects"), false);
  assert.equal(isPortalResource("GET", `projects/${project}/tokens`), true);
  assert.equal(isPortalResource("DELETE", `projects/${project}/tokens/${token}`), true);
  assert.equal(isPortalResource("POST", `projects/${project}/tokens/${token}/test-checkout`), true);
  assert.equal(isPortalResource("GET", `projects/${project}/tokens/${token}/test-checkout`), false);
  assert.equal(isPortalResource("GET", `projects/${project}/activity`), true);
  assert.equal(isPortalResource("GET", "activity"), true);
  assert.equal(isPortalResource("POST", "activity"), false);
});

test("anything outside the allowlist is refused before a request is made", () => {
  assert.equal(isPortalResource("GET", ""), false);
  assert.equal(isPortalResource("GET", "orders"), false);
  assert.equal(isPortalResource("GET", "analytics"), false);
  assert.equal(isPortalResource("GET", `projects/${project}`), false);
  assert.equal(isPortalResource("GET", `projects/${project}/tokens/${token}`), false);
  assert.equal(isPortalResource("GET", "projects/not-a-uuid/tokens"), false);
  assert.equal(isPortalResource("GET", "../../api/auth/me"), false);
  assert.equal(isPortalResource("GET", "activity?period=7d"), false);
});

test("wallet sign-in is the only session-less action", () => {
  assert.equal(isWalletAction("GET", "wallet/chains"), true);
  assert.equal(isWalletAction("POST", "wallet/chains"), false);
  assert.equal(isWalletAction("POST", "wallet/challenge"), true);
  assert.equal(isWalletAction("POST", "wallet/proof"), true);
  assert.equal(isWalletAction("GET", "wallet/challenge"), false);
  assert.equal(isWalletAction("POST", "wallet/anything"), false);
});

test("only the activity filters travel upstream", () => {
  assert.equal(portalQuery(new URLSearchParams("period=30d&env=test")), "?period=30d&env=test");
  assert.equal(portalQuery(new URLSearchParams("period=7d&limit=9999")), "?period=7d");
  assert.equal(portalQuery(new URLSearchParams("period=../../etc")), "");
  assert.equal(portalQuery(new URLSearchParams("env=")), "");
  assert.equal(portalQuery(new URLSearchParams()), "");
});

test("the challenge carries the dashboard's own origin", () => {
  const body = walletChallengeBody(JSON.stringify({ address: "0xabc" }), "http://127.0.0.1:5173");
  assert.deepEqual(JSON.parse(body ?? "null"), { address: "0xabc", origin: "http://127.0.0.1:5173" });
  assert.deepEqual(
    JSON.parse(walletChallengeBody(JSON.stringify({ address: "0xabc", origin: "https://spoofed.example" }), "https://pay3flow.example") ?? "null"),
    { address: "0xabc", origin: "https://pay3flow.example" },
  );
});

test("a challenge body that is not a JSON object is refused", () => {
  for (const raw of ["", "not json", "[]", '"address"', "null", "7"]) {
    assert.equal(walletChallengeBody(raw, "https://pay3flow.example"), null, raw);
  }
});
