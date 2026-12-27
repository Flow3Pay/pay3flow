import { env } from "$env/dynamic/public";
import type { RouteExecutionAction } from "$lib/exchange";
import { Buffer } from "buffer";
import { selectWalletConnector, walletConnectorId, type WalletPairing } from "./wallet-connector-choice";
import { canonicalTonAddress } from "./wallet-address";
import { atomicToDecimal } from "./wallet-amount";

type Hex = `0x${string}`;
type AddressLike = { toBase58(): string };

interface SolanaProvider {
  publicKey?: AddressLike | null;
  isConnected?: boolean;
  connect(options?: { onlyIfTrusted?: boolean }): Promise<{ publicKey?: AddressLike }>;
  disconnect?(): Promise<void>;
  signTransaction(transaction: unknown): Promise<{ serialize(): Uint8Array }>;
  signMessage?(message: Uint8Array, display?: string): Promise<{
    signature: Uint8Array;
    publicKey?: AddressLike;
    signedMessage?: Uint8Array;
  }>;
  on?(event: string, listener: (...args: unknown[]) => void): void;
  off?(event: string, listener: (...args: unknown[]) => void): void;
}

interface AptosAccount { address: string; publicKey?: string | Uint8Array }
interface AptosProvider {
  connect(): Promise<AptosAccount>;
  account(): Promise<AptosAccount>;
  disconnect?(): Promise<void>;
  network?(): Promise<{ chainId?: number | string; name?: string } | string>;
  signMessage?(input: {
    message: string;
    nonce: string;
    address?: boolean;
    application?: boolean;
    chainId?: boolean;
  }): Promise<{
    signature: string | { type: string; data: string };
    fullMessage: string;
    message: string;
    nonce: string;
    address?: string;
    application?: string;
    chainId?: number;
    prefix?: string;
    publicKey?: string;
  }>;
  signAndSubmitTransaction(input: {
    data: { function: string; functionArguments: [string, string, string]; typeArguments: [] };
  }): Promise<{ hash: string }>;
}

interface StandardAccount { address: string; chains?: string[] }
/** Wallet Standard wallet shape shared by Sui and Solana. */
interface StandardWallet {
  name: string;
  chains: string[];
  accounts: StandardAccount[];
  features: Record<string, unknown>;
  on?(event: "change", listener: () => void): () => void;
}
type SuiWallet = StandardWallet;
export interface ExtraWalletChoice { id: string; name: string; icon?: string }

const EXTRA_WALLET_ICONS: { match: RegExp; icon: string }[] = [
  { match: /metamask/i, icon: "/icons/wallets/metamask.png" },
  { match: /^trust(\s*wallet)?$/i, icon: "/icons/wallets/trustwallet.png" },
  { match: /^solflare$/i, icon: "/icons/wallets/solflare.svg" },
  { match: /rainbow/i, icon: "/icons/wallets/rainbow.png" },
];

function extraWalletIcon(name: string): string | undefined {
  return EXTRA_WALLET_ICONS.find(brand => brand.match.test(name.trim()))?.icon;
}

// Wallet Standard wallets announce inconsistent Trust branding ("Trust" or
// "Trust Wallet"); show one name everywhere so the icon and label match.
function walletBrandName(name: string): string {
  return /^trust(\s*wallet)?$/i.test(name.trim()) ? "Trust Wallet" : name;
}
interface SuiClient {
  getBalance(input: { owner: string; coinType: string }): Promise<{ totalBalance: string }>;
  getCoins(input: { owner: string; coinType: string; limit?: number; cursor?: string | null }): Promise<{
    data: { coinObjectId: string; balance: string }[];
    hasNextPage: boolean;
    nextCursor?: string | null;
  }>;
}
interface SuiTransaction {
  setSender(sender: string): void;
  setGasBudget(amount: number): void;
  mergeCoins(target: unknown, sources: unknown[]): unknown;
  splitCoins(coin: unknown, amounts: bigint[]): unknown[];
  object(id: string): unknown;
  transferObjects(objects: unknown[], address: string): void;
}
interface TonAccount { address: string; chain: string; publicKey?: string }
interface TonConnect {
  connected: boolean;
  account: TonAccount | null;
  connectionRestored: Promise<boolean>;
  setConnectionNetwork(network?: string): void;
  onStatusChange(callback: (wallet: { account?: TonAccount } | null) => void, onError?: (error: Error) => void): () => void;
  // TonConnect UI reports the wallets modal as `{ status: "opened" | "closed" }`
  // in current releases and as `{ open: boolean }` in older ones.
  onModalStateChange?(callback: (state: { open?: boolean; status?: string }) => void): () => void;
  connector: {
    getWallets(): Promise<{ bridgeUrl?: string }[]>;
    connect(source: { jsBridgeKey: string }): void;
    connect(sources: { bridgeUrl: string }[], options: { signal: AbortSignal }): string;
  };
  openModal(): Promise<void>;
  onSingleWalletModalStateChange(callback: (state: { status: string }) => void): () => void;
  openSingleWalletModal(wallet: string): Promise<void>;
  closeSingleWalletModal(): void;
  closeModal?(): void;
  sendTransaction(input: {
    validUntil: number;
    network: string;
    from: string;
    messages: { address: string; amount: string; payload?: string }[];
  }): Promise<{ boc: string }>;
  signData(input: {
    type: "text";
    text: string;
    network: string;
    from: string;
  }): Promise<{
    address: string;
    signature: string;
    timestamp: number;
    domain: string;
    payload: { type: "text"; text: string; network?: string; from?: string };
  }>;
  disconnect(): Promise<void>;
}

function requiredField(value: string | undefined, field: string): string {
  if (!value?.trim()) throw new Error(`Payment instructions are missing ${field}`);
  return value;
}

function requiredDecimals(value: number | undefined): number {
  if (!Number.isInteger(value) || value! < 0 || value! > 255) throw new Error("Payment instructions have invalid token precision");
  return value!;
}

