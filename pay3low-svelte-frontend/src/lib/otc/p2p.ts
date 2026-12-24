import type { Attempt } from "./service";

export type P2pLeg = "payment" | "payout";
export function otcNetworkAllowed(network: string): boolean {
  return network.trim().toLowerCase() !== "tron";
}
const directNetworks = new Set([
  "ethereum", "optimism", "bnb-smart-chain", "gnosis",
  "polygon-pos", "avalanche-c", "arbitrum-one", "base", "sei",
  "ton", "solana", "near",
]);

export function p2pCompatibleSources<T extends { asset: string; destination_asset_ids: string[] }>(
  sources: T[],
  destinationAssetId: string,
): T[] {
  return destinationAssetId
    ? sources.filter(source => source.destination_asset_ids.includes(destinationAssetId)
      && otcNetworkAllowed(source.asset.split("@")[1] ?? ""))
    : [];
}

export interface P2pSourceAsset {
  asset: string;
  symbol: string;
  network: string;
  asset_id: string;
  destination_asset_ids: string[];
}

/**
 * Pick the payment network a deal modal opens on.
 *
 * The catalog lists compatible sources for the exact destination token. The
 * source chosen at acceptance wins, followed by the booked source, the
 * destination network, and the first compatible source.
 */
export function p2pDefaultSourceAsset(
  deal: Pick<P2pDeal, "id" | "terms">,
  sources: P2pSourceAsset[],
  destinations: Array<{ asset: string; asset_id: string }>,
  preferred?: string | null,
): string {
  const symbol = deal.terms.stablecoin || "USDT";
  const destination = `${symbol}@${deal.terms.stablecoin_network || "ethereum"}`;
  const destinationId = deal.terms.stablecoin_asset_id
    || destinations.find(item => item.asset === destination)?.asset_id
    || "";
  const compatible = p2pCompatibleSources(sources, destinationId);
  const byNetwork = (network?: string, assetId?: string | null) => compatible.find(item =>
    item.symbol === symbol
    && item.network === network
    && (!assetId || item.asset_id === assetId)
  );
  return compatible.find(item => item.asset === preferred)?.asset
    || byNetwork(deal.terms.payer_network, deal.terms.payer_asset_id)?.asset
    || compatible.find(item => item.asset === destination)?.asset
    || compatible[0]?.asset
    || "";
}

export function p2pDirectAssetMatch(
  source: { asset: string; asset_id: string } | null,
  destinationAsset: string,
  destinationAssetId: string,
  destinationNetwork: string,
): boolean {
  return !!source
    && source.asset === destinationAsset
    && source.asset_id === destinationAssetId
    && otcNetworkAllowed(destinationNetwork)
    && directNetworks.has(destinationNetwork)
    && source.asset.split("@")[1] === destinationNetwork;
}

export interface P2pFeePolicy {
  version: string;
  rate: string;
  floor: string;
  basis_units: string;
  /** 3% service component in six-decimal USDT. */
  service_fee_units?: string;
  payment_walletconnect?: boolean;
  /** Flat per-deal connection supplement in six-decimal USDT. */
  connection_fee_units?: string;
  /** Quoted NEAR Intents cost in the payer's six-decimal stablecoin. */
  route_cost_units?: string;
  /** Platform charge (service_fee_units + connection_fee_units). */
  fee_units: string;
  net_units: string;
  /** Temporary-wallet deposit including platform and route costs. */
  gross_units?: string;
  precision: number;
}

