import assert from "node:assert/strict";
import test from "node:test";
import { qrWalletConnector, selectWalletConnector, walletConnectorId } from "../src/lib/wallet-connector-choice.ts";

test("wallet connector selection auto-selects only an unambiguous choice", () => {
  const only = [{ id: "meteor:0", name: "Meteor" }];
  assert.equal(selectWalletConnector(only), only[0]);
  assert.equal(selectWalletConnector([]), undefined);
  assert.equal(selectWalletConnector([...only, { id: "here:1", name: "Here" }]), undefined);
});

test("wallet connector selection honors an explicit id and rejects stale ids", () => {
  const choices = [
    { id: "meteor:0", name: "Meteor" },
    { id: "here:1", name: "Here" },
  ];
  assert.equal(selectWalletConnector(choices, "here:1"), choices[1]);
  assert.equal(selectWalletConnector(choices, "removed:0"), undefined);
});

test("connector ids are stable from wallet identity rather than display locale", () => {
  assert.equal(walletConnectorId("Trust Wallet", 0), "trust-wallet:0");
  assert.equal(walletConnectorId("Wallet!", 2), "wallet-:2");
  assert.equal(walletConnectorId("   ", 0), "wallet:0");
});

test("QR pairing requires a signing adapter for the selected family", () => {
  const relay = { id: "walletconnect", name: "WalletConnect" };
  const ton = { id: "tonconnect", name: "TON Connect" };
  const injected = { id: "injected", name: "Browser wallet" };
  for (const family of ["evm", "solana"]) {
    assert.equal(qrWalletConnector(family, [injected]), undefined);
    assert.equal(qrWalletConnector(family, [injected, relay]), relay);
  }
  assert.equal(qrWalletConnector("ton", [ton], "  "), undefined);
  assert.equal(qrWalletConnector("ton", [ton], "https://example.com/manifest.json"), ton);
  assert.equal(qrWalletConnector("near", [])?.id, "here-wallet");
  for (const family of ["everscale", "sui", "aptos", "tron"]) {
    assert.equal(qrWalletConnector(family, [injected, relay]), undefined);
  }
});