function canonicalAptosAddress(address: string): string {
  const value = address.replace(/^0x/i, "");
  if (!/^[0-9a-f]{1,64}$/i.test(value)) throw new Error("Aptos wallet returned an invalid address");
  return `0x${value.padStart(64, "0").toLowerCase()}`;
}

function isAptosMainnet(network: Awaited<ReturnType<NonNullable<AptosProvider["network"]>>> | undefined): boolean {
  if (typeof network === "string") return network.toLowerCase() === "mainnet";
  return network?.chainId === 1 || network?.chainId === "1" || network?.name?.toLowerCase() === "mainnet";
}

export type ExtraWallet =
  | { family: "solana"; address: string; provider: SolanaProvider; walletConnect?: boolean }
  | { family: "sui"; address: string; wallet: SuiWallet; account: StandardAccount }
  | { family: "aptos"; address: string; provider: AptosProvider }
  | { family: "ton"; address: string; chainId: -239; ui: TonConnect };

let tonUiPromise: Promise<TonConnect> | null = null;
const suiClients = new Map<string, Promise<SuiClient>>();
const EXTRA_WALLET_KEY = "pay3flow.extra-wallet";

function record(value: unknown): Record<string, unknown> | null {
  return value !== null && typeof value === "object" ? value as Record<string, unknown> : null;
}

function rpcUrl(value: string | undefined, network: string): string {
  const url = value?.trim();
  if (!url) throw new Error(`${network} RPC URL is not configured`);
  const parsed = new URL(url);
  if (parsed.protocol !== "https:" && parsed.hostname !== "localhost" && parsed.hostname !== "127.0.0.1") {
    throw new Error(`${network} RPC URL must use HTTPS`);
  }
  return url;
}

function legacySolanaProvider(): SolanaProvider | null {
  // Trust Wallet exposes Solana under its own namespace inside the in-app
  // browser. Check it before the generic `window.solana` slot so a Trust
  // Wallet session is not mistaken for a missing wallet.
  const trust = record((window as Window & { trustwallet?: unknown }).trustwallet);
  const provider = trust?.solana ?? (window as Window & { solana?: unknown }).solana;
  const candidate = record(provider);
  if (!candidate || typeof candidate.connect !== "function" || typeof candidate.signTransaction !== "function") return null;
  return provider as SolanaProvider;
}

async function solanaStandardWallets(): Promise<StandardWallet[]> {
  const { getWallets } = await import("@wallet-standard/app");
  return (getWallets().get() as unknown as StandardWallet[]).filter(wallet =>
    wallet.chains.includes("solana:mainnet")
    && typeof record(wallet.features["standard:connect"])?.connect === "function");
}

/**
 * Some in-wallet browsers expose a Wallet Standard object on a wallet-specific
 * namespace without registering it with `@wallet-standard/app`. Trust Wallet
 * uses `window.trustwallet` for its injected providers, so include compatible
 * objects there in addition to the standard registry.
 */
function injectedStandardWallet(chain: string): StandardWallet | null {
  const trust = record((window as Window & { trustwallet?: unknown }).trustwallet);
  const candidates = [
    trust?.sui,
    trust?.wallet,
    (window as Window & { sui?: unknown }).sui,
    (window as Window & { suiWallet?: unknown }).suiWallet,
  ];
  for (const candidate of candidates) {
    const wallet = record(candidate);
    if (!wallet || !Array.isArray(wallet.chains) || !wallet.chains.includes(chain)) continue;
    if (!Array.isArray(wallet.accounts) || !record(wallet.features)) continue;
    return wallet as unknown as StandardWallet;
  }
  return null;
}

function standardWalletId(wallet: StandardWallet, index: number): string {
  return walletConnectorId(wallet.name, index);
}

export function rememberedWallet(family: "solana" | "sui" | "ton"): string | null {
  try { return localStorage.getItem(`${EXTRA_WALLET_KEY}.${family}`); }
  catch { return null; }
}

function rememberWallet(family: "solana" | "sui" | "ton", id: string): void {
  try { localStorage.setItem(`${EXTRA_WALLET_KEY}.${family}`, id); }
  catch { /* Storage is optional; a reload can ask again. */ }
}

export async function extraWalletChoices(network: string): Promise<ExtraWalletChoice[]> {
  if (network === "ton") {
    const trust = record((window as Window & { trustwallet?: unknown }).trustwallet);
    const choices = [
      { id: "tonconnect", name: "TON Connect", icon: "/icons/wallets/tonconnect.png" },
      { id: "tonkeeper", name: "Tonkeeper", icon: "/icons/wallets/tonkeeper.png" },
    ];
    if (record(trust?.tonconnect)) choices.unshift({ id: "trustwallet", name: "Trust Wallet", icon: "/icons/wallets/trustwallet.png" });
    return choices;
  }
  if (network === "solana") {
    const choices: ExtraWalletChoice[] = [];
    if (legacySolanaProvider()) choices.push({ id: "injected-solana", name: "Injected Solana wallet", icon: "/icons/ui/wallet-connect.svg" });
    const wallets = await solanaStandardWallets();
    choices.push(...wallets.map((wallet, index) => ({ id: standardWalletId(wallet, index), name: walletBrandName(wallet.name), icon: extraWalletIcon(wallet.name) })));
    if (env.PUBLIC_REOWN_PROJECT_ID?.trim()) {
      choices.push({ id: "walletconnect", name: "WalletConnect", icon: "/icons/wallets/walletconnect.svg" });
    }
    return choices;
  }
  if (network === "sui") {
    const { getWallets } = await import("@wallet-standard/app");
    const wallets = getWallets().get()
      .filter(wallet => wallet.chains.includes("sui:mainnet"))
      .map(wallet => wallet as unknown as StandardWallet);
    const injected = injectedStandardWallet("sui:mainnet");
    if (injected && !wallets.some(wallet => wallet.name === injected.name)) wallets.push(injected);
    return wallets.map((wallet, index) => ({ id: standardWalletId(wallet, index), name: walletBrandName(wallet.name), icon: extraWalletIcon(wallet.name) }));
  }
  return [];
}

