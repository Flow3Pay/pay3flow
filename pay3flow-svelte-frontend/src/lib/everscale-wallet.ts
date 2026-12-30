/** The injected EVER Wallet RPC API, including its raw string addresses.
 * https://docs.broxus.com/pages/raw/provider-api.html
 */
import { walletError } from "./wallet-errors.ts";

export interface EverscaleProvider {
  request(args: { method: "getProviderState" }): Promise<EverscaleState>;
  request(args: { method: "requestPermissions"; params: { permissions: ["basic", "accountInteraction"] } }): Promise<EverscalePermissions>;
  request(args: { method: "signData"; params: { publicKey: string; data: string; withSignatureId: false } }): Promise<{ signature: string }>;
  request(args: { method: "sendMessage"; params: { sender: string; recipient: string; amount: string; bounce: boolean } }): Promise<{ transaction: { id: { hash: string } } }>;
  request(args: { method: "sendExternalMessage"; params: import("./otc/everscale-multisig").EverCall }): Promise<{ transaction: { id: { hash: string } } }>;
  request(args: { method: "disconnect" }): Promise<unknown>;
  addListener(event: string, listener: (value: unknown) => void): unknown;
  removeListener(event: string, listener: (value: unknown) => void): unknown;
}

export interface EverscalePermissions {
  accountInteraction?: { address: string; publicKey?: string };
}

export interface EverscaleState {
  selectedConnection: string;
  networkId: number;
  permissions: EverscalePermissions;
}

export interface EverscaleConnection {
  family: "everscale";
  address: string;
  networkId: number;
  provider: EverscaleProvider;
}

export function isEverscaleAddress(address: string): boolean {
  return /^(?:0|-1):[\da-f]{64}$/i.test(address);
}

async function injectedProvider(): Promise<EverscaleProvider> {
  const browser = window as Window & { __ever?: EverscaleProvider; __hasEverscaleProvider?: boolean };
  if (browser.__ever) return browser.__ever;
  if (document.readyState !== "complete") {
    await new Promise<void>(resolve => window.addEventListener("load", () => resolve(), { once: true }));
  }
  if (browser.__ever) return browser.__ever;
  if (!browser.__hasEverscaleProvider) throw new Error("Install EVER Wallet, or open Pay3Flow in its browser, to connect Everscale.");
  // EVER Wallet can advertise itself before its RPC object is initialized.
  return new Promise((resolve, reject) => {
    const cleanup = () => { window.clearTimeout(timer); window.removeEventListener("ever#initialized", initialized); };
    const initialized = () => {
      if (!browser.__ever) return;
      cleanup();
      resolve(browser.__ever);
    };
    const timer = window.setTimeout(() => { cleanup(); reject(new Error("EVER Wallet did not initialize. Unlock it and try again.")); }, 10_000);
    window.addEventListener("ever#initialized", initialized);
    initialized();
  });
}

const EVER_REQUEST_TIMEOUT_MS = 25_000;

// EVER Wallet proxies its RPC through the extension. When that endpoint is
// unreachable the request never settles, so cap every handshake call.
function everRequest<T>(provider: EverscaleProvider, args: { method: string; params?: unknown }): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const timer = window.setTimeout(() => reject(new Error("EVER Wallet did not respond. Unlock the extension, check its network connection and try again.")), EVER_REQUEST_TIMEOUT_MS);
    (provider.request as unknown as (request: { method: string; params?: unknown }) => Promise<T>)(args)
      .then(value => { window.clearTimeout(timer); resolve(value); }, error => {
        window.clearTimeout(timer);
        reject(walletError(error, "EVER Wallet request failed. Try again."));
      });
  });
}

function connection(provider: EverscaleProvider, state: EverscaleState): EverscaleConnection | null {
  const address = state.permissions.accountInteraction?.address;
  // The documented connection group distinguishes Everscale from other TVM
  // networks offered by EVER Wallet. Keep the reported numeric id for updates.
  if (state.selectedConnection !== "mainnet" || !Number.isInteger(state.networkId) || !address || !isEverscaleAddress(address)) return null;
  return { family: "everscale", address: address.toLowerCase(), networkId: state.networkId, provider };
}

export async function connectEverscale(): Promise<EverscaleConnection> {
  const provider = await injectedProvider();
  const initial = await everRequest<EverscaleState>(provider, { method: "getProviderState" });
  if (initial.selectedConnection !== "mainnet") throw new Error("Switch EVER Wallet to Everscale mainnet and try again.");
  await everRequest<EverscalePermissions>(provider, { method: "requestPermissions", params: { permissions: ["basic", "accountInteraction"] } });
  const state = await everRequest<EverscaleState>(provider, { method: "getProviderState" });
  if (state.selectedConnection !== "mainnet") throw new Error("Switch EVER Wallet to Everscale mainnet and try again.");
  const wallet = connection(provider, state);
  if (!wallet) throw new Error("Unlock EVER Wallet and authorize this website.");
  return wallet;
}

/** Restore permissions without requesting access or opening a wallet prompt. */
export async function restoreEverscale(): Promise<EverscaleConnection | null> {
  const provider = await injectedProvider();
  return connection(provider, await everRequest<EverscaleState>(provider, { method: "getProviderState" }));
}

export function observeEverscale(wallet: EverscaleConnection, changed: (wallet: EverscaleConnection | null) => void): () => void {
  let revision = 0;
  let active = true;
  const refresh = async () => {
    const current = ++revision;
    try {
      const state = await wallet.provider.request({ method: "getProviderState" });
      if (active && current === revision) changed(connection(wallet.provider, state));
    } catch {
      if (active && current === revision) changed(null);
    }
  };
  const clear = () => { ++revision; if (active) changed(null); };
  const events = ["permissionsChanged", "networkChanged", "connected"];
  const clears = ["disconnected", "loggedOut"];
  for (const event of events) wallet.provider.addListener(event, refresh);
  for (const event of clears) wallet.provider.addListener(event, clear);
  // Reconcile changes that occurred between connection and listener setup.
  void refresh();
  return () => {
    active = false;
    ++revision;
    for (const event of events) wallet.provider.removeListener(event, refresh);
    for (const event of clears) wallet.provider.removeListener(event, clear);
  };
}
