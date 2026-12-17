import assert from "node:assert/strict";
import test from "node:test";

import { injectedProviderAdapter, providerMember } from "../src/lib/injected-provider.ts";

/**
 * Brave and several extensions expose a provider whose `get` trap returns a
 * freshly bound function for a non-configurable, non-writable property. V8
 * rejects that as an invariant violation, so a plain read throws.
 */
function proxiedProvider(members: Record<string, unknown>) {
  const target = {};
  for (const [name, value] of Object.entries(members)) {
    Object.defineProperty(target, name, { value, writable: false, configurable: false, enumerable: true });
  }
  return new Proxy(target, {
    get(object, property, receiver) {
      const value = Reflect.get(object, property, receiver);
      return typeof value === "function" ? value.bind(object) : value;
    },
  });
}

test("a plain read of the proxied provider throws, the descriptor read does not", () => {
  const provider = proxiedProvider({ request: async () => "0x1" }) as Record<string, unknown>;
  assert.throws(() => provider.request, /proxy/i);
  assert.equal(typeof providerMember(provider, "request"), "function");
  assert.equal(providerMember(provider, "missing"), undefined);
});

test("the adapter keeps a proxied wallet usable", async () => {
  const seen: string[] = [];
  const provider = proxiedProvider({
    request: async ({ method }: { method: string }) => {
      seen.push(method);
      return method === "eth_chainId" ? "0x1" : ["0xabc"];
    },
    on: () => seen.push("on"),
    removeListener: () => seen.push("removeListener"),
  });

  const target = injectedProviderAdapter(provider, "pay3flow-injected", "Browser wallet");
  assert.ok(target);
  assert.deepEqual([target.id, target.name], ["pay3flow-injected", "Browser wallet"]);
  assert.equal(await target.provider.request({ method: "eth_chainId" }), "0x1");
  target.provider.on("accountsChanged", () => {});
  target.provider.removeListener("accountsChanged", () => {});
  assert.deepEqual(seen, ["eth_chainId", "on", "removeListener"]);
});

test("an unreadable event API degrades to a no-op instead of refusing to connect", async () => {
  const calls: string[] = [];
  const provider = proxiedProvider({
    request: async () => "0x1",
    off: () => calls.push("off"),
  });

  const target = injectedProviderAdapter(provider, "id", "name");
  assert.ok(target);
  assert.doesNotThrow(() => target.provider.on("accountsChanged", () => {}));
  // `off` is preferred over `removeListener` when a wallet offers both.
  target.provider.removeListener("accountsChanged", () => {});
  assert.deepEqual(calls, ["off"]);
});

test("a browser without a usable injected wallet falls back to wagmi detection", () => {
  assert.equal(injectedProviderAdapter(undefined, "id", "name"), undefined);
  assert.equal(injectedProviderAdapter(null, "id", "name"), undefined);
  assert.equal(injectedProviderAdapter({}, "id", "name"), undefined);
  assert.equal(injectedProviderAdapter({ request: "not callable" }, "id", "name"), undefined);
});