function solanaAccount(accounts: StandardAccount[] | undefined, wallet: StandardWallet): StandardAccount | undefined {
  return accounts?.find(account => account.chains?.includes("solana:mainnet"))
    ?? wallet.accounts.find(account => account.chains?.includes("solana:mainnet"))
    ?? accounts?.[0]
    ?? wallet.accounts[0];
}

/**
 * Wallet Standard exposes Solana through feature methods rather than the
 * legacy `window.solana` object Phantom-style wallets inject. MetaMask Solana
 * only announces itself through Wallet Standard, so wrap it in the same
 * provider surface the SPL transfer flow already uses.
 */
function standardSolanaProvider(wallet: StandardWallet, initial: StandardAccount): SolanaProvider {
  let account = initial;
  const publicKey = () => ({ toBase58: () => account.address });
  const connect = record(wallet.features["standard:connect"])?.connect;
  const disconnect = record(wallet.features["standard:disconnect"])?.disconnect;
  const sign = record(wallet.features["solana:signTransaction"])?.signTransaction;
  const signMessage = record(wallet.features["solana:signMessage"])?.signMessage;
  return {
    get publicKey() { return publicKey(); },
    get isConnected() { return true; },
    async connect() {
      if (typeof connect === "function") {
        const result = await (connect as () => Promise<{ accounts?: StandardAccount[] }>)();
        account = solanaAccount(result.accounts, wallet) ?? account;
      }
      return { publicKey: publicKey() };
    },
    ...(typeof disconnect === "function" ? { disconnect: async () => { await (disconnect as () => Promise<void>)(); } } : {}),
    async signTransaction(transaction) {
      if (typeof sign !== "function") throw new Error("The connected Solana wallet cannot sign transactions");
      const bytes = (transaction as { serialize(options?: unknown): Uint8Array })
        .serialize({ requireAllSignatures: false, verifySignatures: false });
      const output = await (sign as (input: { account: StandardAccount; chain: string; transaction: Uint8Array }) => Promise<{ signedTransaction?: Uint8Array }[]>)({
        account, chain: "solana:mainnet", transaction: bytes,
      });
      const signed = output?.[0]?.signedTransaction;
      if (!signed?.length) throw new Error("The Solana wallet did not return a signed transaction");
      return { serialize: () => signed };
    },
    ...(typeof signMessage === "function" ? {
      async signMessage(message) {
        const output = await (signMessage as (input: {
          account: StandardAccount;
          chain: string;
          message: Uint8Array;
        }) => Promise<{ signedMessage?: Uint8Array; signature?: Uint8Array }[]> )({
          account,
          chain: "solana:mainnet",
          message,
        });
        const signed = output?.[0];
        if (!signed?.signature?.length || !signed.signedMessage?.length) {
          throw new Error("The Solana wallet did not return a signed message");
        }
        return { signature: signed.signature, signedMessage: signed.signedMessage };
      },
    } : {}),
  };
}

async function connectSolanaStandard(connectorId?: string): Promise<ExtraWallet> {
  const wallets = await solanaStandardWallets();
  if (!wallets.length) throw new Error("Install a Solana browser wallet such as Phantom or MetaMask");
  const selected = selectWalletConnector(wallets.map((wallet, index) => ({
    id: standardWalletId(wallet, index),
    name: wallet.name,
    wallet,
  })), connectorId)?.wallet;
  if (!selected) throw new Error("Choose one of the available Solana wallets");
  const wallet = selected;
  const connect = record(wallet.features["standard:connect"])?.connect;
  if (typeof connect !== "function") throw new Error("The selected Solana wallet does not support connection");
  const result = await (connect as () => Promise<{ accounts?: StandardAccount[] }>)();
  const account = solanaAccount(result.accounts, wallet);
  if (!account?.address) throw new Error("The Solana wallet did not return a mainnet account");
  rememberWallet("solana", connectorId ?? standardWalletId(wallet, wallets.indexOf(wallet)));
  return { family: "solana", address: account.address, provider: standardSolanaProvider(wallet, account) };
}


function aptosProvider(): AptosProvider {
  // Trust Wallet exposes Aptos under its own namespace in the in-app browser
  // while also mirroring it on `window.aptos` in most builds. Prefer the
  // explicit namespace so a Trust Wallet session is not missed.
  const trust = record((window as Window & { trustwallet?: unknown }).trustwallet);
  const provider = (trust?.aptos as unknown) ?? (window as Window & { aptos?: unknown }).aptos;
  const candidate = record(provider);
  if (!candidate || typeof candidate.connect !== "function" || typeof candidate.account !== "function"
    || typeof candidate.signAndSubmitTransaction !== "function") {
    throw new Error("Install an Aptos browser wallet such as Petra or Trust Wallet");
  }
  return provider as AptosProvider;
}

async function tonUi(): Promise<TonConnect> {
  const manifestUrl = env.PUBLIC_TONCONNECT_MANIFEST_URL?.trim();
  if (!manifestUrl) throw new Error("PUBLIC_TONCONNECT_MANIFEST_URL is not configured");
  if (!tonUiPromise) {
    tonUiPromise = import("@tonconnect/ui").then(({ TonConnectUI }) => {
      // Trust Wallet exposes a TON Connect JS bridge inside its in-app browser
      // as window.trustwallet.tonconnect, but it is not in the public wallet
      // registry. Add it explicitly when the bridge exists so Trust Wallet is
      // selectable alongside the registry wallets.
      const trust = record((window as Window & { trustwallet?: unknown }).trustwallet);
      const trustTon = record(trust?.tonconnect);
      const options: Record<string, unknown> = { manifestUrl };
      if (trustTon) {
        options.walletsListConfiguration = {
          includeWallets: [{
            name: "Trust Wallet",
            appName: "trustwallet",
            imageUrl: new URL("/icons/wallets/trustwallet.png", location.origin).href,
            aboutUrl: "https://trustwallet.com",
            platforms: ["chrome", "brave", "edge", "ios", "android"],
            features: [{ name: "SendTransaction", maxMessages: 4, extraCurrencySupported: false }],
            jsBridgeKey: "trustwallet",
          }],
        };
      }
      const ui = new TonConnectUI(options as ConstructorParameters<typeof TonConnectUI>[0]);
      ui.setConnectionNetwork("-239");
      return ui as unknown as TonConnect;
    }).catch(error => {
      tonUiPromise = null;
      throw error;
    });
  }
  return tonUiPromise;
}