export interface P2pDealTerms {
  background?: boolean;
  mirror_offer_id?: string;
  direction: "buy" | "sell";
  stablecoin?: "USDT" | "USDC";
  stablecoin_network?: string;
  stablecoin_asset_id?: string | null;
  ever_amount: string;
  usdt_amount: string;
  ever_units: string;
  usdt_units: string;
  usdt_payer: string | null;
  usdt_payee: string;
  /** Network and exact asset identity the stablecoin payer sends from. */
  payer_network?: string;
  payer_asset_id?: string | null;
  ever_payer: string;
  ever_payee: string;
  fee_payer_actor?: string;
  fee_usdt_asset_id?: string | null;
  fee_policy?: P2pFeePolicy;
  temp_wallet?: { role?: string; chain?: string; address?: string };
  temp_wallets?: Array<{ role?: string; chain?: string; status?: string; address?: string }>;
}

const settlementTones = {
  ever_pending: "progress", ever_submitted: "progress", ever_delayed: "error",
  ever_underfunded: "error", ever_failed: "error", gas_delayed: "error",
  intents_quote_retry: "progress", intents_quote_over_budget: "progress",
  intents_submitted: "progress", intents_processing: "progress",
  intents_review: "error", intents_refunded: "error",
  stablecoin_pending: "progress", settlement_review: "error",
} as const;

export interface P2pDeal {
  id: string;
  offer_id: string;
  state: string;
  /** Server-computed stage of the leg the deal is waiting on, e.g. `payment_deposit_seen`. */
  phase?: string;
  /** A service or provider is handling funds. No participant send is due. */
  settlement_phase?: keyof typeof settlementTones;
  role: "owner" | "taker";
  counterparty: string;
  terms: P2pDealTerms;
  fee_policy?: P2pFeePolicy;
  fee_accrued?: boolean;
  fee_collected?: boolean;
  pay_by: string;
  payout_by: string | null;
  /** End of the 24-hour deal lifetime; the backend closes open deals past it. */
  expires_at?: string;
  created_at: string;
  attempts?: Attempt[];
  temp_wallets?: Array<{ role?: string; chain?: string; status?: string; address?: string }>;
  my_leg?: P2pLeg;
  counterparty_leg?: P2pLeg;
  my_ever?: string;
  counterparty_ever?: string;
  my_avatar?: string;
  counterparty_avatar?: string;
  my_confirmed?: boolean;
  counterparty_confirmed?: boolean;
  owner_confirmed?: boolean;
  taker_confirmed?: boolean;
}

export function p2pActive(deal: P2pDeal): boolean {
  return deal.state === "payment_pending" || deal.state === "delivery_pending";
}

export function p2pBothConfirmed(deal: P2pDeal): boolean {
  return !!deal.my_confirmed && !!deal.counterparty_confirmed;
}

/** The leg the current viewer has to sign in the current deal state. */
export function p2pKind(deal: P2pDeal): P2pLeg | null {
  if (deal.terms.background) return null;
  if (deal.state === "payment_pending" && deal.my_leg === "payment") return "payment";
  if (deal.state === "delivery_pending" && deal.my_leg === "payout") return "payout";
  return null;
}

export function p2pOpenAttempt(deal: P2pDeal, kind: P2pLeg): Attempt | null {
  const attempts = deal.attempts || [];
  for (let index = attempts.length - 1; index >= 0; index -= 1) {
    const attempt = attempts[index];
    if (attempt.kind === kind && attempt.state !== "failed" && attempt.state !== "verified") return attempt;
  }
  return null;
}

export function p2pFailedAttempt(deal: P2pDeal, kind: P2pLeg): Attempt | null {
  const attempts = deal.attempts || [];
  for (let index = attempts.length - 1; index >= 0; index -= 1) {
    const attempt = attempts[index];
    if (attempt.kind === kind && attempt.state === "failed") return attempt;
  }
  return null;
}

/**
 * Network the deal's payment transfer is actually sent on.
 *
 * `stablecoin_network` is where the recipient receives the coin and can differ
 * from the payer's chain in a cross-network deal. The open payment attempt's
 * leg records the chain its transfer was prepared and observed on; the booked
 * payer network is the fallback before an attempt exists.
 */
