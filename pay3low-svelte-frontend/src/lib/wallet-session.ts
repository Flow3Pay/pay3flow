import type { WalletConnector, WalletPairing } from "./wallet-connector-choice";
import { get, writable } from "svelte/store";
import { sameWalletAddress } from "./wallet-amount";
import { connectForNetwork, disconnectWallet, observeWallet, restoreWallet, walletFamily, type ConnectedWallet, type WalletFamily } from "./wallet-execution";

export const wallets = writable<Partial<Record<WalletFamily, ConnectedWallet>>>({});
const subscriptions = new Map<WalletFamily, () => void>();
const pending = new Map<WalletFamily, { network: string; connector?: WalletConnector; promise: Promise<ConnectedWallet> }>();
const generations = new Map<WalletFamily, number>();
const STORAGE_KEY = "pay3flow.wallet-families";
const CONNECT_TIMEOUT_MS = 90_000;
let restoration: Promise<void> | null = null;
const restoring = new Map<WalletFamily, Promise<void>>();

// Only wait for providers relevant to this login. One matching wallet is
// sufficient even if another wallet SDK has not finished restoring.
export async function restoreLoginWallets(chains: string[], matched: () => boolean) {
  void restoreWallets();
  if (matched()) return;
  const families = new Set(chains.map(walletFamily));
  const jobs = [...restoring].filter(([family]) => families.has(family));
  await new Promise<void>(resolve => {
    void Promise.all(jobs.map(async ([, ready]) => {
      await ready;
      if (matched()) resolve();
    })).then(() => resolve());
  });
}

// Every wallet family has its own handshake, and a wallet whose extension
// backend is unreachable never answers. Cap the wait so the dialog reports an
// error instead of spinning forever.
function withConnectTimeout<T>(promise: Promise<T>, pairing?: WalletPairing): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const signal = pairing?.controller.signal;
    const cancel = () => { cleanup(); reject(signal?.reason); };
    const cleanup = () => {
      window.clearTimeout(timer);
      signal?.removeEventListener("abort", cancel);
    };
    const timer = window.setTimeout(() => {
      if (pairing) pairing.controller.abort(new Error("Wallet connection timed out"));
      else reject(new Error("Wallet connection timed out. Check the wallet window or extension and try again."));
    }, CONNECT_TIMEOUT_MS);
    signal?.addEventListener("abort", cancel, { once: true });
    promise.then(value => { cleanup(); resolve(value); }, error => { cleanup(); reject(error); });
  });
}

function remember() {
  try { localStorage.setItem(STORAGE_KEY, JSON.stringify(Object.keys(get(wallets)))); } catch { /* Optional persistence. */ }
}

async function retain(wallet: ConnectedWallet, generation: number) {
  const family = wallet.family;
  subscriptions.get(family)?.();
  wallets.update(state => ({ ...state, [family]: wallet }));
  remember();
  const unsubscribe = await observeWallet(wallet, value => {
    if (generations.get(family) !== generation) return;
    const current = get(wallets)[family];
    if (current && value && sameWalletAddress(family, current.address, value.address)
      && (current.family !== "evm" || (value.family === "evm" && current.chainId === value.chainId && current.walletConnect === value.walletConnect))
      && (current.family !== "everscale" || (value.family === "everscale" && current.networkId === value.networkId))) return;
    wallets.update(state => {
      const next = { ...state };
      if (value) next[family] = value;
      else delete next[family];
      return next;
    });
    remember();
  });
  if (generations.get(family) !== generation) unsubscribe();
  else subscriptions.set(family, unsubscribe);
}

export async function connectWallet(network: string, connector?: WalletConnector): Promise<ConnectedWallet> {
  const family = walletFamily(network);
  if (!family) throw new Error(`Wallet connection is unavailable for ${network}`);
  const inProgress = pending.get(family);
  if (inProgress) {
    if (inProgress.network === network && (!connector || inProgress.connector === connector)) return inProgress.promise;
    throw new Error("Another wallet connection is in progress. Finish it and try again.");
  }
  const generation = (generations.get(family) ?? 0) + 1;
  const previousGeneration = generations.get(family);
  generations.set(family, generation);
  const promise = (async () => {
    const pairing = typeof connector === "object" ? connector : undefined;
    pairing?.controller.signal.throwIfAborted();
    const wallet = await withConnectTimeout(connectForNetwork(network, typeof connector === "string" ? connector : pairing?.id, pairing), pairing);
    pairing?.controller.signal.throwIfAborted();
    pairing?.approved();
    if (generations.get(family) !== generation) throw new Error("Wallet connection was cancelled");
    await retain(wallet, generation);
    return wallet;
  })();
  pending.set(family, { network, connector, promise });
  try { return await promise; }
  catch (error) {
    // A rejected chain switch leaves the existing wallet and its observer active.
    if (subscriptions.has(family) && previousGeneration !== undefined && generations.get(family) === generation) {
      generations.set(family, previousGeneration);
    }
    throw error;
  } finally { pending.delete(family); }
}

export async function disconnectFamily(family: WalletFamily) {
  generations.set(family, (generations.get(family) ?? 0) + 1);
  subscriptions.get(family)?.();
  subscriptions.delete(family);
  const wallet = get(wallets)[family];
  wallets.update(state => { const next = { ...state }; delete next[family]; return next; });
  remember();
  if (wallet) await disconnectWallet(wallet);
}

export function restoreWallets(): Promise<void> {
  if (restoration) return restoration;
  restoration = (async () => {
    let families: unknown;
    try { families = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? "[]"); } catch { return; }
    if (!Array.isArray(families)) return;
    for (const family of families) {
      if (["evm", "near", "tron", "everscale", "solana", "sui", "aptos", "ton"].includes(family)) {
        restoring.set(family, restoreFamily(family));
      }
    }
    await Promise.all(restoring.values());
    restoring.clear();
  })();
  return restoration;
}

async function restoreFamily(family: WalletFamily) {
  const generation = generations.get(family) ?? 0;
  generations.set(family, generation);
  try {
    const wallet = await withConnectTimeout(restoreWallet(family));
    if (wallet && generations.get(family) === generation) await retain(wallet, generation);
  } catch { /* Missing or locked wallets can be connected explicitly later. */ }
}
