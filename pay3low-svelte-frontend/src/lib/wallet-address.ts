/** Validate a TRON Base58Check address without requiring a connected wallet. */
export async function isTronAddress(address: string): Promise<boolean> {
  if (!/^T[1-9A-HJ-NP-Za-km-z]{33}$/.test(address)) return false;
  const alphabet = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
  let value = 0n;
  for (const char of address) value = value * 58n + BigInt(alphabet.indexOf(char));
  const hex = value.toString(16).padStart(50, "0");
  if (hex.length !== 50) return false;
  const bytes = Uint8Array.from(hex.match(/../g)!, byte => parseInt(byte, 16));
  if (bytes[0] !== 0x41) return false;
  const hash = new Uint8Array(await crypto.subtle.digest("SHA-256", await crypto.subtle.digest("SHA-256", bytes.slice(0, 21))));
  return bytes.slice(21).every((byte, index) => byte === hash[index]);
}

/** Solana account keys are non-zero 32-byte base58 values. */
export function isSolanaAddress(address: string): boolean {
  if (!/^[1-9A-HJ-NP-Za-km-z]{32,44}$/.test(address)) return false;
  const alphabet = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
  let value = 0n;
  for (const char of address) value = value * 58n + BigInt(alphabet.indexOf(char));
  if (!value) return false;
  const leadingZeros = address.length - address.replace(/^1+/, "").length;
  return leadingZeros + Math.ceil(value.toString(16).length / 2) === 32;
}

/** Mirror the backend's per-network OTC receiving-address validation. */
const EVM_WALLET_NETWORKS = new Set([
  "ethereum", "gnosis", "arbitrum-one", "base", "polygon-pos",
  "avalanche-c", "bnb-smart-chain", "optimism", "sei",
]);
const NON_EVM_WALLET_FAMILIES: Record<string, string> = {
  near: "near", tron: "tron", everscale: "everscale", solana: "solana", sui: "sui", aptos: "aptos", ton: "ton",
};

export interface WalletAddressLike { address: string; family: string; walletConnect?: boolean }
export type WalletAddressMap = Partial<Record<string, WalletAddressLike>>;

/** The wallet family that can receive on an OTC stablecoin network. */
export function walletFamilyForNetwork(network: string): string {
  if (EVM_WALLET_NETWORKS.has(network)) return "evm";
  return NON_EVM_WALLET_FAMILIES[network] ?? "";
}

/**
 * The address of a connected wallet that can receive on this network. Every
 * EVM chain shares one account address, so the connected EVM chain id does not
 * need to match the selected network.
 */
export function connectedWalletAddress(network: string, wallets: WalletAddressMap): string {
  const family = walletFamilyForNetwork(network);
  const wallet = family ? wallets[family] : undefined;
  if (!wallet) return "";
  if (family === "evm" && wallet.family !== "evm") return "";
  return wallet.address;
}

/** Only the payment wallet can opt into a WalletConnect supplement. */
export function paymentUsesWalletConnect(network: string, wallets: WalletAddressMap, verifiedEvmAddress = ""): boolean {
  const family = walletFamilyForNetwork(network);
  if (family !== "evm" && family !== "solana") return false;
  const wallet = wallets[family];
  if (!wallet?.walletConnect || wallet.family !== family || !wallet.address) return false;
  return family !== "evm" || !verifiedEvmAddress || wallet.address.toLowerCase() === verifiedEvmAddress.toLowerCase();
}

/** Prefer the connected wallet on the selected network, then a verified EVM address on any EVM chain. */
export function destinationAddressFor(network: string, wallets: WalletAddressMap, evmAddress = ""): string {
  const connected = connectedWalletAddress(network, wallets);
  if (connected && isValidWalletAddress(network, connected)) return connected;
  return walletFamilyForNetwork(network) === "evm" ? evmAddress : "";
}

export interface DestinationAssetLike { symbol: string; network: string; asset_id: string }