export function p2pPaymentNetwork(deal: P2pDeal): string {
  const open = p2pOpenAttempt(deal, "payment");
  const chain = open?.instructions?.leg?.chain?.trim()
    || open?.instructions?.source_network?.trim();
  return chain || deal.terms.payer_network?.trim()
    || deal.terms.stablecoin_network?.trim() || "ethereum";
}

/** What the single primary button would do right now. */
export function p2pAction(deal: P2pDeal): "confirm" | "send" | "retry" | null {
  if (!p2pActive(deal) || deal.settlement_phase) return null;
  if (!deal.my_confirmed) return "confirm";
  if (!p2pBothConfirmed(deal)) return null;
  const kind = p2pKind(deal);
  if (!kind) return null;
  // Temp-wallet deals withhold the service fee on the custodial wallet and settle
  // it only after the EVER leg has moved, so the EVER payout cannot wait for
  // fee collection without deadlocking the deal.
  if (kind === "payout" && !p2pTempWalletDeal(deal) && p2pFeeStatus(deal) !== "collected") return null;
  const open = p2pOpenAttempt(deal, kind);
  if (open) return open.state === "prepared" ? "send" : null;
  // A verified leg is already paid. Offering "send" again only produces a
  // conflict from the backend, which still refuses a second attempt.
  if (p2pLegDone(deal, kind)) return null;
  if (p2pFailedAttempt(deal, kind)) return "retry";
  return "send";
}

export function p2pLegDone(deal: P2pDeal, kind: P2pLeg): boolean {
  if (kind === "payment") {
    return deal.state === "delivery_pending" || deal.state === "completed"
      || (deal.attempts || []).some(attempt => attempt.kind === kind && attempt.state === "verified");
  }
  return deal.state === "completed"
    || (deal.attempts || []).some(attempt => attempt.kind === kind && attempt.state === "verified");
}

/** Token transferred by a deal leg. */
export function p2pLegAsset(kind: P2pLeg, stablecoin: "USDT" | "USDC" = "USDT"): "USDT" | "USDC" | "EVER" {
  return kind === "payment" ? stablecoin : "EVER";
}

export interface P2pLegAmount {
  asset: "USDT" | "USDC" | "EVER";
  amount: string;
}

export interface P2pViewerLegs {
  send: P2pLegAmount;
  receive: P2pLegAmount;
}

/** The payer funds the booked gross amount only for a temporary wallet. */
export function p2pPaymentAmount(deal: P2pDeal): string {
  return p2pTempWalletDeal(deal) && deal.fee_policy?.gross_units
    ? p2pFormatUnits(deal.fee_policy.gross_units, deal.fee_policy.precision)
    : deal.terms.usdt_amount;
}

/** The exact token amounts this viewer sends and receives in the deal. */
export function p2pViewerLegs(deal: P2pDeal): P2pViewerLegs | null {
  if (!deal.my_leg) return null;
  const netAmount = deal.fee_policy
    ? p2pFormatUnits(deal.fee_policy.net_units, deal.fee_policy.precision)
    : deal.terms.usdt_amount;
  const send = deal.my_leg === "payment"
    ? { asset: p2pLegAsset("payment", deal.terms.stablecoin), amount: p2pPaymentAmount(deal) }
    : { asset: p2pLegAsset("payout"), amount: deal.terms.ever_amount };
  const receive = deal.my_leg === "payment"
    ? { asset: p2pLegAsset("payout"), amount: deal.terms.ever_amount }
    : { asset: p2pLegAsset("payment", deal.terms.stablecoin), amount: netAmount };
  return { send, receive };
}

/** True once the nominal payment or delivery window has passed. */
export function p2pOverdue(deal: P2pDeal, now = Date.now()): boolean {
  if (deal.state === "payment_pending") return Date.parse(deal.pay_by) < now;
  if (deal.state === "delivery_pending") {
    return !!deal.payout_by && Date.parse(deal.payout_by) < now;
  }
  return false;
}