function normalizedTonAddress(address: string): string {
  const raw = canonicalTonAddress(address);
  if (!raw) throw new Error("Invalid TON wallet address");
  return raw;
}

async function connectSui(connectorId?: string): Promise<ExtraWallet> {
  const { getWallets } = await import("@wallet-standard/app");
  const wallets = getWallets().get()
    .filter(wallet => wallet.chains.includes("sui:mainnet"))
    .map(wallet => wallet as unknown as SuiWallet);
  const injected = injectedStandardWallet("sui:mainnet");
  if (injected && !wallets.some(wallet => wallet.name === injected.name)) wallets.push(injected as unknown as SuiWallet);
  if (!wallets.length) {
    const trust = record((window as Window & { trustwallet?: unknown }).trustwallet);
    throw new Error(trust
      ? "Trust Wallet does not expose a Sui dApp provider in this browser. Open Pay3Flow in Slush or another Wallet Standard Sui wallet."
      : "Install a Sui wallet such as Slush, then retry");
  }
  const indexed = wallets.map((wallet, index) => ({ wallet, index }));
  const selected = selectWalletConnector(indexed.map(({ wallet, index }) => ({
    id: standardWalletId(wallet, index),
    name: wallet.name,
    wallet,
    index,
  })), connectorId);
  if (!selected) throw new Error("Choose one of the available Sui wallets");
  const { wallet, index } = selected;
  const connect = record(wallet.features["standard:connect"])?.connect;
  if (typeof connect !== "function") throw new Error("The selected Sui wallet does not support connection");
  const result = await (connect as () => Promise<{ accounts?: StandardAccount[] }>)();
  const account = result.accounts?.[0] ?? wallet.accounts[0];
  if (!account?.address || !/^0x[0-9a-f]{64}$/i.test(account.address)) {
    throw new Error("The Sui wallet returned an invalid mainnet address");
  }
  rememberWallet("sui", connectorId ?? standardWalletId(wallet, index));
  return { family: "sui", address: account.address, wallet, account };
}

let relayWallet: Extract<ExtraWallet, { family: "solana" }> | null = null;

async function connectSolanaRelay(pairing?: WalletPairing): Promise<ExtraWallet> {
  const projectId = env.PUBLIC_REOWN_PROJECT_ID?.trim();
  if (!projectId) throw new Error("PUBLIC_REOWN_PROJECT_ID is not configured");
  if (relayWallet) {
    rememberWallet("solana", "walletconnect");
    return relayWallet;
  }
  if (pairing) {
    const { pairSolana } = await import("./solana-pairing");
    const wallet = await pairSolana(projectId, pairing, () => { if (relayWallet === wallet) relayWallet = null; });
    rememberWallet("solana", "walletconnect");
    return relayWallet = wallet;
  }
  const [{ WalletConnectWalletAdapter }, { WalletAdapterNetwork }] = await Promise.all([
    import("@walletconnect/solana-adapter"), import("@solana/wallet-adapter-base"),
  ]);
  const adapter = new WalletConnectWalletAdapter({
    network: WalletAdapterNetwork.Mainnet,
    options: { projectId, metadata: { name: "Pay3Flow", description: "Pay3Flow", url: location.origin, icons: [new URL("/favicon.ico", location.origin).href] } },
  });
  await adapter.connect();
  const publicKey = adapter.publicKey;
  if (!publicKey) throw new Error("Solana wallet did not return an account");
  adapter.on("disconnect", () => { relayWallet = null; });
  const provider: SolanaProvider = {
    publicKey,
    connect: async () => ({ publicKey }),
    disconnect: () => adapter.disconnect(),
    signMessage: async message => ({ signature: await adapter.signMessage(message), publicKey }),
    signTransaction: transaction => adapter.signTransaction(transaction as import("@solana/web3.js").Transaction),
  };
  rememberWallet("solana", "walletconnect");
  return relayWallet = { family: "solana", walletConnect: true, address: publicKey.toBase58(), provider };
}

