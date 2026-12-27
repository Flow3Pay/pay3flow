import type { WalletPairing } from "./wallet-connector-choice";
import { env } from "$env/dynamic/public";
import type { RouteExecution, RouteExecutionAction } from "$lib/exchange";
import type { EIP1193Provider } from "viem";
import type { AppKitNetwork } from "@reown/appkit/networks";
import { sei } from "viem/chains";
import { injectedProviderAdapter, switchInjectedChain } from "./injected-provider";
import { decimalToAtomic, atomicToDecimal, sameWalletAddress } from "./wallet-amount";
import { TRON_CHAIN_ID, connectTronProvider, ensureTronMainnet, tronProvider, tronAddress, broadcastTron, type TronProvider } from "./tron-wallet";
import { connectEverscale, restoreEverscale, observeEverscale, isEverscaleAddress, type EverscaleConnection } from "./everscale-wallet";
import {
  assertExtraWalletCurrent,
  connectExtraWallet,
  disconnectExtraWallet,
  executeExtraDeposit,
  executeSolanaTransfer,
  executeTonTransfer,
  extraWalletChoices,
  hasExtraExecutionFunds,
  isExtraNetwork,
  observeExtraWallet,
  restoreExtraWallet,
  rememberedWallet,
  validateExtraRecipient,
  type ExtraWallet,
} from "./wallet-multichain";

type Hex = `0x${string}`;
type Address = `0x${string}`;

export type ConnectedWallet = EvmConnection | NearConnection | TronConnection | EverscaleConnection | ExtraWallet;
export type WalletFamily = ConnectedWallet["family"];

export interface EvmConnection {
  family: "evm";
  walletConnect?: boolean;
  address: Address;
  chainId: number;
  config: unknown;
}

export interface NearConnection {
  family: "near";
  address: string;
  selector: Awaited<ReturnType<typeof import("@near-wallet-selector/core")["setupWalletSelector"]>>;
}

export interface TronConnection {
  family: "tron";
  address: string;
  chainId: number;
  provider: TronProvider;
}

let nearApp: Promise<NearConnection["selector"]> | null = null;
let evmApp: Promise<{ modal: import("@reown/appkit").AppKit; config: unknown }> | null = null;
let injectedEvmApp: Promise<{ config: unknown }> | null = null;

const LEGACY_EVM_CONNECTOR_ID = "pay3flow-injected";
const EVM_CONNECTOR_KEY = "pay3flow.evm-connector";

let lastEvmConnector: string | null = null;
function preferredEvmConnector() {
  if (lastEvmConnector) return lastEvmConnector;
  try { return localStorage.getItem(EVM_CONNECTOR_KEY); } catch { return null; }
}

export function preferredWalletConnector(family: WalletFamily) {
  if (family === "evm") return preferredEvmConnector();
  if (family === "solana" || family === "sui" || family === "ton") return rememberedWallet(family);
  return null;
}

function rememberEvmConnector(id: string) {
  lastEvmConnector = id;
  try { localStorage.setItem(EVM_CONNECTOR_KEY, id); } catch { /* Optional persistence. */ }
}

function injectedWalletTarget() {
  const provider = hasInjectedEvmProvider() ? (window as Window & { ethereum?: unknown }).ethereum : undefined;
  return injectedProviderAdapter(provider, LEGACY_EVM_CONNECTOR_ID, "Browser wallet");
}

export interface PreparedWalletAction {
  expectedOutput?: string;
  expectedFee?: { asset: string; amount: string };
  expiresAt?: string;
  submit: () => Promise<
    | { reference: string; kind: "transaction_hash" | "order_uid" }
    | { kind: "approval_confirmed" }
  >;
}

const CHAIN_NAMES: Record<string, number> = {
  ethereum: 1,
  gnosis: 100,
  "arbitrum-one": 42161,
  base: 8453,
  "polygon-pos": 137,
  "avalanche-c": 43114,
  "bnb-smart-chain": 56,
  optimism: 10,
  linea: 59144,
  plasma: 9745,
  ink: 57073,
  sei: 1329,
};

const erc20Abi = [
  { type: "function", name: "decimals", stateMutability: "view", inputs: [], outputs: [{ name: "decimals", type: "uint8" }] },
  { type: "function", name: "balanceOf", stateMutability: "view", inputs: [{ name: "account", type: "address" }], outputs: [{ name: "balance", type: "uint256" }] },
  { type: "function", name: "allowance", stateMutability: "view", inputs: [{ name: "owner", type: "address" }, { name: "spender", type: "address" }], outputs: [{ name: "amount", type: "uint256" }] },
  { type: "function", name: "approve", stateMutability: "nonpayable", inputs: [{ name: "spender", type: "address" }, { name: "amount", type: "uint256" }], outputs: [{ name: "ok", type: "bool" }] },
  { type: "function", name: "transfer", stateMutability: "nonpayable", inputs: [{ name: "recipient", type: "address" }, { name: "amount", type: "uint256" }], outputs: [{ name: "ok", type: "bool" }] },
] as const;

const COW_SETTLEMENT = "0x9008D19f58AAbD9eD0D60971565AA8510560ab41" as const;
const COW_VAULT_RELAYER = "0xC92E8bdf79f0507f65a392b0ab4667716BFE0110" as Address;
// EIP-712 schema published by CoW Protocol (GPv2Order.Data).
const COW_ORDER_TYPES = {
  Order: [
    { name: "sellToken", type: "address" },
    { name: "buyToken", type: "address" },
    { name: "receiver", type: "address" },
    { name: "sellAmount", type: "uint256" },
    { name: "buyAmount", type: "uint256" },
    { name: "validTo", type: "uint32" },
    { name: "appData", type: "bytes32" },
    { name: "feeAmount", type: "uint256" },
    { name: "kind", type: "string" },
    { name: "partiallyFillable", type: "bool" },
    { name: "sellTokenBalance", type: "string" },
    { name: "buyTokenBalance", type: "string" },
  ],
} as const;

type CowOrder = {
  sellToken: Address;
  buyToken: Address;
  receiver: Address;
  sellAmount: bigint;
  buyAmount: bigint;
  validTo: number;
  appData: Hex;
  feeAmount: bigint;
  kind: "sell";
  partiallyFillable: false;
  sellTokenBalance: "erc20";
  buyTokenBalance: "erc20";
};

function cowQuote(action: Extract<RouteExecutionAction, { kind: "cow_order" }>): Record<string, unknown> {
  const raw = action.quote;
  const nested = raw.quote;
  return (nested && typeof nested === "object" ? nested : raw) as Record<string, unknown>;
}

function cowString(record: Record<string, unknown>, ...names: string[]): string | undefined {
  for (const name of names) {
    const value = record[name];
    if (typeof value === "string" && value.length) return value;
    if (typeof value === "number" && Number.isFinite(value)) return String(value);
  }
  return undefined;
}

function cowAmount(record: Record<string, unknown>, ...names: string[]): bigint | undefined {
  const value = cowString(record, ...names);
  if (value === undefined) return undefined;
  if (!/^\d+$/.test(value)) throw new Error("CoW quote returned a non-integer amount");
  return BigInt(value);
}

