export interface WalletConnectorOption {
  id: string;
  name: string;
}

/** Stable within a detected-wallet list and independent of translated labels. */
export function walletConnectorId(name: string, index: number): string {
  return `${name.trim().toLowerCase().replace(/[^a-z0-9]+/g, "-") || "wallet"}:${index}`;
}

/** Select an explicit connector, or the only compatible connector. */
export function selectWalletConnector<T extends WalletConnectorOption>(
  choices: readonly T[],
  connectorId?: string | null,
): T | undefined {
  if (connectorId) return choices.find(choice => choice.id === connectorId);
  return choices.length === 1 ? choices[0] : undefined;
}

/** A QR choice must hand off to an adapter that can sign on this network. */
export function qrWalletConnector(
  family: string,
  choices: readonly WalletConnectorOption[],
  tonManifest?: string,
): WalletConnectorOption | undefined {
  if (family === "near") return { id: "here-wallet", name: "HERE Wallet" };
  if (family === "ton" && tonManifest?.trim()) return choices.find(choice => choice.id === "tonconnect");
  if (family === "evm" || family === "solana") return choices.find(choice => choice.id === "walletconnect");
  return undefined;
}

/** One picker attempt. The URI stays in the originating tab until approval or cancellation. */
export interface WalletPairing {
  id: string;
  controller: AbortController;
  show: (uri: string) => void;
  approved: () => void;
}

export type WalletConnector = string | WalletPairing;