export async function connectExtraWallet(network: string, connectorId?: string, pairing?: WalletPairing): Promise<ExtraWallet> {
  if (network === "solana") {
    const choices = await extraWalletChoices(network);
    const remembered = rememberedWallet("solana");
    const selected = connectorId ?? (choices.length === 1
      ? choices[0].id
      : choices.find(choice => choice.id === remembered)?.id);
    if (choices.length > 1 && !selected) throw new Error("Choose one of the available Solana wallets");
    if (selected === "walletconnect") return connectSolanaRelay(pairing);
    if (selected !== "injected-solana") return connectSolanaStandard(selected ?? undefined);
    const provider = legacySolanaProvider();
    if (!provider) throw new Error("The selected Solana wallet is no longer available. Choose another wallet.");
    const result = await provider.connect();
    const address = result.publicKey?.toBase58() ?? provider.publicKey?.toBase58();
    if (!address) throw new Error("Solana wallet did not return an account");
    rememberWallet("solana", "injected-solana");
    return { family: "solana", address, provider };
  }
  if (network === "sui") {
    const choices = await extraWalletChoices(network);
    const remembered = rememberedWallet("sui");
    const selected = connectorId ?? (choices.length === 1
      ? choices[0].id
      : choices.find(choice => choice.id === remembered)?.id);
    if (choices.length > 1 && !selected) throw new Error("Choose one of the available Sui wallets");
    return connectSui(selected ?? undefined);
  }
  if (network === "aptos") {
    const provider = aptosProvider();
    const account = await provider.connect();
    const chain = await provider.network?.();
    if (!isAptosMainnet(chain)) throw new Error("Switch the Aptos wallet to mainnet and reconnect");
    return { family: "aptos", address: canonicalAptosAddress(account.address), provider };
  }
  if (network === "ton") {
    const ui = await tonUi();
    await ui.connectionRestored;
    if (ui.connected && ui.account?.chain === "-239") {
      return { family: "ton", address: normalizedTonAddress(ui.account.address), chainId: -239, ui };
    }
    const signal = pairing?.controller.signal;
    const bridges = pairing ? [...new Set((await ui.connector.getWallets()).flatMap(wallet =>
      wallet.bridgeUrl ? [wallet.bridgeUrl] : []))].map(bridgeUrl => ({ bridgeUrl })) : [];
    signal?.throwIfAborted();
    await new Promise<void>((resolve, reject) => {
      let unsubscribe = () => {};
      let unsubscribeModal = () => {};
      let opened = false;
      const single = connectorId === "tonkeeper";
      const close = () => single ? ui.closeSingleWalletModal() : ui.closeModal?.();
      const aborted = () => fail(signal?.reason);
      const cleanup = () => {
        signal?.removeEventListener("abort", aborted);
        unsubscribe();
        unsubscribeModal();
      };
      const timeout = window.setTimeout(() => {
        cleanup();
        close();
        reject(new Error("TON wallet connection timed out"));
      }, 120_000);
      const fail = (error: Error) => {
        window.clearTimeout(timeout);
        cleanup();
        reject(error);
      };
      unsubscribe = ui.onStatusChange(wallet => {
        if (!wallet?.account) return;
        window.clearTimeout(timeout);
        cleanup();
        if (wallet.account.chain !== "-239") {
          reject(new Error("Connect a TON mainnet wallet"));
          return;
        }
        resolve();
      }, fail);
      if (pairing && signal) {
        signal.addEventListener("abort", aborted, { once: true });
        try {
          if (!bridges.length) throw new Error("No TON Connect bridges available");
          pairing.show(ui.connector.connect(bridges, { signal }));
        } catch (error) { fail(error as Error); }
        return;
      }
      if (connectorId === "trustwallet") {
        // The SDK's single-wallet modal only discovers remote wallets.
        try { ui.connector.connect({ jsBridgeKey: "trustwallet" }); }
        catch (error) { fail(error as Error); }
        return;
      }
      // Closing the wallet modal without connecting must release the dialog
      // instead of leaving the page waiting behind a hidden overlay. TonConnect
      // UI exposes the state as `{ status: "opened" | "closed" }`; older
      // releases used `{ open: boolean }`. Support both so cancelling never
      // leaves the page scroll-locked for the full timeout.
      const changed = (state: { open?: boolean; status?: string }) => {
        const open = state.open ?? state.status === "opened";
        if (open) { opened = true; return; }
        if (!opened || ui.connected) return;
        window.clearTimeout(timeout);
        cleanup();
        close();
        reject(new Error("TON wallet connection was cancelled"));
      };
      unsubscribeModal = single ? ui.onSingleWalletModalStateChange(changed) : ui.onModalStateChange?.(changed) ?? (() => {});
      void (single ? ui.openSingleWalletModal("tonkeeper") : ui.openModal()).catch(fail);
    });
    const account = ui.account;
    if (!account || account.chain !== "-239") throw new Error("TON wallet did not connect to mainnet");
    rememberWallet("ton", connectorId ?? "tonconnect");
    return { family: "ton", address: normalizedTonAddress(account.address), chainId: -239, ui };
  }
  throw new Error(`Wallet execution is not available for ${network}`);
}

export async function restoreExtraWallet(family: ExtraWallet["family"]): Promise<ExtraWallet | null> {
  if (family === "solana") {
    const provider = legacySolanaProvider();
    if (rememberedWallet("solana") === "walletconnect") return relayWallet;
    if (provider && rememberedWallet("solana") === "injected-solana") {
      // Some injected providers keep `publicKey` populated while reporting
      // `isConnected` false (or never update the flag). Treat the exposed
      // account as the source of truth instead of dropping the connection.
      let address = provider.publicKey?.toBase58();
      if (!address) {
        // Phantom-style providers expose an eager reconnect that restores a
        // previously authorized account without showing a prompt.
        try {
          const result = await provider.connect({ onlyIfTrusted: true });
          address = result.publicKey?.toBase58() ?? provider.publicKey?.toBase58();
        } catch { /* Not previously authorized: ask explicitly on click. */ }
      }
      return address ? { family, address, provider } : null;
    }
    const wallets = await solanaStandardWallets();
    const remembered = rememberedWallet("solana");
    const wallet = wallets.find((candidate, index) => standardWalletId(candidate, index) === remembered);
    if (!wallet) return null;
    // Wallet Standard accounts do not always advertise `chains`; the wallet
    // itself was already filtered to Solana mainnet, so fall back to its first
    // account instead of treating a missing per-account chain as a disconnect.
    let account = solanaAccount(wallet.accounts, wallet);
    const connect = record(wallet.features["standard:connect"])?.connect;
    if (!account?.address && typeof connect === "function") {
      // Wallet Standard supports a silent reconnect for a previously approved
      // account; without it a page reload would drop the Solana session.
      try {
        const result = await (connect as (input?: { silent?: boolean }) => Promise<{ accounts?: StandardAccount[] }>)({ silent: true });
        account = solanaAccount(result.accounts, wallet) ?? account;
      } catch { /* Not previously authorized: ask explicitly on click. */ }
    }
    return account?.address ? { family, address: account.address, provider: standardSolanaProvider(wallet, account) } : null;
  }
  if (family === "sui") {
    const { getWallets } = await import("@wallet-standard/app");
    const wallets = getWallets().get().filter(wallet => wallet.chains.includes("sui:mainnet"));
    const remembered = rememberedWallet("sui");
    const index = wallets.findIndex((candidate, itemIndex) => standardWalletId(candidate as unknown as StandardWallet, itemIndex) === remembered);
    if (index < 0) return null;
    const wallet = wallets[index] as unknown as SuiWallet;
    const account = wallet.accounts.find(item => item.chains?.includes("sui:mainnet")) ?? wallet.accounts[0];
    return account?.address ? { family, address: account.address, wallet, account } : null;
  }
  if (family === "aptos") {
    const provider = aptosProvider();
    const account = await provider.account();
    const chain = await provider.network?.();
    return account.address && isAptosMainnet(chain)
      ? { family, address: canonicalAptosAddress(account.address), provider }
      : null;
  }
  const ui = await tonUi();
  await ui.connectionRestored;
  return ui.connected && ui.account?.chain === "-239"
    ? { family, address: normalizedTonAddress(ui.account.address), chainId: -239, ui }
    : null;
}