function cowOrder(
  quote: Record<string, unknown>,
  action: Extract<RouteExecutionAction, { kind: "cow_order" }>,
  execution: RouteExecution,
): CowOrder {
  const sellAmount = cowAmount(quote, "sellAmount", "sell_amount") ?? cowAmount({ amount: action.sell_amount }, "amount");
  const buyAmount = cowAmount(quote, "buyAmount", "buy_amount");
  if (sellAmount === undefined || buyAmount === undefined) throw new Error("CoW quote did not include the expected amounts");
  const validTo = Number(cowString(quote, "validTo", "valid_to") ?? Math.floor(Date.parse(execution.quote_expires_at) / 1000));
  if (!Number.isSafeInteger(validTo) || validTo <= 0) throw new Error("CoW quote did not include a valid expiry");
  const appData = cowString(quote, "appData", "app_data") ?? `0x${"0".repeat(64)}`;
  if (!/^0x[0-9a-f]{64}$/i.test(appData)) throw new Error("CoW quote returned an invalid appData hash");
  return {
    sellToken: String(quote.sellToken ?? quote.sell_token ?? action.sell_token) as Address,
    buyToken: String(quote.buyToken ?? quote.buy_token ?? action.buy_token) as Address,
    receiver: String(quote.receiver ?? execution.recipient) as Address,
    sellAmount,
    buyAmount,
    validTo,
    appData: appData as Hex,
    feeAmount: cowAmount(quote, "feeAmount", "fee_amount") ?? 0n,
    kind: "sell",
    partiallyFillable: false,
    sellTokenBalance: "erc20",
    buyTokenBalance: "erc20",
  };
}

function cowQuoteId(quote: Record<string, unknown>): { quoteId?: number | string } {
  const id = quote.id;
  return typeof id === "number" || (typeof id === "string" && id.length) ? { quoteId: id } : {};
}

function networkOf(asset: string): string {
  return asset.split("@", 2)[1]?.toLowerCase() ?? "";
}

export function walletFamily(network: string): ConnectedWallet["family"] | null {
  if (network.toLowerCase() === "near") return "near";
  if (network.toLowerCase() === "tron") return "tron";
  if (network.toLowerCase() === "everscale") return "everscale";
  const normalized = network.toLowerCase();
  if (isExtraNetwork(normalized)) return normalized;
  return CHAIN_NAMES[normalized] ? "evm" : null;
}

function isExtraWallet(wallet: ConnectedWallet): wallet is ExtraWallet {
  return isExtraNetwork(wallet.family);
}

function isExtraFamily(family: WalletFamily): family is ExtraWallet["family"] {
  return isExtraNetwork(family);
}

export function chainIdForNetwork(network: string): number | null {
  return CHAIN_NAMES[network.toLowerCase()] ?? null;
}

// A browser wallet without `wallet_switchEthereumChain` cannot be moved by the page, so ask the trader to switch it by hand.
async function switchEvmChain(config: unknown, chainId: number): Promise<void> {
  const { getAccount, switchChain } = await import("@wagmi/core");
  const wagmi = config as Parameters<typeof switchChain>[0];
  const { connector } = getAccount(wagmi);
  const chain = wagmi.chains.find(item => item.id === chainId);
  try {
    if (connector?.type === "injected" && chain) {
      const provider = await connector.getProvider() as EIP1193Provider;
      await switchInjectedChain(provider, chain);
      if (getAccount(wagmi).connector !== connector) throw new Error("Wallet changed during network switch");
      if (getAccount(wagmi).chainId !== chainId) connector.onChainChanged(`0x${chainId.toString(16)}`);
      return;
    }
    await switchChain(wagmi, { chainId });
  } catch (error) {
    try {
      if (localStorage.getItem("pay3flow.debug.wallet") === "1") {
        console.debug("EVM switch failed", { chainId, connector: connector?.id, code: (error as { code?: number })?.code });
      }
    } catch { /* Storage is optional. */ }
    if ((error as { name?: string } | null)?.name === "SwitchChainNotSupportedError") throw new Error(`Switch your wallet to chain ${chainId} and retry.`);
    throw error;
  }
}

function hasInjectedEvmProvider(): boolean {
  try {
    return !!(window as Window & { ethereum?: EIP1193Provider }).ethereum;
  } catch {
    return false;
  }
}

export function usesAppKitEvm(): boolean {
  if (!walletConnectEvmAvailable()) return false;
  const preferred = preferredEvmConnector();
  if (preferred) return preferred === WALLETCONNECT_EVM_CONNECTOR_ID || preferred === "appkit";
  const mobile = matchMedia("(max-width: 980px)").matches
    && (navigator.maxTouchPoints > 0 || /Android|iPhone|iPad|iPod/i.test(navigator.userAgent));
  return !(mobile && hasInjectedEvmProvider());
}

async function appKit() {
  if (!evmApp) {
    evmApp = (async () => {
      const projectId = env.PUBLIC_REOWN_PROJECT_ID?.trim();
      if (!projectId) throw new Error("PUBLIC_REOWN_PROJECT_ID is not configured");
      const [{ createAppKit }, { WagmiAdapter }, networks] = await Promise.all([
        import("@reown/appkit"),
        import("@reown/appkit-adapter-wagmi"),
        import("@reown/appkit/networks"),
      ]);
      const supported: [AppKitNetwork, ...AppKitNetwork[]] = [networks.mainnet, networks.gnosis, networks.arbitrum, networks.base, networks.polygon, networks.avalanche, networks.bsc, networks.optimism, networks.linea, networks.plasma, networks.ink, sei];
      const adapter = new WagmiAdapter({
        projectId,
        networks: supported,
        customRpcUrls: {
          "eip155:1": [{ url: "https://ethereum-rpc.publicnode.com" }, { url: "https://eth-mainnet.public.blastapi.io" }],
        },
      });
      const modal = createAppKit({
        adapters: [adapter],
        networks: supported,
        projectId,
        metadata: {
          name: "Pay3Flow",
          description: "Non-custodial route execution",
          url: window.location.origin,
          icons: [`${window.location.origin}/icons/assets/pay3flow-mark.svg`],
        },
        features: { analytics: false, email: false, socials: false },
      });
      return { modal, config: adapter.wagmiConfig };
    })().catch(error => {
      evmApp = null;
      throw error;
    });
  }
  return evmApp;
}

// AppKit starts the actual session proposal while fetching the URI. Subscribe
// first so even a synchronous display_uri event reaches our own QR renderer.
async function pairEvm(modal: import("@reown/appkit").AppKit, pairing: WalletPairing) {
  const { signal } = pairing.controller;
  await modal.ready();
  signal.throwIfAborted();
  modal.resetWalletConnectUri();
  let topic: string | undefined;
  const unsubscribe = modal.subscribeWalletConnectUri(() => {
    const { wcUri } = modal.getWalletConnectUri();
    if (wcUri?.startsWith("wc:")) {
      topic = wcUri.slice(3).split("@")[0];
      pairing.show(wcUri);
    }
  });
  const cancel = () => {
    unsubscribe();
    modal.resetWalletConnectUri();
    modal.resetConnectingWallet();
  };
  signal.addEventListener("abort", cancel, { once: true });
  try {
    await modal.prefetchWalletConnectUri();
    // AppKit shares a provider across attempts. A previous proposal may
    // settle after Back, even though the URI listener is already gone.
    const provider = await modal.getUniversalProvider();
    if (!topic || provider?.session?.pairingTopic !== topic) {
      throw new Error("WalletConnect did not return a relay session");
    }
    if (signal.aborted) await provider.disconnect().catch(() => {});
    signal.throwIfAborted();
  } finally {
    signal.removeEventListener("abort", cancel);
    if (!signal.aborted) cancel();
  }
}

