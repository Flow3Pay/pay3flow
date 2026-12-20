import test from "node:test";
import assert from "node:assert/strict";
import { isWalletRejection, walletError, walletErrorMessage } from "../src/lib/wallet-errors.ts";

test("wallet errors read plain JSON-RPC rejections instead of discarding them", () => {
  const rejectedByUser = { code: 3, message: "Rejected by user", data: {}, stack: "RpcError" };
  assert.equal(walletErrorMessage(rejectedByUser), "Rejected by user");
  assert.equal(isWalletRejection(rejectedByUser), true);

  const invalidRequest = { code: 2, message: "Specified sender is not allowed", data: {} };
  assert.equal(walletErrorMessage(invalidRequest), "Specified sender is not allowed");
  assert.equal(isWalletRejection(invalidRequest), false);

  assert.equal(walletErrorMessage({ error: { message: "Wallet is locked" } }), "Wallet is locked");
  assert.equal(walletErrorMessage({ data: { message: "Insufficient funds" } }), "Insufficient funds");
  assert.equal(walletErrorMessage("  Transfer was rejected  "), "Transfer was rejected");
  assert.equal(walletErrorMessage(new Error("User rejected the request")), "User rejected the request");
  assert.equal(walletErrorMessage(null, "Fallback"), "Fallback");
  assert.equal(walletErrorMessage({}, "Fallback"), "Fallback");
});

test("wallet rejections map user declines from text and standard codes", () => {
  for (const reason of [
    { message: "Rejected by user" },
    { message: "The request was rejected; please try again" },
    { message: "User denied transaction signature" },
    { code: 4001 },
    { code: 6 },
    Object.assign(new Error("denied the transfer"), { name: "UserRejectedRequestError" }),
  ]) {
    assert.equal(isWalletRejection(reason), true, JSON.stringify(reason));
  }
  assert.equal(isWalletRejection({ code: 3, message: "RPC timeout" }), false);
});

test("walletError turns provider rejection objects into Errors with the wallet message", () => {
  const original = new Error("Already normalized");
  assert.equal(walletError(original), original);

  const converted = walletError({ code: 2, name: "RpcError", message: "Action phase failed" }, "Fallback");
  assert.ok(converted instanceof Error);
  assert.equal(converted.message, "Action phase failed");
  assert.equal((converted as Error & { code?: unknown }).code, 2);
  assert.equal(converted.name, "RpcError");
});
