import type { Direction } from "./service";

export type Stablecoin = "USDT" | "USDC";
export const offerStablecoin = (offer: Pick<PublicOffer, "terms">): Stablecoin =>
  offer.terms.stablecoin === "USDC" ? "USDC" : "USDT";

export interface PublicOffer {
  id: string;
  seller_ever: string;
  ever_aml_score?: number;
  stablecoin_aml_score?: number;
  seller_avatar?: string;
  owner_ever?: string;
  state: string;
  created_at?: string;
  expires_at: string;
  terms: {
    background?: boolean; direction?: Direction; stablecoin?: Stablecoin; ever_amount: string; usdt_amount: string; usdt_address: string;
    fee_policy?: import("./p2p").P2pFeePolicy;
    stablecoin_network?: string; stablecoin_asset_id?: string | null;
    ethereum_chain_id?: number; usdt_contract?: string; stablecoin_contract?: string;
  };
}

/** Sanitized immutable data for a public publication-history chart. */
export interface OfferHistoryPoint {
  id: string;
  created_at: string;
  terms: { direction: Direction; stablecoin?: Stablecoin; ever_amount: string; usdt_amount: string };
}

export { offerDecimal, offerTotal, offerEver, offerUnits, offerFloored, balanceUnits, offerShortfall, marketUsdtPerEver, marketUsdPerEver, everFromUsd, p2pFeeSplit, swapPayoutRows, walletNetworkBalance, MAX_OFFER_EVER_UNITS, MAX_OFFER_USDT_UNITS, saleRate, compareOfferRates } from "./offer-amount";
export type { SwapOption } from "./offer-amount";

export const offerDirection = (offer: PublicOffer): Direction => offer.terms.direction || "sell";
export const offerOwner = (offer: PublicOffer): string => offer.owner_ever || offer.seller_ever;


export interface OfferFunding {
  destination_pending?: boolean;
  id: string;
  terms: PublicOffer["terms"];
  state: string;
  target_id: string | null;
  trade_id: string | null;
  expires_at: string;
  attempt: import("./service").Attempt;
}

export interface SaleTicketState {
  qrFunding?: boolean;
  background: boolean;
  mirrorId: string;
  clearMirror: () => void;
  verifyPayer: boolean;
  direction: Direction;
  stablecoin: Stablecoin;
  price: string;
  priceRounded: boolean;
  roundingAsset: "USDT" | "EVER" | null;
  amountFloored: "USDT" | "EVER" | null;
  /** The leg the trader pays from their own wallet, when the entered amount is above what it holds. */
  shortfall: "ever" | "usdt" | null;
  /** Wallet balance behind {@link shortfall}, in the asset's own decimals; empty when no balance was read. */
  fundedBalance: string;
  blockingReason: string;
  /** The stablecoin total is below the server's product floor, so it is marked red. */
  belowMinimum: boolean;
  everAmount: string;
  usdtAmount: string;
  walletReady: boolean;
  stablecoinNetwork: string;
  /** NEAR Intents floor for the selected network, empty when no swap is needed. */
  swapMinimum: string;
  /** Fixed route fee charged on the selected leg, empty when no swap is needed. */
  swapFee: string;
  /** Per-network payout preview: floor and fixed fee for a stablecoin delivery. */
  swapOptions: Array<{ network: string; minimum: string; fee: string }>;
  supportedStablecoinAssets: Array<{ symbol: Stablecoin; network: string }>;
  seller: string;
  askingRate: string;
  valid: boolean;
  marketPrice: boolean;
  marketRate: string;
  /** USD per EVER from the same reference feed, used by the USD amount input. */
  marketUsdRate: string;
  /** Soft conversion hint for an empty stablecoin amount field. */
  usdtApprox: string;
  /** Soft conversion hint for an empty EVER amount field. */
  everApprox: string;
  error: string;
  onPrice: (value: string) => void;
  onEver: (value: string) => void;
  onUsdt: (value: string) => void;
  onStablecoin: (value: Stablecoin) => void;
  onStablecoinNetwork: (value: string) => void;
  onMarketPrice: (checked: boolean) => void;
  onRequest: () => void;
}