async function waitForEvmAddress(modal: import("@reown/appkit").AppKit, walletConnect: boolean): Promise<Address> {
  const existing = modal.getAddress("eip155");
  if (existing?.startsWith("0x")) return existing as Address;
  return new Promise<Address>((resolve, reject) => {
    let unsubscribeAccount = () => {};
    let unsubscribeState = () => {};
    let finished = false;
    const cleanup = () => { finished = true; window.clearTimeout(timeout); unsubscribeAccount(); unsubscribeState(); };
    const timeout = window.setTimeout(() => { cleanup(); reject(new Error("Wallet connection timed out")); }, 120_000);
    unsubscribeAccount = modal.subscribeAccount(state => {
      if (!state.address?.startsWith("0x")) return;
      cleanup(); resolve(state.address as Address);
    }, "eip155");
    let opened = false;
    unsubscribeState = modal.subscribeState(state => {
      if (state.open) opened = true;
      else if (opened && !finished && !modal.getAddress("eip155")) { cleanup(); reject(new Error("Wallet connection was cancelled")); }
    });
    if (finished) { unsubscribeAccount(); unsubscribeState(); return; }
    const view = walletConnect ? "ConnectingWalletConnectBasic" : "Connect";
    void modal.open({ view, namespace: "eip155" }).catch(cause => { cleanup(); reject(cause); });
  });
}

async function injectedApp() {
  if (!injectedEvmApp) {
    injectedEvmApp = (async () => {
      const [{ createConfig, http, injected }, networks] = await Promise.all([
        import("@wagmi/core"),
        import("viem/chains"),
      ]);
      const supported = [networks.mainnet, networks.gnosis, networks.arbitrum, networks.base, networks.polygon, networks.avalanche, networks.bsc, networks.optimism, networks.linea, networks.plasma, networks.ink, sei] as const;
      // Wagmi discovers EIP-6963 announcements separately from this legacy
      // fallback. Keep the fallback's id stable even if injection arrives late.
      // `shimDisconnect: false` skips the extra `wallet_requestPermissions`
      // round-trip that stalls Rainbow and similar providers.
      const connector = injected({
        target: {
          id: LEGACY_EVM_CONNECTOR_ID,
          name: "Browser wallet",
          provider: () => injectedWalletTarget()?.provider,
        },
        shimDisconnect: false,
      });
      const transports = Object.fromEntries(supported.map((chain) => [
        chain.id,
        chain.id === 1
          ? http("https://ethereum-rpc.publicnode.com")
          : http(),
      ])) as Record<(typeof supported)[number]["id"], ReturnType<typeof http>>;
      const config = createConfig({
        chains: supported,
        connectors: [connector],
        transports,
      });
      return { config };
    })().catch(error => {
      injectedEvmApp = null;
      throw error;
    });
  }
  return injectedEvmApp;
}

interface EvmConnectorLike {
  id?: string;
  name?: string;
}

function evmConnectorOrder(config: unknown): EvmConnectorLike[] {
  const connectors = (config as { connectors?: EvmConnectorLike[] }).connectors;
  if (!Array.isArray(connectors)) return [];
  const announced = connectors.filter(connector => connector.id !== LEGACY_EVM_CONNECTOR_ID);
  const legacy = connectors.filter(connector => connector.id === LEGACY_EVM_CONNECTOR_ID);
  const order = [...announced, ...legacy];
  const preferred = preferredEvmConnector();
  const index = preferred ? order.findIndex(connector => connector.id === preferred) : -1;
  if (index > 0) order.unshift(...order.splice(index, 1));
  return order;
}

function isUserRejection(error: unknown): boolean {
  const value = error as { code?: number; name?: string } | null;
  return value?.code === 4001 || value?.name === "UserRejectedRequestError";
}

export interface EvmWalletChoice {
  id: string;
  name: string;
  icon?: string;
}

// Connector ids are EIP-6963 rdns identifiers, which stay the same across
// locales while the announced display names do not. Branding is served from
// our own origin so the dialog keeps its icons under the site CSP.
const EVM_WALLET_BRANDING: Record<string, { name?: string; icon?: string }> = {
  "io.metamask": { icon: "/icons/wallets/metamask.png" },
  "me.rainbow": { icon: "/icons/wallets/rainbow.png" },
  "com.trustwallet.app": { name: "Trust Wallet", icon: "/icons/wallets/trustwallet.png" },
  "com.trust.wallet": { name: "Trust Wallet", icon: "/icons/wallets/trustwallet.png" },
};

// Reown AppKit powers the WalletConnect relay. Without a project id the relay
// cannot be reached, so the connector is only offered when it is configured.
export const WALLETCONNECT_EVM_CONNECTOR_ID = "walletconnect";

export function walletConnectEvmAvailable(): boolean {
  return Boolean(env.PUBLIC_REOWN_PROJECT_ID?.trim());
}

export async function evmWalletChoices(): Promise<EvmWalletChoice[]> {
  const { config } = await injectedApp();
  const ordered = evmConnectorOrder(config);
  const announced = ordered.filter(connector => connector.id !== LEGACY_EVM_CONNECTOR_ID);
  // The legacy aggregated proxy is only a fallback; hide it when extensions
  // announce themselves so the picker lists real wallets.
  const visible = announced.length ? announced : ordered.filter(() => Boolean(injectedWalletTarget()));
  const injected = visible.map(connector => {
    const id = connector.id ?? "";
    const brand = EVM_WALLET_BRANDING[id];
    return {
      id,
      name: brand?.name ?? (connector.name || id || "Browser wallet"),
      icon: brand?.icon,
    };
  });
  if (walletConnectEvmAvailable()) {
    injected.push({ id: WALLETCONNECT_EVM_CONNECTOR_ID, name: "WalletConnect", icon: "/icons/wallets/walletconnect.svg" });
  }
  return injected;
}

export async function extraExecutionWalletChoices(network: string) {
  return extraWalletChoices(network);
}

async function connectInjectedEvm(config: unknown, chainId: number, connectorId?: string): Promise<EvmConnection> {
  const { connect, getAccount, getConnections, switchConnection } = await import("@wagmi/core");
  const wagmiConfig = config as Parameters<typeof getAccount>[0];
  async function activate() {
    if (getAccount(wagmiConfig).chainId !== chainId) await switchEvmChain(config, chainId);
    const active = getAccount(wagmiConfig);
    if (!active.address || !active.connector || active.chainId !== chainId) throw new Error("Wallet did not switch to the selected network");
    rememberEvmConnector(active.connector.id);
    return { family: "evm" as const, address: active.address, chainId, config };
  }
  const account = getAccount(wagmiConfig);
  if (account.isConnected && account.address && (!connectorId || account.connector?.id === connectorId)) return activate();
  const available = evmConnectorOrder(config);
  const connectors = connectorId ? available.filter(connector => connector.id === connectorId) : available;
  if (!connectors.length) throw new Error("No injected EVM wallet was found in this browser");
  let failure: unknown = null;
  for (const connector of connectors) {
    let timeout: number | undefined;
    try {
      const existing = getConnections(wagmiConfig).find(connection => connection.connector === connector);
      const connected = existing ? await switchConnection(wagmiConfig, { connector: existing.connector }) : await Promise.race([
        connect(wagmiConfig, { connector: connector as Parameters<typeof connect>[1]["connector"] }),
        new Promise<never>((_, reject) => {
          timeout = window.setTimeout(() => reject(new Error(`${connector.name ?? "Wallet"} did not respond. Check the wallet window and try again.`)), 30_000);
        }),
      ]);
      if (!connected.accounts[0]) throw new Error("Injected wallet did not return an account");
      // Never try another extension when this wallet connected but could not switch.
      return activate();
    } catch (error) {
      // A rejection means the trader declined this wallet: stop instead of
      // opening every other installed extension.
      if (isUserRejection(error)) throw error;
      failure = error;
    } finally {
      if (timeout !== undefined) window.clearTimeout(timeout);
    }
  }
  throw failure instanceof Error ? failure : new Error("No injected EVM wallet was found in this browser");
}

