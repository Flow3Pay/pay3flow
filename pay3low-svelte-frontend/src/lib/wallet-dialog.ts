import { get, writable } from "svelte/store";
import type { Session } from "$lib/otc/service";

export type WalletChain = "ethereum" | "everscale";
export type OtcWalletDialog = {
  session: Session | null;
  enabled: boolean;
  chains: WalletChain[];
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
  onConnect: (chain: WalletChain, connectorId?: string) => Promise<void>;
  onVerify: (network: string, connectorId?: string) => Promise<void>;
  onDisconnect: () => Promise<void>;
  onRequest: () => void;
};

export const otcWalletDialog = writable<OtcWalletDialog | null>(null);
export const walletConnectionNetwork = writable<string | null>(null);

export function requestWalletConnection(network: string) {
  walletConnectionNetwork.set(network);
  openWalletDialog("wallets");
}
export const walletDialogMode = writable<"wallets" | "otc" | null>(null);
/** Active venues can supply their own wallet connector and profile dialog. */
export const venueWalletMenu = writable<{ count: number; disabled: boolean; onOpen: () => void } | null>(null);

export function openWalletDialog(mode: "wallets" | "otc") {
  walletDialogMode.set(mode);
}

export function closeWalletDialog() {
  const mode = get(walletDialogMode);
  walletDialogMode.set(null);
  walletConnectionNetwork.set(null);
  if (mode === "otc") get(otcWalletDialog)?.onClose();
}