/** Prefer a destination network the trader already has a wallet for, without hiding the picker. */
export function preferredDestinationAsset<T extends DestinationAssetLike>(
  assets: readonly T[],
  symbol: string,
  wallets: WalletAddressMap,
): T | null {
  const candidates = assets.filter(asset => asset.symbol === symbol);
  return candidates.find(asset => {
    const address = connectedWalletAddress(asset.network, wallets);
    return !!address && isValidWalletAddress(asset.network, address);
  }) ?? candidates.find(asset => asset.network === "ethereum") ?? candidates[0] ?? null;
}

function tonCrc16(bytes: Uint8Array): number {
  let crc = 0;
  for (const byte of bytes) {
    crc ^= byte << 8;
    for (let bit = 0; bit < 8; bit += 1) crc = crc & 0x8000 ? ((crc << 1) ^ 0x1021) & 0xffff : (crc << 1) & 0xffff;
  }
  return crc;
}

/** TON addresses are either `workchain:hex` or a 36-byte URL-safe base64 user-friendly form with a CRC16. */
export function canonicalTonAddress(address: string): string | null {
  if (address.includes(":")) {
    const [workchain, hash, extra] = address.split(":");
    return extra === undefined && (workchain === "0" || workchain === "-1") && /^[0-9a-fA-F]{64}$/.test(hash) ? address.toLowerCase() : null;
  }
  if (!/^[A-Za-z0-9_-]{48}$/.test(address)) return null;
  let bytes: Uint8Array;
  try {
    const base64 = address.replace(/-/g, "+").replace(/_/g, "/");
    const binary = atob(base64);
    bytes = Uint8Array.from(binary, (char) => char.charCodeAt(0));
  } catch {
    return null;
  }
  if (bytes.length !== 36 || (bytes[0] !== 0x11 && bytes[0] !== 0x51)) return null;
  if (tonCrc16(bytes.slice(0, 34)) !== ((bytes[34] << 8) | bytes[35])) return null;
  const hash = Array.from(bytes.slice(2, 34), byte => byte.toString(16).padStart(2, "0")).join("");
  return `${new DataView(bytes.buffer).getInt8(1)}:${hash}`;
}

/** Present raw TON account IDs as user-friendly non-bounceable wallet addresses.
 * Keep the canonical ID for signing, ownership checks and AML queries. */
export function displayWalletAddress(network: string, address: string): string {
  if (network !== "ton" || !address.includes(":")) return address;
  const raw = canonicalTonAddress(address);
  if (!raw) return address;
  const [workchain, hash] = raw.split(":");
  const bytes = new Uint8Array(36);
  bytes[0] = 0x51;
  bytes[1] = Number(workchain);
  for (let i = 0; i < 32; i++) bytes[i + 2] = parseInt(hash.slice(i * 2, i * 2 + 2), 16);
  new DataView(bytes.buffer).setUint16(34, tonCrc16(bytes.slice(0, 34)));
  return btoa(String.fromCharCode(...bytes)).replaceAll("+", "-").replaceAll("/", "_");
}

export function isTonAddress(address: string): boolean {
  return canonicalTonAddress(address) !== null;
}

/** Mirror the backend's per-network OTC receiving-address validation. */
export function isValidWalletAddress(network: string, address: string): boolean {
  const value = address.trim();
  if (!value) return false;
  if (EVM_WALLET_NETWORKS.has(network)) {
    return /^0x[0-9a-fA-F]{40}$/.test(value) && !/^0x0{40}$/i.test(value);
  }
  switch (network) {
    case "near":
      return /^(?=.{2,64}$)[a-z0-9]+(?:[._-][a-z0-9]+)*$/.test(value);
    case "tron":
      return /^T[1-9A-HJ-NP-Za-km-z]{33}$/.test(value);
    case "solana":
      return isSolanaAddress(value);
    case "sui": {
      const hex = value.replace(/^0x/, "");
      return hex.length === 64 && /^[0-9a-fA-F]+$/.test(hex) && !/^0+$/.test(hex);
    }
    case "aptos": {
      const hex = value.replace(/^0x/, "");
      return hex.length >= 1 && hex.length <= 64 && /^[0-9a-fA-F]+$/.test(hex) && !/^0+$/.test(hex);
    }
    case "ton":
      return isTonAddress(value);
    default:
      return false;
  }
}