export async function connectEvm(network: string, connectorId?: string, pairing?: WalletPairing): Promise<EvmConnection> {
  const chainId = chainIdForNetwork(network);
  if (!chainId) throw new Error(`Embedded EVM execution is unavailable for ${network}`);
  const walletConnect = connectorId === WALLETCONNECT_EVM_CONNECTOR_ID;
  if (walletConnect && !walletConnectEvmAvailable()) throw new Error("WalletConnect is not configured");
  // Respect an explicitly chosen injected connector even when Reown is configured.
  if (walletConnect || (!connectorId && usesAppKitEvm())) {
    const { modal, config } = await appKit();
    if (pairing) await pairEvm(modal, pairing);
    else await waitForEvmAddress(modal, walletConnect);
    const { getAccount } = await import("@wagmi/core");
    const currentAccount = () => {
      const account = getAccount(config as Parameters<typeof getAccount>[0]);
      if (walletConnect && account.connector?.type !== "walletConnect") {
        throw new Error("WalletConnect did not return a relay session");
      }
      return account;
    };
    if (currentAccount().chainId !== chainId) await switchEvmChain(config, chainId);
    const active = currentAccount();
    if (!active.address || active.chainId !== chainId) throw new Error("Wallet did not switch to the selected network");
    const relay = active.connector?.type === "walletConnect";
    rememberEvmConnector(relay ? WALLETCONNECT_EVM_CONNECTOR_ID : "appkit");
    return { family: "evm", address: active.address, chainId, config, walletConnect: relay };
  }
  const { config } = await injectedApp();
  return connectInjectedEvm(config, chainId, connectorId);
}

// Only register bridges implementing the NEAR Wallet Selector interface.
// An EVM provider or a wallet that only receives NEAR cannot sign here.
function injectedNearModules(): import("@near-wallet-selector/core").WalletModuleFactory[] {
  type Bridge = import("@near-wallet-selector/core").InjectedWalletBehaviour;
  const host = window as Window & { trustwallet?: { near?: Bridge }; near?: Bridge };
  const trust = host.trustwallet?.near;
  const bridge = trust ?? host.near;
  if (!bridge || typeof bridge.signIn !== "function" || typeof bridge.signOut !== "function"
    || typeof bridge.getAccounts !== "function" || typeof bridge.signAndSendTransaction !== "function"
    || typeof bridge.signAndSendTransactions !== "function") return [];
  return [async () => ({
    id: trust ? "trustwallet" : "injected-near",
    type: "injected",
    metadata: {
      name: trust ? "Trust Wallet" : "Injected NEAR wallet", description: null,
      iconUrl: trust ? "/icons/wallets/trustwallet.png" : "/icons/ui/wallet-connect.svg",
      downloadUrl: "", deprecated: false, available: true,
    },
    init: async () => bridge,
  })];
}

async function nearSelector() {
  if (!nearApp) {
    nearApp = (async () => {
      const [{ setupWalletSelector }, { setupMyNearWallet }, { setupHereWallet }, { setupMeteorWallet }] = await Promise.all([
        import("@near-wallet-selector/core"),
        import("@near-wallet-selector/my-near-wallet"),
        import("@near-wallet-selector/here-wallet"),
        import("@near-wallet-selector/meteor-wallet"),
      ]);
      return setupWalletSelector({
        network: "mainnet",
        modules: [...injectedNearModules(), setupMyNearWallet(), setupHereWallet(), setupMeteorWallet({ iconUrl: "/icons/wallets/meteor.png" })],
      });
    })();
  }
  return nearApp;
}

export async function connectNear(connectorId?: string, pairing?: WalletPairing): Promise<NearConnection> {
  const selector = await nearSelector();
  let account = selector.store.getState().accounts.find((item) => item.active);
  if (connectorId === "here-wallet") {
    const here = await selector.wallet<import("@near-wallet-selector/core").InjectedWallet>(connectorId);
    if (pairing) {
      const { HereStrategy } = await import("@here-wallet/core");
      const strategy = new HereStrategy();
      strategy.onRequested = async id => pairing.show(`https://my.herewallet.app/request/${encodeURIComponent(id)}`);
      const { signal } = pairing.controller;
      signal.throwIfAborted();
      // An empty contract requests HERE authentication without adding an access key.
      const options = { contractId: "", strategy, signal };
      await here.signIn(options);
      signal.throwIfAborted();
    } else await here.signIn({ contractId: "intents.near" });
    const state = selector.store.getState();
    account = state.selectedWalletId === connectorId ? state.accounts.find(item => item.active) : undefined;
  } else if (!account) {
    const { setupModal } = await import("@near-wallet-selector/modal-ui");
    const modal = setupModal(selector, { contractId: "intents.near" });
    account = await new Promise((resolve, reject) => {
      let unsubscribe = () => {};
      let unsubscribeHide = () => {};
      let finished = false;
      const cleanup = () => { finished = true; window.clearTimeout(timeout); unsubscribe(); unsubscribeHide(); };
      const timeout = window.setTimeout(() => { cleanup(); reject(new Error("NEAR wallet connection timed out")); }, 120_000);
      const hide = modal.on("onHide", event => {
        if (event.hideReason === "user-triggered") { cleanup(); reject(new Error("NEAR wallet connection was cancelled")); }
      });
      unsubscribeHide = () => hide.remove();
      const subscription = selector.store.observable.subscribe(state => {
        const active = state.accounts.find(item => item.active);
        if (!active) return;
        cleanup(); resolve(active);
      });
      unsubscribe = () => subscription.unsubscribe();
      if (finished) { unsubscribe(); unsubscribeHide(); }
      else modal.show();
    });
  }
  if (!account) throw new Error("NEAR wallet did not return an active account");
  return { family: "near", address: account.accountId, selector };
}

export async function connectForNetwork(network: string, connectorId?: string, pairing?: WalletPairing): Promise<ConnectedWallet> {
  const family = walletFamily(network);
  if (family === "tron") {
    const provider = await connectTronProvider();
    const web = await ensureTronMainnet(provider);
    return { family: "tron", address: web.defaultAddress.base58, chainId: TRON_CHAIN_ID, provider };
  }
  if (family === "near") return connectNear(connectorId, pairing);
  if (family === "everscale") return connectEverscale();
  if (family === "evm") return connectEvm(network, connectorId, pairing);
  if (isExtraNetwork(network)) return connectExtraWallet(network, connectorId, pairing);
  throw new Error(`Wallet execution is not available for ${network}`);
}

function asEvm(wallet: ConnectedWallet): EvmConnection {
  if (wallet.family !== "evm") throw new Error("This action requires an EVM wallet");
  return wallet;
}

function asNear(wallet: ConnectedWallet): NearConnection {
  if (wallet.family !== "near") throw new Error("This action requires a NEAR wallet");
  return wallet;
}

async function ensureEvmChain(wallet: EvmConnection): Promise<void> {
  const { getChainId } = await import("@wagmi/core");
  const config = wallet.config as Parameters<typeof getChainId>[0];
  if (getChainId(config) !== wallet.chainId) {
    await switchEvmChain(wallet.config, wallet.chainId);
  }
}

function isNativeToken(token?: string): boolean {
  if (!token) return true;
  return /^0x0{40}$/i.test(token) || /^0x[e]{40}$/i.test(token);
}

