// Pinned upstream Verifier shared by the sandbox, testnet and read-only replay.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";

const release = "https://github.com/near/intents/releases/download/defuse/v0.4.2/defuse.wasm";

export function verifyDefuse(code) {
  assert.equal(createHash("sha256").update(code).digest("hex"),
    "f67f9559b3b512c52dfa11723a28b9119bcf773ac01780370d6409e5f1fb20e5",
    "expected near/intents defuse/v0.4.2");
  return code;
}

export async function loadDefuse() {
  const path = process.env.OTC_TESTNET_DEFUSE_WASM;
  if (path) return verifyDefuse(readFileSync(path));
  const response = await fetch(release);
  if (!response.ok) throw new Error(`${release}: HTTP ${response.status}`);
  return verifyDefuse(Buffer.from(await response.arrayBuffer()));
}
