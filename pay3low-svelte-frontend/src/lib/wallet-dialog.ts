import type { WalletConnector } from "$lib/wallet-connector-choice";
import { get, writable } from "svelte/store";
import type { Session } from "$lib/otc/service";
import type { ConnectedWallet } from "$lib/wallet-execution";

// Scanned addresses are payout preferences only. They never enter the signing wallet store.
export const qrAddresses = writable<Record<string, string>>({});
export type OtcWalletDialog = {
  qrNetworks?: string[];
  session: Session | null;
  guest?: boolean;
  guestDepositPending?: boolean;
  enabled: boolean;
  chains: string[];
  proofChains: string[];
  custodyChains: string[];
  bound: string[];
  busy: boolean;
  disconnectDisabled: boolean;
  error: string;
  progress: string;
  requestingQuote: boolean;
  quoteReady: boolean;
  quoteStatus: string;
  onClose: () => void;
  onConnect: (chain: string, connector?: WalletConnector) => Promise<void>;
  onVerify: (network: string, connector?: WalletConnector) => Promise<void>;
  onDisconnect: () => Promise<void>;
  onRequest: () => void;
};

export const otcWalletDialog = writable<OtcWalletDialog | null>(null);
export const walletConnectionNetwork = writable<string | null>(null);

export function requestWalletConnection(network: string) {
  openWalletDialog("wallets");
  walletConnectionNetwork.set(network);
}
type SelectedWallet = { network: string; wallet: ConnectedWallet };
type WalletConnectionRequest = {
  networks: readonly string[];
  resolve: (selection: SelectedWallet | null) => void;
};

const connectionRequest = writable<WalletConnectionRequest | null>(null);
export const walletConnectionRequest = { subscribe: connectionRequest.subscribe };
export const walletDialogMode = writable<"wallets" | "otc" | "connect" | null>(null);
/** Active venues can supply their own wallet connector and profile dialog. */
export const venueWalletMenu = writable<{ count: number; disabled: boolean; onOpen: () => void } | null>(null);

export function openWalletDialog(mode: "wallets" | "otc") {
  if (get(connectionRequest)) closeWalletDialog();
  walletDialogMode.set(mode);
}

export function chooseWalletConnection(networks: readonly string[], signal?: AbortSignal): Promise<SelectedWallet | null> {
  if (!networks.length || signal?.aborted) return Promise.resolve(null);
  closeWalletDialog();
  return new Promise(resolve => {
    const cancel = () => { if (get(connectionRequest) === request) closeWalletDialog(); };
    const request: WalletConnectionRequest = {
      networks,
      resolve(selection) {
        signal?.removeEventListener("abort", cancel);
        resolve(selection);
      },
    };
    signal?.addEventListener("abort", cancel, { once: true });
    connectionRequest.set(request);
    walletDialogMode.set("connect");
  });
}

export function completeWalletConnection(request: WalletConnectionRequest, selection: SelectedWallet) {
  if (get(connectionRequest) !== request) return;
  connectionRequest.set(null);
  walletDialogMode.set(null);
  request.resolve(selection);
}

export function closeWalletDialog() {
  const mode = get(walletDialogMode);
  const request = get(connectionRequest);
  connectionRequest.set(null);
  walletDialogMode.set(null);
  walletConnectionNetwork.set(null);
  request?.resolve(null);
  if (mode === "otc") get(otcWalletDialog)?.onClose();
}