export async function hasExecutionFunds(execution: RouteExecution, wallet: ConnectedWallet): Promise<boolean> {
  await assertExecutionWallet(execution, wallet);
  const action = execution.action;
  if (isExtraWallet(wallet)) {
    if (action.kind !== "near_deposit") throw new Error("This action is not available for the selected wallet");
    return hasExtraExecutionFunds(action, wallet, requiredAtomic(action));
  }
  if (wallet.family === "tron") {
    const web = await ensureTronMainnet(wallet.provider);
    const token = sourceToken(action);
    const balance = isNativeToken(token)
      ? await web.trx.getBalance(wallet.address)
      : await (await web.contract(erc20Abi, tronAddress(web, token!))).balanceOf(wallet.address).call();
    return BigInt(balance.toString()) >= requiredAtomic(action);
  }
  if (action.kind === "near_deposit" && action.network === "near") {
    const amount = requiredAtomic(action);
    const balance = await nearBalance(asNear(wallet), wrapsNativeNear(action) ? undefined : action.token_contract);
    return balance >= amount;
  }
  const evm = asEvm(wallet);
  await ensureEvmChain(evm);
  const { getBalance, readContract } = await import("@wagmi/core");
  const required = requiredAtomic(action);
  const token = sourceToken(action);
  if (isNativeToken(token)) {
    const balance = await getBalance(evm.config as Parameters<typeof getBalance>[0], { address: evm.address, chainId: evm.chainId });
    const transactionValue = action.kind === "symbiosis_transaction" ? BigInt(String(action.transaction.value ?? "0")) : required;
    return balance.value >= (transactionValue > required ? transactionValue : required);
  }
  const balance = await readContract(evm.config as Parameters<typeof readContract>[0], {
    address: token as Address,
    abi: erc20Abi,
    functionName: "balanceOf",
    args: [evm.address],
    chainId: evm.chainId,
  });
  return balance >= required;
}

/**
 * Common token decimals by ticker. Used by readWalletBalance when no on-chain
 * lookup is performed. 18 is the EVM/ERC-20 default.
 */
export const COMMON_TOKEN_DECIMALS: Record<string, number> = {
  ETH: 18, BNB: 18, MATIC: 18, AVAX: 18, ARB: 18, OP: 18, CRO: 18,
  USDT: 6, USDC: 6, DAI: 18, FDUSD: 18, BUSD: 18, TUSD: 18, USDС: 6,
  WBTC: 8, BTC: 8, CBBTC: 8, WBETH: 18, STETH: 18,
  LINK: 18, UNI: 18, AAVE: 18, CRV: 18, "1INCH": 18, GNK: 18,
  SOL: 9, TRX: 6, NEAR: 24, TON: 9, SUI: 9, APT: 8, XRP: 6,
  EVER: 9, VENOM: 9,
  RLUSD: 6, USDE: 18, USD1: 18, GUSD: 2, CSPR: 9,
};

/**
 * Read the wallet balance for a given token on a given network.
 * Returns the balance as a decimal string (e.g. "1.5"), or null on any error.
 * Pass token as a contract address for ERC-20/TRC-20, or null/undefined for the native coin.
 */
export async function readWalletBalance(
  wallet: ConnectedWallet,
  network: string,
  token: string | null | undefined,
  decimals: number,
): Promise<string | null> {
  try {
    if (wallet.family === "tron") {
      const web = await ensureTronMainnet(wallet.provider);
      const raw = !token || isNativeToken(token)
        ? await web.trx.getBalance(wallet.address)
        : await (await web.contract(erc20Abi, tronAddress(web, token))).balanceOf(wallet.address).call();
      return atomicToDecimal(BigInt(raw.toString()).toString(), decimals);
    }
    if (wallet.family === "near") {
      const bal = await nearBalance(asNear(wallet), token && !isNativeToken(token) ? token : undefined);
      return atomicToDecimal(bal.toString(), decimals);
    }
    if (isExtraWallet(wallet)) return null;
    const evm = asEvm(wallet);
    await ensureEvmChain(evm);
    const { getBalance, readContract } = await import("@wagmi/core");
    if (!token || isNativeToken(token)) {
      const bal = await getBalance(evm.config as Parameters<typeof getBalance>[0], { address: evm.address, chainId: evm.chainId });
      return atomicToDecimal(bal.value.toString(), decimals);
    }
    const bal = await readContract(evm.config as Parameters<typeof readContract>[0], {
      address: token as Address,
      abi: erc20Abi,
      functionName: "balanceOf",
      args: [evm.address],
      chainId: evm.chainId,
    });
    return atomicToDecimal((bal as bigint).toString(), decimals);
  } catch {
    return null;
  }
}

export async function executeWalletAction(execution: RouteExecution, wallet: ConnectedWallet): Promise<
  | { reference: string; kind: "transaction_hash" | "order_uid" }
  | { kind: "approval_confirmed" }
> {
  return (await prepareWalletAction(execution, wallet)).submit();
}

export async function prepareWalletAction(execution: RouteExecution, wallet: ConnectedWallet): Promise<PreparedWalletAction> {
  await assertExecutionWallet(execution, wallet);
  const action = execution.action;
  if (wallet.family === "evm") await ensureEvmChain(asEvm(wallet));
  if (action.kind === "cow_order") {
    const evm = asEvm(wallet);
    if (evm.chainId !== action.chain_id) throw new Error("Connected wallet is on the wrong CoW network");
    const quote = cowQuote(action);
    const order = cowOrder(quote, action, execution);
    const expectedOutput = action.expected_output || atomicToDecimal(order.buyAmount.toString(), action.buy_token_decimals ?? 18);
    return {
      expectedOutput,
      expectedFee: execution.expected_fee,
      expiresAt: new Date(order.validTo * 1000).toISOString(),
      submit: async () => {
        const { readContract, signTypedData, waitForTransactionReceipt, writeContract } = await import("@wagmi/core");
        await assertReadyToSign(execution, wallet);
        const amount = order.sellAmount;
        if (!isNativeToken(action.sell_token)) {
          const allowance = await readContract(evm.config as Parameters<typeof readContract>[0], {
            address: action.sell_token as Address,
            abi: erc20Abi,
            functionName: "allowance",
            args: [evm.address, COW_VAULT_RELAYER],
            chainId: evm.chainId,
          });
          if (allowance < amount) {
            const approvalHash = await writeContract(evm.config as Parameters<typeof writeContract>[0], {
              address: action.sell_token as Address,
              abi: erc20Abi,
              functionName: "approve",
              args: [COW_VAULT_RELAYER, amount],
              chainId: evm.chainId,
            });
            const receipt = await waitForTransactionReceipt(evm.config as Parameters<typeof waitForTransactionReceipt>[0], { hash: approvalHash, chainId: evm.chainId });
            if (receipt.status !== "success") throw new Error("Token approval failed");
            return { kind: "approval_confirmed" as const };
          }
        }
        await assertReadyToSign(execution, wallet);
        const signature = await signTypedData(evm.config as Parameters<typeof signTypedData>[0], {
          account: evm.address,
          domain: { name: "Gnosis Protocol", version: "v2", chainId: action.chain_id, verifyingContract: COW_SETTLEMENT },
          types: COW_ORDER_TYPES,
          primaryType: "Order",
          message: order,
        });
        const response = await fetch(`${action.api_url.replace(/\/$/, "")}/orders`, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          // CoW's order book expects decimal strings; the EIP-712 message needs
          // bigints, so convert only at the HTTP boundary.
          body: JSON.stringify(
            { ...order, ...cowQuoteId(quote), signingScheme: "eip712", signature, from: execution.source_address },
            (_key, value) => (typeof value === "bigint" ? value.toString() : value),
          ),
        });
        if (!response.ok) {
          const detail = await response.text().catch(() => "");
          throw new Error(`CoW order submission failed (${response.status})${detail ? `: ${detail.slice(0, 300)}` : ""}`);
        }
        const orderUid = await response.json() as unknown;
        if (typeof orderUid !== "string" || !/^0x[0-9a-f]{112}$/i.test(orderUid)) throw new Error("CoW did not return an order UID");
        return { reference: orderUid, kind: "order_uid" as const };
      },
    };
  }
  return { submit: async () => {
    await assertReadyToSign(execution, wallet);
    return submitNonCowAction(execution, wallet);
  } };
}