export function p2pLegActive(deal: P2pDeal, kind: P2pLeg): boolean {
  return p2pBothConfirmed(deal) && p2pKind(deal) === kind && !p2pLegDone(deal, kind);
}

export function p2pLegFailed(deal: P2pDeal, kind: P2pLeg): boolean {
  const attempt = p2pFailedAttempt(deal, kind);
  return !!attempt && !p2pOpenAttempt(deal, kind);
}

export function p2pShortAddress(value: string | undefined, head = 6, tail = 4): string {
  if (!value) return "";
  if (value.length <= head + tail + 1) return value;
  return `${value.slice(0, head)}…${value.slice(-tail)}`;
}

export function p2pFeeStatus(deal: P2pDeal): "not_due" | "accrued" | "pending" | "collected" {
  if (!deal.fee_accrued) return "not_due";
  if (deal.fee_collected) return "collected";
  const attempts = deal.attempts || [];
  const feeAttempts = attempts.filter(attempt => attempt.kind === "fee");
  if (feeAttempts.some(attempt => attempt.state === "verified")) return "collected";
  // A fee withheld on the custodial USDT temp wallet is collected by temp
  // settlement, and the backend refuses the EVER payout until it is, so a
  // verified payout proves the fee was collected on either route.
  if (attempts.some(attempt => attempt.kind === "payout" && attempt.state === "verified")) return "collected";
  if (feeAttempts.some(attempt => attempt.state !== "failed")) return "pending";
  return "accrued";
}

export type P2pStatusTone = "action" | "waiting" | "progress" | "done" | "closed" | "error";

export interface P2pStatus {
  /** Granular phase key; the modal maps it to a localized label. */
  key: string;
  tone: P2pStatusTone;
  leg: P2pLeg | "fee" | null;
}

export function p2pTempWalletDeal(deal: P2pDeal): boolean {
  return !!(deal.temp_wallets?.length || deal.terms?.temp_wallet || deal.terms?.temp_wallets?.length);
}

/**
 * Stage of a leg as the backend reported it. `deposit_seen` is set only after
 * the service matched the exact authorized transfer in a block the chain has
 * not finalized yet: the recipient already holds the funds and only finality
 * is missing. Older payloads carry no phase, so the stored state is used.
 */
function p2pLegStage(deal: P2pDeal, kind: P2pLeg, open: Attempt | null): string {
  if (open?.phase) return open.phase;
  if (deal.phase?.startsWith(`${kind}_`)) return deal.phase.slice(kind.length + 1);
  // A payload from before the server phases stored the stages as plain states,
  // and its `confirming` did not prove the funds had arrived either.
  switch (open?.state) {
    case "submitted": return "broadcast";
    case "confirming": return "checking";
    default: return open?.state ?? "";
  }
}

/**
 * Describe one leg from the viewer's point of view. An attempt that the
 * counterparty already broadcast or that is only waiting for block finality
 * must read as progress, not as "waiting for the counterparty".
 */