export async function observeExtraWallet(wallet: ExtraWallet, changed: (wallet: ExtraWallet | null) => void): Promise<() => void> {
  if (wallet.family === "ton") {
    return wallet.ui.onStatusChange(account => {
      changed(account?.account?.chain === "-239"
        ? { ...wallet, address: normalizedTonAddress(account.account.address) }
        : null);
    });
  }
  if (wallet.family === "sui" && wallet.wallet.on) {
    return wallet.wallet.on("change", () => {
      const account = wallet.wallet.accounts.find(value => value.address === wallet.address);
      changed(account ? { ...wallet, account } : null);
    });
  }
  let active = true;
  // Wallets can briefly report no account while their extension finishes
  // unlocking or while Wallet Standard publishes a newly connected account.
  // A single miss must not tear down a working session; drop it only after two
  // consecutive probes fail to restore the same address.
  let misses = 0;
  const update = () => {
    void restoreExtraWallet(wallet.family).then(current => {
      if (!active) return;
      if (current?.address === wallet.address) {
        misses = 0;
        changed(current);
        return;
      }
      misses += 1;
      if (misses >= 2) changed(null);
    }).catch(() => {
      if (!active) return;
      misses += 1;
      if (misses >= 2) changed(null);
    });
  };
  const timer = window.setInterval(update, 2_000);
  return () => { active = false; window.clearInterval(timer); };
}

export async function disconnectExtraWallet(wallet: ExtraWallet): Promise<void> {
  if (wallet.family === "ton") await wallet.ui.disconnect();
  else if (wallet.family === "solana") await wallet.provider.disconnect?.();
  else if (wallet.family === "aptos") await wallet.provider.disconnect?.();
  else {
    const disconnect = record(wallet.wallet.features["standard:disconnect"])?.disconnect;
    if (typeof disconnect === "function") await (disconnect as () => Promise<void>)();
  }
  if (wallet.family === "solana" || wallet.family === "sui" || wallet.family === "ton") {
    try { localStorage.removeItem(`${EXTRA_WALLET_KEY}.${wallet.family}`); }
    catch { /* Storage is optional. */ }
  }
}

async function getSuiClient(): Promise<SuiClient> {
  const url = rpcUrl(env.PUBLIC_SUI_RPC_URL, "Sui");
  let client = suiClients.get(url);
  if (!client) {
    client = import("@mysten/sui/client").then(({ SuiClient }) => new SuiClient({ url }));
    suiClients.set(url, client);
  }
  return client;
}

async function getSolanaConnection() {
  const endpoint = rpcUrl(env.PUBLIC_SOLANA_RPC_URL, "Solana");
  const { Connection } = await import("@solana/web3.js");
  return new Connection(endpoint, "confirmed");
}

async function getAptosStoreBalance(owner: string, metadata: string): Promise<bigint> {
  const base = rpcUrl(env.PUBLIC_APTOS_RPC_URL, "Aptos").replace(/\/+$/, "");
  const resourcesResponse = await fetch(`${base}/accounts/${encodeURIComponent(owner)}/resources`);
  if (!resourcesResponse.ok) throw new Error("Unable to read Aptos account resources");
  const resources = await resourcesResponse.json() as { type?: string; data?: { metadata?: string; balance?: string } }[];
  const store = resources.find(resource => resource.type?.includes("fungible_asset::FungibleStore")
    && resource.data?.metadata?.toLowerCase() === metadata.toLowerCase());
  return BigInt(store?.data?.balance ?? "0");
}

interface JettonBalance { jetton?: { address?: string }; wallet_address?: { address?: string }; balance?: string }
async function tonJettonBalance(wallet: string, master: string): Promise<{ amount: bigint; walletAddress: string }> {
  const base = rpcUrl(env.PUBLIC_TON_API_URL, "TON API").replace(/\/+$/, "");
  const response = await fetch(`${base}/v2/accounts/${encodeURIComponent(wallet)}/jettons`);
  if (!response.ok) throw new Error("Unable to read TON jetton balance");
  const result = await response.json() as { balances?: JettonBalance[] };
  const { Address } = await import("@ton/core");
  const canonicalMaster = Address.parse(master).toRawString().toLowerCase();
  const token = result.balances?.find(item => {
    if (!item.jetton?.address) return false;
    try { return Address.parse(item.jetton.address).toRawString().toLowerCase() === canonicalMaster; }
    catch { return false; }
  });
  return { amount: BigInt(token?.balance ?? "0"), walletAddress: token?.wallet_address?.address ?? "" };
}

export async function hasExtraExecutionFunds(action: Extract<RouteExecutionAction, { kind: "near_deposit" }>, wallet: ExtraWallet, required: bigint): Promise<boolean> {
  const tokenContract = requiredField(action.token_contract, "the token contract");
  if (wallet.family === "solana") {
    const [{ PublicKey }, spl, connection] = await Promise.all([
      import("@solana/web3.js"), import("@solana/spl-token"), getSolanaConnection(),
    ]);
    const mint = new PublicKey(tokenContract);
    const account = await spl.getAssociatedTokenAddress(mint, new PublicKey(wallet.address));
    try { return (await spl.getAccount(connection, account)).amount >= required; }
    catch (error) {
      if (error instanceof spl.TokenAccountNotFoundError) return false;
      throw error;
    }
  }
  if (wallet.family === "sui") {
    const client = await getSuiClient();
    const balance = await client.getBalance({ owner: wallet.address, coinType: tokenContract });
    return BigInt(balance.totalBalance) >= required;
  }
  if (wallet.family === "aptos") {
    return await getAptosStoreBalance(wallet.address, tokenContract) >= required;
  }
  const jetton = await tonJettonBalance(wallet.address, tokenContract);
  return jetton.amount >= required && Boolean(jetton.walletAddress);
}