async function submitNonCowAction(execution: RouteExecution, wallet: ConnectedWallet): Promise<
  | { reference: string; kind: "transaction_hash" | "order_uid" }
  | { kind: "approval_confirmed" }
> {
  const action = execution.action;
  if (action.kind === "near_deposit") {
    if (wallet.family === "tron") return executeTronDeposit(action, wallet);
    if (action.network === "near") return executeNearDeposit(action, asNear(wallet), execution.id);
    if (isExtraWallet(wallet)) return { reference: await executeExtraDeposit(action, wallet, requiredAtomic(action)), kind: "transaction_hash" as const };
    return executeEvmDeposit(action, asEvm(wallet));
  }
  if (action.kind === "symbiosis_transaction") {
    if (wallet.family === "tron") return executeTronSymbiosis(action, wallet);
    return executeSymbiosis(action, asEvm(wallet));
  }
  throw new Error("Unsupported wallet action");
}

async function executeEvmDeposit(action: Extract<RouteExecutionAction, { kind: "near_deposit" }>, wallet: EvmConnection) {
  const { sendTransaction, writeContract } = await import("@wagmi/core");
  const amount = requiredAtomic(action);
  const reference = action.token_contract && !isNativeToken(action.token_contract)
    ? await writeContract(wallet.config as Parameters<typeof writeContract>[0], {
        address: action.token_contract as Address,
        abi: erc20Abi,
        functionName: "transfer",
        args: [action.deposit_address as Address, amount],
        chainId: wallet.chainId,
      })
    : await sendTransaction(wallet.config as Parameters<typeof sendTransaction>[0], {
        to: action.deposit_address as Address,
        value: amount,
        chainId: wallet.chainId,
      });
  return { reference, kind: "transaction_hash" as const };
}

function wrapsNativeNear(action: Extract<RouteExecutionAction, { kind: "near_deposit" }>): boolean {
  return action.network === "near" && action.asset.toUpperCase() === "NEAR@NEAR"
    && action.asset_id === "nep141:wrap.near" && action.token_contract === "wrap.near";
}

async function executeNearDeposit(action: Extract<RouteExecutionAction, { kind: "near_deposit" }>, wallet: NearConnection, executionId: string) {
  const selected = await wallet.selector.wallet();
  const { actionCreators } = await import("@near-js/transactions");
  const amount = requiredAtomic(action).toString();
  const callback = new URL(window.location.href);
  callback.searchParams.set("pay3flow_execution", executionId);
  const outcome = action.token_contract
    ? await selected.signAndSendTransaction({
        receiverId: action.token_contract,
        callbackUrl: callback.toString(),
        actions: [
          ...(wrapsNativeNear(action) ? [actionCreators.functionCall("near_deposit", new TextEncoder().encode("{}"), 30_000_000_000_000n, BigInt(amount))] : []),
          actionCreators.functionCall("ft_transfer", new TextEncoder().encode(JSON.stringify({ receiver_id: action.deposit_address, amount, memo: action.deposit_memo })), 30_000_000_000_000n, 1n),
        ],
      })
    : await selected.signAndSendTransaction({
        receiverId: action.deposit_address,
        callbackUrl: callback.toString(),
        actions: [actionCreators.transfer(BigInt(amount))],
      });
  const reference = outcome?.transaction?.hash ?? outcome?.transaction_outcome?.id;
  if (!reference) throw new Error("NEAR wallet did not return a transaction hash");
  return { reference, kind: "transaction_hash" as const };
}

async function executeSymbiosis(action: Extract<RouteExecutionAction, { kind: "symbiosis_transaction" }>, wallet: EvmConnection) {
  const { readContract, sendTransaction, waitForTransactionReceipt, writeContract } = await import("@wagmi/core");
  if (wallet.chainId !== action.chain_id) throw new Error("Connected wallet is on the wrong Symbiosis network");
  const required = BigInt(action.input_amount);
  if (action.approval_spender && !isNativeToken(action.source_token)) {
    const allowance = await readContract(wallet.config as Parameters<typeof readContract>[0], {
      address: action.source_token as Address,
      abi: erc20Abi,
      functionName: "allowance",
      args: [wallet.address, action.approval_spender as Address],
      chainId: wallet.chainId,
    });
    if (allowance < required) {
      const approvalHash = await writeContract(wallet.config as Parameters<typeof writeContract>[0], {
        address: action.source_token as Address,
        abi: erc20Abi,
        functionName: "approve",
        args: [action.approval_spender as Address, required],
        chainId: wallet.chainId,
      });
      const receipt = await waitForTransactionReceipt(wallet.config as Parameters<typeof waitForTransactionReceipt>[0], { hash: approvalHash, chainId: wallet.chainId });
      if (receipt.status !== "success") throw new Error("Token approval failed");
      return { kind: "approval_confirmed" as const };
    }
  }
  const tx = action.transaction;
  const reference = await sendTransaction(wallet.config as Parameters<typeof sendTransaction>[0], {
    chainId: wallet.chainId,
    to: String(tx.to) as Address,
    data: String(tx.data) as Hex,
    value: tx.value == null ? 0n : BigInt(String(tx.value)),
  });
  return { reference, kind: "transaction_hash" as const };
}

function sourceToken(action: RouteExecutionAction): string | undefined {
  if (action.kind === "cow_order") return action.sell_token;
  if (action.kind === "symbiosis_transaction") return action.source_token;
  return action.token_contract;
}

function requiredAtomic(action: RouteExecutionAction): bigint {
  if (action.kind === "cow_order") return BigInt(action.sell_amount);
  if (action.kind === "symbiosis_transaction") return BigInt(action.input_amount);
  if (action.decimals == null) throw new Error("Provider did not supply token precision");
  return decimalToAtomic(action.amount, action.decimals);
}

async function nearBalance(wallet: NearConnection, tokenContract?: string): Promise<bigint> {
  if (tokenContract) {
    return BigInt(await nearView<string>(tokenContract, "ft_balance_of", { account_id: wallet.address }));
  }
  const account = await nearQuery({ request_type: "view_account", account_id: wallet.address });
  return BigInt(account.amount ?? "0");
}

async function nearQuery(query: Record<string, string>) {
  const response = await fetch("https://rpc.mainnet.near.org", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ jsonrpc: "2.0", id: "pay3flow-wallet", method: "query", params: { finality: "final", ...query } }),
  });
  if (!response.ok) throw new Error("Unable to read NEAR account or token storage");
  const payload = await response.json() as { error?: unknown; result?: { amount?: string; result?: number[] } };
  if (payload.error || !payload.result) throw new Error("Unable to read NEAR account or token storage");
  return payload.result;
}

async function nearView<T>(contract: string, method: string, args: Record<string, string>): Promise<T> {
  const call = await nearQuery({
    request_type: "call_function",
    account_id: contract,
    method_name: method,
    args_base64: btoa(JSON.stringify(args)),
  });
  if (!Array.isArray(call.result)) throw new Error("NEAR contract returned incomplete data");
  return JSON.parse(new TextDecoder().decode(Uint8Array.from(call.result))) as T;
}