function p2pLegStatus(deal: P2pDeal, kind: P2pLeg): P2pStatus {
  const mine = deal.my_leg === kind;
  const open = p2pOpenAttempt(deal, kind);
  const failed = p2pFailedAttempt(deal, kind);
  if (p2pLegDone(deal, kind)) {
    // A payout routed through a deal temp wallet is verified on-chain but the
    // deal stays open while the worker forwards the EVER to the payee.
    const forwarding = kind === "payout"
      && deal.state !== "completed"
      && p2pTempWalletDeal(deal);
    return {
      key: forwarding ? `${kind}_forwarding` : `${kind}_delivered`,
      tone: forwarding ? "progress" : "done",
      leg: kind,
    };
  }
  const stage = p2pLegStage(deal, kind, open);
  if (mine) {
    if (!open) {
      return failed
        ? { key: `${kind}_failed`, tone: "error", leg: kind }
        : { key: `${kind}_send`, tone: "action", leg: kind };
    }
    if (stage === "prepared") return { key: `${kind}_prepare`, tone: "action", leg: kind };
    if (stage === "broadcast") return { key: `${kind}_submitted`, tone: "progress", leg: kind };
    if (stage === "checking") return { key: `${kind}_checking`, tone: "progress", leg: kind };
    return { key: `${kind}_confirming`, tone: "progress", leg: kind };
  }
  if (!open) {
    return failed
      ? { key: `${kind}_failed_other`, tone: "error", leg: kind }
      : { key: `${kind}_wait`, tone: "waiting", leg: kind };
  }
  if (stage === "prepared") return { key: `${kind}_preparing`, tone: "waiting", leg: kind };
  if (stage === "broadcast") return { key: `${kind}_broadcast`, tone: "progress", leg: kind };
  if (stage === "checking") return { key: `${kind}_checking`, tone: "progress", leg: kind };
  return { key: `${kind}_finalizing`, tone: "progress", leg: kind };
}

/**
 * Resolve the finest status the deal data supports. The backend only stores
 * `payment_pending`/`delivery_pending`, but each leg's attempt carries the
 * handoff progress: `prepared` (wallet signing), `submitted` (broadcast) and
 * `confirming` (detected on-chain, waiting for finality).
 */
export function p2pStatus(deal: P2pDeal, viewerActor?: string): P2pStatus {
  switch (deal.state) {
    case "completed":
      return { key: "completed", tone: "done", leg: null };
    case "cancelled":
    case "expired":
    case "rejected":
      return { key: deal.state, tone: "closed", leg: null };
  }
  if (deal.settlement_phase) {
    const key = deal.settlement_phase;
    const tone = settlementTones[key] ?? "waiting";
    return { key, tone, leg: deal.state === "payment_pending" ? "payment" : "payout" };
  }
  if (!deal.my_confirmed) return { key: "confirm_self", tone: "action", leg: null };
  if (!deal.counterparty_confirmed) return { key: "confirm_counterparty", tone: "waiting", leg: null };
  if (deal.state === "payment_pending") return p2pLegStatus(deal, "payment");
  if (deal.state === "delivery_pending") {
    // A direct payout waits for the separately collected fee; a temp-wallet
    // deal withholds the fee and must not wait for it here.
    const fee = p2pFeeStatus(deal);
    if (!p2pTempWalletDeal(deal) && (fee === "accrued" || fee === "pending")) {
      const feeAttempts = (deal.attempts || []).filter(attempt => attempt.kind === "fee");
      const feeAttempt = feeAttempts[feeAttempts.length - 1];
      if (deal.terms.fee_payer_actor && deal.terms.fee_payer_actor === viewerActor) {
        if (!feeAttempt) return { key: "fee_send", tone: "action", leg: "fee" };
        if (feeAttempt.state === "prepared") return { key: "fee_prepare", tone: "action", leg: "fee" };
        if (feeAttempt.state === "submitted") return { key: "fee_submitted", tone: "progress", leg: "fee" };
        if (feeAttempt.state === "failed") return { key: "fee_failed", tone: "error", leg: "fee" };
        return { key: "fee_confirming", tone: "progress", leg: "fee" };
      }
      return { key: "fee_wait", tone: "waiting", leg: "fee" };
    }
    return p2pLegStatus(deal, "payout");
  }
  return { key: "unknown", tone: "waiting", leg: null };
}

export function p2pFormatUnits(units: string, precision = 6): string {
  if (!/^\d+$/.test(units) || !Number.isInteger(precision) || precision < 0) return "";
  const digits = units.padStart(precision + 1, "0");
  if (precision === 0) return digits;
  const whole = digits.slice(0, -precision);
  const fraction = digits.slice(-precision).replace(/0+$/, "");
  return fraction ? `${whole}.${fraction}` : whole;
}