/**
 * Token balance an address holds on a non-EVM network, read from the public RPC
 * rather than a connected provider, so an offer can be checked before signing.
 * Returns null when the network or token cannot be read.
 */
export async function readExtraTokenBalance(
  network: string,
  address: string,
  contract: string,
  decimals: number,
): Promise<string | null> {
  try {
    if (network === "solana") {
      const [{ PublicKey }, spl, connection] = await Promise.all([
        import("@solana/web3.js"), import("@solana/spl-token"), getSolanaConnection(),
      ]);
      const account = await spl.getAssociatedTokenAddress(new PublicKey(contract), new PublicKey(address));
      try {
        const { amount } = await spl.getAccount(connection, account);
        return atomicToDecimal(amount.toString(), decimals);
      } catch (error) {
        if (error instanceof spl.TokenAccountNotFoundError) return "0";
        throw error;
      }
    }
    if (network === "sui") {
      const client = await getSuiClient();
      const balance = await client.getBalance({ owner: address, coinType: contract });
      return atomicToDecimal(balance.totalBalance, decimals);
    }
    if (network === "aptos") {
      return atomicToDecimal((await getAptosStoreBalance(address, contract)).toString(), decimals);
    }
    if (network === "ton") {
      return atomicToDecimal((await tonJettonBalance(address, contract)).amount.toString(), decimals);
    }
    return null;
  } catch {
    return null;
  }
}

function memoCell(text: string, beginCell: (typeof import("@ton/core"))["beginCell"]) {
  return beginCell().storeUint(0, 32).storeStringTail(text).endCell();
}

export async function executeSolanaTransfer(
  wallet: Extract<ExtraWallet, { family: "solana" }>,
  token: string,
  recipient: string,
  amount: bigint,
  decimals: number,
  memo?: string,
) {
  if (memo && memo.length > 566) throw new Error("Solana deposit memo is too long");
  const [{ PublicKey, Transaction, TransactionInstruction }, spl, connection] = await Promise.all([
    import("@solana/web3.js"), import("@solana/spl-token"), getSolanaConnection(),
  ]);
  const owner = new PublicKey(wallet.address);
  const mint = new PublicKey(token);
  const destination = new PublicKey(recipient);
  const sourceAta = await spl.getAssociatedTokenAddress(mint, owner);
  const destinationAta = await spl.getAssociatedTokenAddress(mint, destination, true);
  try {
    const sourceAccount = await spl.getAccount(connection, sourceAta);
    if (sourceAccount.amount < amount) throw new Error("Недостаточно USDT в сети Solana для отправки этой суммы");
  } catch (error) {
    if (error instanceof spl.TokenAccountNotFoundError) throw new Error("Недостаточно USDT в сети Solana для отправки этой суммы");
    throw error;
  }
  const transaction = new Transaction();
  transaction.add(spl.createAssociatedTokenAccountIdempotentInstruction(owner, destinationAta, destination, mint));
  transaction.add(spl.createTransferCheckedInstruction(sourceAta, mint, destinationAta, owner, amount, requiredDecimals(decimals)));
  if (memo) {
    transaction.add(new TransactionInstruction({
      keys: [],
      programId: new PublicKey("MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr"),
      data: Buffer.from(memo, "utf8"),
    }));
  }
  const latest = await connection.getLatestBlockhash("confirmed");
  transaction.feePayer = owner;
  transaction.recentBlockhash = latest.blockhash;
  const signed = await wallet.provider.signTransaction(transaction);
  const reference = await connection.sendRawTransaction(signed.serialize(), { preflightCommitment: "confirmed" });
  await connection.confirmTransaction({ signature: reference, ...latest }, "confirmed");
  return reference;
}

async function executeSolana(action: Extract<RouteExecutionAction, { kind: "near_deposit" }>, wallet: Extract<ExtraWallet, { family: "solana" }>, amount: bigint) {
  return executeSolanaTransfer(
    wallet,
    requiredField(action.token_contract, "the token contract"),
    requiredField(action.deposit_address, "the deposit address"),
    amount,
    requiredDecimals(action.decimals),
    action.deposit_memo,
  );
}

async function executeSui(action: Extract<RouteExecutionAction, { kind: "near_deposit" }>, wallet: Extract<ExtraWallet, { family: "sui" }>, amount: bigint) {
  if (action.deposit_memo) throw new Error("Sui deposits do not support a payment memo");
  const { Transaction } = await import("@mysten/sui/transactions");
  const client = await getSuiClient();
  const coinType = requiredField(action.token_contract, "the token type");
  let remaining = amount;
  const selected: { coinObjectId: string; balance: bigint }[] = [];
  let cursor: string | null | undefined;
  let pageHasNext = true;
  while (remaining > 0n && pageHasNext) {
    const page = await client.getCoins({ owner: wallet.address, coinType, limit: 50, cursor });
    for (const coin of page.data) {
      selected.push({ coinObjectId: coin.coinObjectId, balance: BigInt(coin.balance) });
      remaining -= BigInt(coin.balance);
      if (remaining <= 0n) break;
    }
    pageHasNext = page.hasNextPage && Boolean(page.nextCursor);
    cursor = page.nextCursor;
  }
  if (remaining > 0n || selected.length === 0) throw new Error("Insufficient Sui token balance");
  const transaction = new Transaction() as unknown as SuiTransaction;
  transaction.setSender(wallet.address);
  transaction.setGasBudget(20_000_000);
  const coins = selected.map(coin => transaction.object(coin.coinObjectId));
  if (coins.length > 1) transaction.mergeCoins(coins[0], coins.slice(1));
  const [payment] = transaction.splitCoins(coins[0], [amount]);
  transaction.transferObjects([payment], action.deposit_address);
  const features = record(wallet.wallet.features);
  const feature = record(features?.["sui:signAndExecuteTransaction"])
    ?? record(features?.["sui:signAndExecuteTransactionBlock"]);
  const method = feature?.signAndExecuteTransaction ?? feature?.signAndExecuteTransactionBlock;
  if (typeof method !== "function") throw new Error("The connected Sui wallet cannot submit transactions");
  const response = await (method as (input: Record<string, unknown>) => Promise<{ digest?: string }>)({
    account: wallet.account,
    chain: "sui:mainnet",
    transaction,
    transactionBlock: transaction,
    options: { showEffects: true },
  });
  if (!response.digest) throw new Error("Sui wallet did not return a transaction digest");
  return response.digest;
}