export function sourceNetwork(execution: { from_asset: string }): string {
  return networkOf(execution.from_asset);
}

export function targetNetwork(execution: { to_asset: string }): string {
  return networkOf(execution.to_asset);
}

export async function validateRecipient(network: string, address: string): Promise<void> {
  if (network === "solana") {
    const { isSolanaAddress } = await import("./wallet-address");
    if (!isSolanaAddress(address)) throw new Error("Invalid Solana recipient address");
  } else if (walletFamily(network) === "evm") {
    const { isAddress } = await import("viem");
    if (!isAddress(address) || /^0x0{40}$/i.test(address)) throw new Error("Invalid EVM recipient address");
  } else if (network === "near") {
    if (!/^(?=.{2,64}$)[a-z0-9]+(?:[._-][a-z0-9]+)*$/.test(address)) throw new Error("Invalid NEAR recipient account");
  } else if (network === "tron") {
    const { isTronAddress } = await import("./wallet-address");
    if (!await isTronAddress(address)) throw new Error("Invalid TRON recipient address");
  } else if (network === "everscale") {
    if (!isEverscaleAddress(address)) throw new Error("Invalid Everscale recipient address");
  } else if (isExtraNetwork(network)) {
    await validateExtraRecipient(network, address);
  } else {
    throw new Error(`Recipient validation is unavailable for ${network}`);
  }
}

async function assertExecutionWallet(execution: RouteExecution, wallet: ConnectedWallet) {
  if (wallet.family === "everscale") throw new Error("Everscale swap execution is not available for this provider.");
  const network = sourceNetwork(execution);
  if (walletFamily(network) !== wallet.family || !sameWalletAddress(wallet.family, wallet.address, execution.source_address)) throw new Error("Reconnect the source wallet used for this swap");
  if (wallet.family === "evm") {
    const { getAccount } = await import("@wagmi/core");
    const account = getAccount(wallet.config as Parameters<typeof getAccount>[0]);
    if (!account.address || !sameWalletAddress("evm", account.address, wallet.address) || account.chainId !== chainIdForNetwork(network)) throw new Error("Source wallet account or network changed. Reconnect to continue.");
  } else if (wallet.family === "near") {
    const account = wallet.selector.store.getState().accounts.find(item => item.active);
    if (account?.accountId !== wallet.address) throw new Error("NEAR wallet account changed or disconnected");
  } else if (isExtraWallet(wallet)) {
    await assertExtraWalletCurrent(wallet);
  } else {
    const web = await ensureTronMainnet(wallet.provider);
    if (web.defaultAddress.base58 !== wallet.address) throw new Error("TRON wallet account changed");
  }
}

async function assertReadyToSign(execution: RouteExecution, wallet: ConnectedWallet) {
  if (execution.status !== "awaiting_signature") throw new Error("This swap has already been submitted");
  if (!Number.isFinite(Date.parse(execution.quote_expires_at)) || Date.parse(execution.quote_expires_at) <= Date.now()) throw new Error("Swap quote expired. Prepare a fresh quote.");
  if (!await hasExecutionFunds(execution, wallet)) throw new Error("Insufficient source token balance");
}

export async function executeTronTransfer(
  wallet: TronConnection,
  contractAddress: string,
  recipient: string,
  amount: bigint,
  feeLimit = 100_000_000,
): Promise<string> {
  if (!Number.isSafeInteger(feeLimit) || feeLimit <= 0) throw new Error("Invalid TRON fee limit");
  const web = await ensureTronMainnet(wallet.provider);
  const contract = await web.contract(erc20Abi, tronAddress(web, contractAddress));
  const result = await contract.transfer(tronAddress(web, recipient), amount.toString()).send({ feeLimit });
  const reference = Array.isArray(result) ? result[0] : result;
  if (!/^[a-f\d]{64}$/i.test(reference)) throw new Error("TRON wallet did not return a transaction hash");
  return reference;
}

export interface OtcTransferCall {
  family: string;
  to?: string;
  amount?: string;
  contract?: string;
  mint?: string;
  jetton?: string;
  decimals?: number;
  fee_limit?: number;
}

export async function executeOtcTransfer(call: OtcTransferCall, wallet: ConnectedWallet, callbackUrl?: string): Promise<string> {
  try {
    if (!call.amount || !/^\d+$/.test(call.amount) || !call.to) throw new Error("The transfer instructions are incomplete");
    const amount = BigInt(call.amount);
    if (amount <= 0n) throw new Error("The transfer amount must be positive");
    if (call.family === "tron") {
      if (wallet.family !== "tron") throw new Error("Select a TRON wallet for this transfer.");
      if (!call.contract) throw new Error("The TRC-20 contract is missing");
      return executeTronTransfer(wallet, call.contract, call.to, amount, call.fee_limit);
    }
    if (call.family === "solana") {
      if (wallet.family !== "solana") throw new Error("Select a Solana wallet for this transfer.");
      if (!call.mint) throw new Error("The SPL token mint is missing");
      return executeSolanaTransfer(wallet, call.mint, call.to, amount, call.decimals ?? 6);
    }
    if (call.family === "ton") {
      if (wallet.family !== "ton") throw new Error("Select a TON wallet for this transfer.");
      if (!call.jetton) throw new Error("The jetton master is missing");
      return executeTonTransfer(wallet, call.jetton, call.to, amount, call.decimals ?? 6);
    }
    if (call.family === "near") {
      if (wallet.family !== "near") throw new Error("Select a NEAR wallet for this transfer.");
      if (!call.contract) throw new Error("The NEP-141 token contract is missing");
      return executeNearTransfer(asNear(wallet), call.contract, call.to, amount, callbackUrl);
    }
    throw new Error("Unsupported wallet transfer.");
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    const network = call.family === "tron" ? "TRON" : call.family === "solana" ? "Solana" : call.family === "ton" ? "TON" : call.family === "near" ? "NEAR" : call.family.toUpperCase();
    if (/insufficient|balance|simulation failed|revert/i.test(message)) {
      throw new Error(`Недостаточно USDT в сети ${network} для отправки этой суммы`);
    }
    throw error;
  }
}

/** A NEP-141 `ft_transfer` from the payer to the deal handoff address. */
async function executeNearTransfer(
  wallet: NearConnection,
  contract: string,
  recipient: string,
  amount: bigint,
  callbackUrl?: string,
): Promise<string> {
  const selected = await wallet.selector.wallet();
  const { actionCreators } = await import("@near-js/transactions");
  const deposit = await nearView<{ total: string } | null>(contract, "storage_balance_of", { account_id: recipient });
  const actions = [];
  if (!deposit || BigInt(deposit.total) === 0n) {
    const { min } = await nearView<{ min: string }>(contract, "storage_balance_bounds", {});
    if (!/^\d+$/.test(min) || BigInt(min) <= 0n) throw new Error("NEAR contract returned an invalid storage deposit");
    const registration = new TextEncoder().encode(JSON.stringify({ account_id: recipient, registration_only: true }));
    actions.push(actionCreators.functionCall("storage_deposit", registration, 30_000_000_000_000n, BigInt(min)));
  }
  const args = new TextEncoder().encode(JSON.stringify({ receiver_id: recipient, amount: amount.toString() }));
  actions.push(actionCreators.functionCall("ft_transfer", args, 30_000_000_000_000n, 1n));
  const outcome = await selected.signAndSendTransaction({
    receiverId: contract,
    actions,
    callbackUrl,
  });
  const reference = outcome?.transaction?.hash ?? outcome?.transaction_outcome?.id;
  if (!reference) throw new Error("NEAR wallet did not return a transaction hash");
  return reference;
}

