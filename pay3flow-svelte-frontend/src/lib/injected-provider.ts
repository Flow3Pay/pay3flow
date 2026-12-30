/**
 * Adapter for browser-injected EIP-1193 wallets.
 *
 * Brave and several extensions expose their provider behind a Proxy whose
 * `get` trap returns a freshly bound function for a property the target
 * declares non-configurable and non-writable. V8 rejects that as an invariant
 * violation, so a plain `provider.request` / `provider.on` read throws — which
 * member breaks depends on the wallet. Everything here reads defensively and
 * hands wagmi a plain object, so its injected connector never inspects the
 * proxied one.
 */

import type { EIP1193Provider } from "viem";

/** Read one member without tripping the Proxy invariant, or `undefined`. */
export function providerMember(provider: object, name: string): unknown {
  try {
    // The descriptor comes from the target untouched, so it survives a get
    // trap that would throw.
    const descriptor = Object.getOwnPropertyDescriptor(provider, name);
    if (descriptor) return descriptor.value ?? descriptor.get?.call(provider);
  } catch {
    // Fall through to the direct read below.
  }
  try {
    return (provider as Record<string, unknown>)[name];
  } catch {
    return undefined;
  }
}

export interface InjectedTarget {
  id: string;
  name: string;
  provider: EIP1193Provider;
}

/**
 * Wrap an injected provider for wagmi. Returns `undefined` when the browser
 * has no usable injected wallet, which lets wagmi fall back to its own
 * EIP-6963 detection instead of failing configuration.
 */
export function injectedProviderAdapter(
  provider: unknown,
  id: string,
  name: string,
): InjectedTarget | undefined {
  if (!provider || typeof provider !== "object") return undefined;
  const request = providerMember(provider, "request");
  if (typeof request !== "function") return undefined;
  const on = providerMember(provider, "on");
  const off = providerMember(provider, "off");
  const remove = providerMember(provider, "removeListener");

  return {
    id,
    name,
    provider: {
      request: request.bind(provider) as EIP1193Provider["request"],
      // A wallet whose event API is unreadable still connects and signs; only
      // live account/chain updates are lost, so a no-op beats refusing to run.
      on: typeof on === "function" ? (on.bind(provider) as EIP1193Provider["on"]) : () => {},
      removeListener: (event, listener) => {
        try {
          // Prefer the equivalent `off` API where a wallet offers it.
          if (typeof off === "function") off.call(provider, event, listener);
          else if (typeof remove === "function") remove.call(provider, event, listener);
        } catch {
          // Event subscriptions are scoped to the cached connector lifetime.
        }
      },
    } satisfies EIP1193Provider,
  };
}

/** Adding a network does not imply that the wallet also activated it.
 * Some providers omit chainChanged or update eth_chainId asynchronously. */
export async function switchInjectedChain(provider: EIP1193Provider, chain: import("viem").Chain) {
  const chainId = `0x${chain.id.toString(16)}` as const;
  const active = async () => Number(await provider.request({ method: "eth_chainId" })) === chain.id;
  const activate = () => provider.request({ method: "wallet_switchEthereumChain", params: [{ chainId }] });
  try {
    await activate();
  } catch (error) {
    const rpc = error as { code?: number; data?: { originalError?: { code?: number } } } | null;
    if (rpc?.code === 4001 || (rpc?.code !== 4902 && rpc?.data?.originalError?.code !== 4902)) throw error;
    await provider.request({
      method: "wallet_addEthereumChain",
      params: [{
        chainId, chainName: chain.name, nativeCurrency: chain.nativeCurrency,
        rpcUrls: [...chain.rpcUrls.default.http],
        blockExplorerUrls: chain.blockExplorers ? [chain.blockExplorers.default.url] : undefined,
      }],
    });
    if (await active()) return;
    await activate();
  }
  for (let attempt = 0; attempt < 8; attempt++) {
    if (attempt) await new Promise(resolve => setTimeout(resolve, 150));
    if (await active()) return;
  }
  throw new Error(`Switch your wallet to ${chain.name} and retry.`);
}