async function executeAptos(action: Extract<RouteExecutionAction, { kind: "near_deposit" }>, wallet: Extract<ExtraWallet, { family: "aptos" }>, amount: bigint) {
  if (action.deposit_memo) throw new Error("Aptos fungible-asset deposits do not support a payment memo");
  const result = await wallet.provider.signAndSubmitTransaction({
    data: {
      function: "0x1::primary_fungible_store::transfer",
      functionArguments: [requiredField(action.token_contract, "the fungible asset"), requiredField(action.deposit_address, "the deposit address"), amount.toString()],
      typeArguments: [],
    },
  });
  if (!/^0x[0-9a-f]{64}$/i.test(result.hash)) throw new Error("Aptos wallet returned an invalid transaction hash");
  return result.hash;
}

export async function executeTonTransfer(
  wallet: Extract<ExtraWallet, { family: "ton" }>,
  token: string,
  recipient: string,
  amount: bigint,
  _decimals: number,
  memo?: string,
) {
  const jetton = await tonJettonBalance(wallet.address, token);
  if (!jetton.walletAddress) throw new Error("TON jetton wallet is not available for this token");
  if (jetton.amount < amount) throw new Error("Недостаточно USDT в сети TON для отправки этой суммы");
  const { Address, Cell, beginCell } = await import("@ton/core");
  // TON Connect rejects a message whose address is not a valid TON address string.
  let jettonWallet: string;
  try { jettonWallet = Address.parse(jetton.walletAddress).toString({ bounceable: true, urlSafe: true }); }
  catch { throw new Error("TON API returned an invalid jetton wallet address"); }
  const user = Address.parse(wallet.address);
  const body = beginCell()
    .storeUint(0x0f8a7ea5, 32)
    .storeUint(0, 64)
    .storeCoins(amount)
    .storeAddress(Address.parse(recipient))
    .storeAddress(user)
    .storeBit(0)
    .storeCoins(memo ? 1n : 0n)
    .storeBit(memo ? 1 : 0);
  if (memo) body.storeRef(memoCell(memo, beginCell));
  const payload = body.endCell().toBoc().toString("base64");
  const response = await wallet.ui.sendTransaction({
    validUntil: Math.floor(Date.now() / 1000) + 300,
    network: "-239",
    from: user.toString({ bounceable: false, urlSafe: true }),
    messages: [{ address: jettonWallet, amount: "100000000", payload }],
  });
  const cell = Cell.fromBoc(Buffer.from(response.boc, "base64"))[0];
  if (!cell) throw new Error("TON wallet returned an invalid transaction payload");
  return cell.hash().toString("hex");
}

async function executeTon(action: Extract<RouteExecutionAction, { kind: "near_deposit" }>, wallet: Extract<ExtraWallet, { family: "ton" }>, amount: bigint) {
  return executeTonTransfer(
    wallet,
    requiredField(action.token_contract, "the jetton master"),
    requiredField(action.deposit_address, "the deposit address"),
    amount,
    requiredDecimals(action.decimals),
    action.deposit_memo,
  );
}

export async function executeExtraDeposit(action: Extract<RouteExecutionAction, { kind: "near_deposit" }>, wallet: ExtraWallet, amount: bigint): Promise<string> {
  if (wallet.family === "solana") return executeSolana(action, wallet, amount);
  if (wallet.family === "sui") return executeSui(action, wallet, amount);
  if (wallet.family === "aptos") return executeAptos(action, wallet, amount);
  return executeTon(action, wallet, amount);
}

export async function assertExtraWalletCurrent(wallet: ExtraWallet): Promise<void> {
  const current = await restoreExtraWallet(wallet.family);
  if (!current || current.address.toLowerCase() !== wallet.address.toLowerCase()) {
    throw new Error(`${wallet.family} wallet account changed or disconnected`);
  }
  if (wallet.family === "aptos") {
    const chain = await wallet.provider.network?.();
    if (!isAptosMainnet(chain)) throw new Error("Aptos wallet is not on mainnet");
  }
}

export function isExtraNetwork(network: string): network is ExtraWallet["family"] {
  return network === "solana" || network === "sui" || network === "aptos" || network === "ton";
}

export async function validateExtraRecipient(network: string, address: string): Promise<void> {
  if (network === "solana") {
    const { isSolanaAddress } = await import("./wallet-address");
    if (!isSolanaAddress(address)) throw new Error("Invalid Solana recipient address");
  } else if (network === "sui") {
    if (!/^0x[0-9a-f]{64}$/i.test(address)) throw new Error("Invalid Sui recipient address");
  } else if (network === "aptos") {
    try { canonicalAptosAddress(address); }
    catch { throw new Error("Invalid Aptos recipient address"); }
  } else if (network === "ton") {
    try {
      const { Address } = await import("@ton/core");
      Address.parse(address);
    } catch {
      throw new Error("Invalid TON recipient address");
    }
  } else {
    throw new Error(`Recipient validation is unavailable for ${network}`);
  }
}
