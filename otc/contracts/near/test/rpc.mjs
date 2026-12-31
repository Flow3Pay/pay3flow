import { setTimeout as delay } from "node:timers/promises";

const url = process.env.NEAR_TESTNET_RPC_URL || "https://test.rpc.fastnear.com";

export async function rpc(method, params) {
  for (let attempt = 0; attempt < 6; ++attempt) {
    let response;
    try {
      response = await fetch(url, {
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
      const retryAfter = Number(response.headers.get("retry-after")) || 0;
      await response.body?.cancel();
      await delay(1000 * Math.min(60, Math.max(retryAfter, 2 ** (attempt + 1))));
      continue;
    }
    if (!response.ok) throw new Error(`RPC ${method} HTTP ${response.status}`);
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

export async function view(accountId, methodName, args = {}, block_id) {
  const result = await rpc("query", {
    request_type: "call_function",
    ...(block_id ? { block_id } : { finality: "final" }),
    account_id: accountId,
    method_name: methodName,
    args_base64: Buffer.from(JSON.stringify(args)).toString("base64"),
  });
  const bytes = Array.isArray(result.result)
    ? Buffer.from(result.result)
    : Buffer.from(result.result || "", "base64");
  return bytes.length ? JSON.parse(bytes.toString("utf8")) : null;
}