async function executeTronDeposit(action: Extract<RouteExecutionAction, { kind: "near_deposit" }>, wallet: TronConnection) {
  const web = await ensureTronMainnet(wallet.provider);
  const amount = requiredAtomic(action).toString();
  const recipient = tronAddress(web, action.deposit_address);
  if (action.deposit_memo) throw new Error("TRON deposit memos are not supported");
  let reference: string;
  if (isNativeToken(action.token_contract)) {
    // TronWeb converts SUN to a JavaScript number internally.
    if (BigInt(amount) > BigInt(Number.MAX_SAFE_INTEGER)) throw new Error("TRX amount exceeds the wallet's exact transfer limit");
    reference = await broadcastTron(web, await web.transactionBuilder.sendTrx(recipient, amount, wallet.address));
  } else {
    reference = await executeTronTransfer(wallet, action.token_contract!, recipient, BigInt(amount));
  }
  if (!/^[a-f\d]{64}$/i.test(reference)) throw new Error("TRON wallet did not return a transaction hash");
  return { reference, kind: "transaction_hash" as const };
}

async function executeTronSymbiosis(action: Extract<RouteExecutionAction, { kind: "symbiosis_transaction" }>, wallet: TronConnection) {
  if (action.chain_id !== TRON_CHAIN_ID) throw new Error("Symbiosis transaction is on the wrong TRON network");
  const web = await ensureTronMainnet(wallet.provider);
  if (!isNativeToken(action.source_token)) {
    if (!action.approval_spender) throw new Error("Symbiosis did not supply an approval spender");
    const contract = await web.contract(erc20Abi, tronAddress(web, action.source_token));
    const spender = tronAddress(web, action.approval_spender);
    const allowance = await contract.allowance(wallet.address, spender).call();
    if (BigInt(allowance.toString()) < BigInt(action.input_amount)) {
      await contract.approve(spender, action.input_amount).send({ feeLimit: 100_000_000, shouldPollResponse: true, keepTxID: true });
      const confirmed = await contract.allowance(wallet.address, spender).call();
      if (BigInt(confirmed.toString()) < BigInt(action.input_amount)) throw new Error("TRON token approval failed");
      return { kind: "approval_confirmed" as const };
    }
  }
  const tx = action.transaction;
  const from = tronAddress(web, String(tx.from));
  if (from !== wallet.address) throw new Error("Symbiosis TRON sender does not match the connected wallet");
  const data = String(tx.data).replace(/^0x/, "");
  const selector = typeof tx.functionSelector === "string" ? tx.functionSelector : "";
  const feeLimit = Number(tx.feeLimit);
  if (!selector || !/^[a-f\d]+$/i.test(data) || !Number.isSafeInteger(feeLimit) || feeLimit <= 0) throw new Error("Invalid Symbiosis TRON transaction");
  // Symbiosis supplies ABI argument bytes alongside the function selector.
  // Pass those bytes unchanged; do not decode/re-encode provider calldata.
  const built = await web.transactionBuilder.triggerSmartContract(tronAddress(web, String(tx.to)), selector, {
    feeLimit, callValue: String(tx.value ?? "0"), rawParameter: data,
  }, [], from);
  if (!built.result.result) throw new Error("Unable to build Symbiosis TRON transaction");
  return { reference: await broadcastTron(web, built.transaction), kind: "transaction_hash" as const };
}

/** Restore only sessions authorized in a previous visit, without wallet prompts. */
export async function restoreWallet(family: WalletFamily): Promise<ConnectedWallet | null> {
  if (family === "everscale") return restoreEverscale();
  if (isExtraFamily(family)) return restoreExtraWallet(family);
  if (family === "near") {
    const selector = await nearSelector();
    const account = selector.store.getState().accounts.find(item => item.active);
    return account ? { family, address: account.accountId, selector } : null;
  }
  if (family === "tron") {
    const provider = await tronProvider();
    const web = provider.tronWeb;
    if (!web || !web.ready || !web.defaultAddress.base58) return null;
    return { family, address: web.defaultAddress.base58, chainId: TRON_CHAIN_ID, provider };
  }
  const useAppKit = usesAppKitEvm();
  const { config } = useAppKit ? await appKit() : await injectedApp();
  const { reconnect, getAccount } = await import("@wagmi/core");
  const wagmi = config as Parameters<typeof reconnect>[0];
  const preferred = preferredEvmConnector();
  const connectors = !useAppKit && preferred ? wagmi.connectors.filter(item => item.id === preferred) : undefined;
  if (connectors?.length === 0) return null;
  await reconnect(wagmi, { connectors });
  const account = getAccount(wagmi);
  return account.isConnected && account.address && account.chainId
    ? { family, address: account.address, chainId: account.chainId, config, walletConnect: account.connector?.type === "walletConnect" }
    : null;
}

export async function observeWallet(wallet: ConnectedWallet, changed: (value: ConnectedWallet | null) => void): Promise<() => void> {
  if (wallet.family === "everscale") return observeEverscale(wallet, changed);
  if (isExtraWallet(wallet)) return observeExtraWallet(wallet, changed);
  if (wallet.family === "near") {
    const subscription = wallet.selector.store.observable.subscribe(state => {
      const account = state.accounts.find(item => item.active);
      changed(account ? { ...wallet, address: account.accountId } : null);
    });
    return () => subscription.unsubscribe();
  }
  if (wallet.family === "evm") {
    const { watchAccount } = await import("@wagmi/core");
    return watchAccount(wallet.config as Parameters<typeof watchAccount>[0], { onChange: account => {
      changed(account.isConnected && account.address && account.chainId ? { ...wallet, address: account.address, chainId: account.chainId, walletConnect: account.connector?.type === "walletConnect" } : null);
    } });
  }
  let misses = 0;
  const update = () => {
    const web = wallet.provider.tronWeb;
    const address = web ? web.defaultAddress?.base58 : undefined;
    // Wallets such as Trust Wallet report the account a moment after approving
    // and may keep `ready` false, so only drop the connection after two
    // consecutive probes report no account. Network safety is enforced by
    // `ensureTronMainnet` before every balance read and signature.
    if (address) {
      misses = 0;
      changed({ ...wallet, address });
      return;
    }
    misses += 1;
    if (misses >= 2) changed(null);
  };
  const events = ["accountsChanged", "chainChanged", "connect", "disconnect"];
  for (const event of events) wallet.provider.on?.(event, update);
  const legacy = (event: MessageEvent) => {
    if (event.source === window && ["setAccount", "setNode", "disconnect", "connect"].includes(event.data?.message?.action)) update();
  };
  window.addEventListener("message", legacy);
  // Legacy wallets do not emit lock events; inspect their authorized state too.
  const timer = window.setInterval(update, 2_000);
  return () => {
    for (const event of events) wallet.provider.removeListener?.(event, update);
    window.removeEventListener("message", legacy);
    window.clearInterval(timer);
  };
}

export async function disconnectWallet(wallet: ConnectedWallet): Promise<void> {
  if (wallet.family === "everscale") await wallet.provider.request({ method: "disconnect" });
  if (wallet.family === "near") await (await wallet.selector.wallet()).signOut();
  if (isExtraWallet(wallet)) await disconnectExtraWallet(wallet);
  if (wallet.family === "evm") {
    const { disconnect } = await import("@wagmi/core");
    await disconnect(wallet.config as Parameters<typeof disconnect>[0]);
  }
  // TronLink has no portable permission-revocation API; disconnect locally.
}
