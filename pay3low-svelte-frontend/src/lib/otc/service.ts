import type { WalletConnector } from "$lib/wallet-connector-choice";
import { apiUrl } from "$lib/api";
import { connectWallet } from "$lib/wallet-session";
import { chainIdForNetwork } from "$lib/wallet-execution";
import { ensureTronMainnet } from "$lib/tron-wallet";
import { Buffer } from "buffer";
import { evmNetworkFor, p2pEvmNetworkFor, walletNetworkName } from "./network";
import type { RouteExecution } from "$lib/exchange";
import { sameWalletAddress } from "$lib/wallet-amount";
import { walletError, walletErrorMessage } from "$lib/wallet-errors";

export type Direction = "buy" | "sell";
export interface Proposal { id: string; name?: string; publishes: { resourceConformsTo: string }; reciprocal: { resourceConformsTo: string } }
export interface Terms {
  escrow?: import("./escrow").EscrowPolicy;
  demo: boolean;
  customer_ever?: string; customer_usdt?: string; desk_ever?: string; desk_usdt?: string;
  direction: Direction; input: string; output: string; input_units: string; output_units: string;
  customer_actor: string; desk_actor: string; quote_by: string; pay_by: string; payout_by: string;
  network_costs: string; ever_receiving_cost_units: string; refund_policy: string;
  fee_policy: { fee_units: string; basis_units: string };
  proposal: Proposal;
}
export interface Trade { created_at?: string; id: string; rfq_id: string; state: string; terms: Terms; offer: unknown; decision: unknown }
export interface Rfq { created_at?: string; id: string; direction: Direction; input: string; actor: string; state: string }
export interface Attempt {
  id: string; kind: string; state: string; instructions: Instructions; reference: string | null;
  /** Server-reported stage of this handoff; `deposit_seen` means funds arrived. */
  phase?: string;
  /** Set once the exact transfer was matched in a block the chain has not finalized. */
  deposit_seen_at?: string | null;
}
interface Instructions {
  qr_deposit?: boolean;
  escrow?: boolean; expires_at?: string; trade_id?: string; submit_path?: string; stablecoin?: "USDT" | "USDC";
  leg: { chain: string; sender: string; recipient: string; amount: string; transfer_amount: string };
  call?: { family: string; chain_id?: number; from?: string; to?: string; data?: string; value?: string; nonce?: string; sender?: string; recipient?: string; amount?: string; bounce?: boolean; contract?: string; mint?: string; jetton?: string; decimals?: number; fee_limit?: number };
  source_asset?: string; source_asset_id?: string; source_network?: string; source_decimals?: number;
  fee_source_asset?: string; fee_source_asset_id?: string; fee_source_address?: string;
  source_amount?: string; source_address?: string; token_contract?: string; destination_asset?: string;
  destination_decimals?: number; recipient?: string; refund_to?: string; expected_output?: string;
  minimum_output?: string; deposit_address?: string; deposit_memo?: string; quote_expires_at?: string;
  expected_fee?: { asset: string; amount: string };
  fee_preflight?: {
    source_asset: string;
    source_amount: string;
    destination_asset: string;
    expected_output: string;
    expected_fee?: { asset: string; amount: string };
  } | null;
  slippage_bps?: number;
}
export interface Config { qr_funding?: boolean; background_offers?: boolean; funding_available?: boolean; funding_networks?: string[]; public_offers_available?: boolean; public_offer_directions?: Direction[]; everscale_multisig_available?: boolean; p2p_available?: boolean; ethereum_chain_id?: number; usdt_contract?: string; usdc_contract?: string; usdt_network?: string; p2p_ethereum_chain_id?: number; p2p_usdt_contract?: string; p2p_usdc_contract?: string; p2p_usdt_network?: string; p2p_fee?: { rate?: string; payer?: string; currency?: string; connection_fee_units?: string; connection_fee?: string }; escrow?: import("./escrow").EscrowPolicy | null; enabled: boolean; wallet_login_available?: boolean; wallet_login_chains?: string[]; wallet_proof_chains?: string[]; wallet_custody_chains?: string[]; wallet_verification_days?: number; available: boolean; demo: boolean; desk: string; desk_name: string; ever_resource: string; usdt_resource: string; counterparty_risk: string; support_owner: string }
export interface LoginWallet { chain: string; address: string }
export interface VerifiedWallet { aml_score?: number; chain: string; address: string; verified_at: string; avatar?: string }
export interface WalletCustodyPreference { network: string; address: string; custodial: boolean; created_at: string | null; updated_at: string | null }
export interface Session { guest?: boolean; token: string; actor: string; desk: boolean; expires_at: string; signing_wallet: LoginWallet | null; login_wallets?: LoginWallet[]; wallets: VerifiedWallet[] }
let evmNetwork = evmNetworkFor(1);
let p2pNetwork = evmNetworkFor(1);
export function otcEvmNetwork() { return evmNetwork; }
/** Offers settle between peers on their own network, which may differ from the desk one. */
export function otcP2pNetwork() { return p2pNetwork; }
/** The backend chooses the OTC networks; the browser must follow its configuration. */
export function setOtcNetwork(config: Config) { evmNetwork = evmNetworkFor(config.ethereum_chain_id); p2pNetwork = p2pEvmNetworkFor(config); }
export function walletNetwork(chain: string, network = evmNetwork): string { return walletNetworkName(chain, network); }
export class OtcRequestError extends Error {
  constructor(message: string, readonly status: number) { super(message); this.name = "OtcRequestError"; }
}
/** A chain reader that is briefly unreachable resolves itself on the next poll; the trader has nothing to act on. */
export function isTransientReaderOutage(message: string) {
  return /chain or relay endpoint|network reader is unavailable|Сетевой ридер/i.test(message);
}
export async function request<T>(path: string, token = "", body?: unknown, key?: string, method?: "POST" | "PUT"): Promise<T> {
  const response = await fetch(apiUrl(`/api/otc${path}`), {
    method: method ?? (body === undefined ? "GET" : "POST"),
    headers: { ...(token ? { Authorization: `Bearer ${token}` } : {}), ...(body !== undefined ? { "Content-Type": "application/json" } : {}), ...(key ? { "Idempotency-Key": key } : {}) },
    body: body === undefined ? undefined : JSON.stringify(body), cache: "no-store"
  });
  // A proxy or a gateway error can answer with an empty or HTML body; never surface
  // the resulting JSON parse failure to the trader.
  const text = await response.text();
  let result: unknown = null;
  if (text) { try { result = JSON.parse(text); } catch { result = null; } }
  if (!response.ok) {
    const serverError = result && typeof result === "object" && "error" in result ? (result as { error?: unknown }).error : null;
    throw new OtcRequestError(typeof serverError === "string" && serverError ? serverError : `OTC request failed (${response.status})`, response.status);
  }
  if (result === null) throw new OtcRequestError("OTC service is temporarily unavailable. Try again.", response.status);
  return result as T;
}
/** One server-bucketed OHLC print. Empty buckets are returned as nulls, not gaps. */
export interface HistoryCandle {
  t: number;
  open: number | null;
  high: number | null;
  low: number | null;
  close: number | null;
  volume: number | null;
  prints: number;
}
/** Indicative bid/ask for a bucket, carried forward while an offer stays open. */
export interface HistoryLevel { t: number; bid: number | null; ask: number | null }
export interface HistorySpot { t: number; usd: number }
/** A real exchange OHLC candle already folded onto the selected range grid. */
export interface HistoryMarketCandle { t: number; open: number; high: number; low: number; close: number; volume: number }
export interface History {
  market?: string;
  range?: string;
  bucket_seconds?: number;
  buckets?: number;
  from?: string;
  to?: string;
  market_candles?: { source?: string; stale?: boolean; interval?: string; candles?: HistoryMarketCandle[] };
  spot?: { source?: string; stale?: boolean; bucket_seconds?: number; points?: HistorySpot[] };
  candles?: HistoryCandle[];
  levels?: HistoryLevel[];
}
export interface WalletBalance { chain: string; symbol: string; network: string; amount: string | null; state: string }
export async function getHistory(range: string): Promise<History> {
  return request<History>(`/history?market=EVER-USDT&range=${encodeURIComponent(range)}`);
}
export async function getBalances(token: string): Promise<WalletBalance[]> {
  const result = await request<{ balances?: WalletBalance[] }>("/balances", token);
  return Array.isArray(result.balances) ? result.balances : [];
}
export function decimal(units: string, precision: number): string {
  const amount = BigInt(units), scale = 10n ** BigInt(precision);
  const fraction = (amount % scale).toString().padStart(precision, "0").replace(/0+$/, "");
  return `${amount / scale}${fraction ? `.${fraction}` : ""}`;
}
export function rate(terms: Terms): string {
  const ever = BigInt(terms.direction === "buy" ? terms.output_units : terms.input_units);
  const usdt = BigInt(terms.fee_policy.basis_units);
  return decimal((usdt * 1_000_000_000n / ever).toString(), 6);
}
export interface WalletChallenge {
  id: string;
  message: string;
  everscale_data: string;
  near_nonce?: string;
  near_recipient?: string;
  ton_network?: string;
}

function bytesToHex(bytes: Uint8Array): string {
  return [...bytes].map(byte => byte.toString(16).padStart(2, "0")).join("");
}

function bytesToBase64(bytes: Uint8Array): string {
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary);
}

export async function walletProof(wallet: Awaited<ReturnType<typeof connectWallet>>, challenge: WalletChallenge, chain: string, expectedEvmChainId?: number) {
  let signature: string, public_key: string | undefined, proof: Record<string, unknown> | undefined;
  if (wallet.family === "evm") {
    const chainId = expectedEvmChainId ?? chainIdForNetwork(chain);
    if (chainId === null || chainId === undefined || wallet.chainId !== chainId) throw new Error(`Switch to ${chain}.`);
    const { getWalletClient } = await import("@wagmi/core");
    const client = await getWalletClient(wallet.config as Parameters<typeof getWalletClient>[0], { chainId });
    signature = await client.signMessage({ account: wallet.address, message: challenge.message });
  } else if (wallet.family === "everscale" && chain === "everscale") {
    const state = await wallet.provider.request({ method: "getProviderState" });
    if (state.selectedConnection !== "mainnet" || state.permissions.accountInteraction?.address.toLowerCase() !== wallet.address.toLowerCase()) throw new Error("Wallet account or network changed. Please connect again.");
    public_key = state.permissions.accountInteraction?.publicKey;
    if (!public_key) throw new Error("EVER Wallet did not expose the account public key.");
    const signed = await wallet.provider.request({ method: "signData", params: { publicKey: public_key, data: challenge.everscale_data, withSignatureId: false } });
    signature = signed.signature;
  } else if (wallet.family === "near" && chain === "near") {
    if (!challenge.near_nonce || !challenge.near_recipient) throw new Error("NEAR proof parameters are missing.");
    const connected = await wallet.selector.wallet();
    if (typeof connected.signMessage !== "function") throw new Error("The selected NEAR wallet cannot sign ownership messages.");
    const signed = await connected.signMessage({
      message: challenge.message,
      recipient: challenge.near_recipient,
      nonce: Buffer.from(challenge.near_nonce, "base64"),
    });
    if (!signed) throw new Error("The NEAR wallet did not return a signed message.");
    if (signed.accountId !== wallet.address) throw new Error("The NEAR wallet account changed. Connect again.");
    signature = signed.signature;
    public_key = signed.publicKey;
    proof = { kind: "near", account_id: signed.accountId, recipient: challenge.near_recipient, nonce: challenge.near_nonce };
  } else if (wallet.family === "tron" && chain === "tron") {
    const web = await ensureTronMainnet(wallet.provider);
    if (web.defaultAddress.base58 !== wallet.address || typeof web.trx.signMessageV2 !== "function") {
      throw new Error("The connected TRON wallet cannot sign ownership messages.");
    }
    signature = await web.trx.signMessageV2(challenge.message);
  } else if (wallet.family === "solana" && chain === "solana") {
    if (!wallet.provider.signMessage) throw new Error("The connected Solana wallet cannot sign messages.");
    const message = new TextEncoder().encode(challenge.message);
    const signed = await wallet.provider.signMessage(message, "utf8");
    if (signed.signedMessage && bytesToBase64(signed.signedMessage) !== bytesToBase64(message)) {
      throw new Error("The Solana wallet signed a different message.");
    }
    const { PublicKey } = await import("@solana/web3.js");
    signature = bytesToHex(signed.signature);
    public_key = bytesToHex(new PublicKey(wallet.address).toBytes());
    proof = { kind: "solana", signed_message: bytesToBase64(message) };
  } else if (wallet.family === "sui" && chain === "sui") {
    const feature = wallet.wallet.features["sui:signPersonalMessage"];
    const signPersonalMessage = feature && typeof feature === "object"
      ? (feature as { signPersonalMessage?: (input: {
        account: { address: string; chains?: string[] };
        message: Uint8Array;
        chain: string;
      }) => Promise<{ signature: string; bytes: string }> }).signPersonalMessage
      : undefined;
    if (typeof signPersonalMessage !== "function") {
      throw new Error("The connected Sui wallet cannot sign personal messages.");
    }
    const result = await signPersonalMessage({
      account: wallet.account,
      message: new TextEncoder().encode(challenge.message),
      chain: "sui:mainnet",
    });
    signature = result.signature;
    proof = { kind: "sui", bytes: result.bytes };
  } else if (wallet.family === "aptos" && chain === "aptos") {
    if (!wallet.provider.signMessage) throw new Error("The connected Aptos wallet cannot sign messages.");
    const signed = await wallet.provider.signMessage({
      message: challenge.message,
      nonce: challenge.id,
      address: true,
      chainId: true,
    });
    const signerAddress = signed.address ?? (await wallet.provider.account()).address;
    const canonicalAddress = (value: string) => {
      const body = value.replace(/^0x/i, "");
      if (!/^[\da-f]{1,64}$/i.test(body)) throw new Error("The Aptos wallet returned an invalid account.");
      return `0x${body.padStart(64, "0").toLowerCase()}`;
    };
    if (canonicalAddress(signerAddress) !== canonicalAddress(wallet.address)) {
      throw new Error("The Aptos wallet account changed. Connect again.");
    }
    if (signed.message !== challenge.message || signed.nonce !== challenge.id
      || signed.chainId !== 1 || signed.prefix !== "APTOS") {
      throw new Error("The Aptos wallet returned incomplete AIP-62 message bindings.");
    }
    const account = await wallet.provider.account();
    const signerKey = signed.publicKey ?? account.publicKey;
    if (!signerKey) throw new Error("The Aptos wallet did not expose its Ed25519 public key.");
    public_key = typeof signerKey === "string" ? signerKey : bytesToHex(signerKey);
    if (typeof signed.signature === "string") signature = signed.signature;
    else {
      if (signed.signature.type.toLowerCase() !== "ed25519") {
        throw new Error("Only native Ed25519 Aptos accounts are supported.");
      }
      signature = signed.signature.data;
    }
    proof = {
      kind: "aptos",
      full_message: signed.fullMessage,
      message: signed.message,
      nonce: signed.nonce,
      address: signerAddress,
      chain_id: signed.chainId,
      prefix: signed.prefix,
    };
  } else if (wallet.family === "ton" && chain === "ton") {
    if (!challenge.ton_network || !wallet.ui.account?.publicKey) {
      throw new Error("The TON wallet did not expose the network or public key required for ownership verification.");
    }
    const signed = await wallet.ui.signData({
      type: "text",
      text: challenge.message,
      network: challenge.ton_network,
      from: wallet.address,
    });
    if (signed.payload.type !== "text" || signed.payload.text !== challenge.message
      || signed.payload.network !== challenge.ton_network || signed.payload.from !== wallet.address) {
      throw new Error("The TON wallet signed a different message.");
    }
    const { Address } = await import("@ton/core");
    if (Address.parse(signed.address).toRawString() !== Address.parse(wallet.address).toRawString()) {
      throw new Error("The TON wallet account changed. Connect again.");
    }
    signature = signed.signature;
    public_key = wallet.ui.account.publicKey;
    proof = {
      kind: "ton",
      address: signed.address,
      network: challenge.ton_network,
      timestamp: signed.timestamp,
      domain: signed.domain,
      payload: signed.payload.text,
    };
  } else throw new Error("Unsupported wallet.");
  return { challenge_id: challenge.id, signature, public_key, proof };
}
export async function signInWallet(chain: string, progress: (message: string) => void = () => {}, connector?: WalletConnector) {
  progress("Connecting wallet…");
  const wallet = await connectWallet(walletNetwork(chain), connector);
  const challenge = await request<WalletChallenge>("/session/challenge", "", { chain, address: wallet.address });
  progress("Confirm sign-in in your wallet…");
  const proof = await walletProof(wallet, challenge, chain, chain === "ethereum" ? evmNetwork.chainId : undefined);
  progress("Signing in…");
  return request<Session>("/session/proof", "", proof);
}
export async function bindWallet(token: string, chain: string, progress: (message: string) => void = () => {}) {
  progress("Connecting wallet…");
  const wallet = await connectWallet(walletNetwork(chain));
  const challenge = await request<WalletChallenge>("/wallet/challenge", token, { chain, address: wallet.address });
  progress("Confirm wallet ownership…");
  const proof = await walletProof(wallet, challenge, chain, chain === "ethereum" ? evmNetwork.chainId : undefined);
  progress("Verifying wallet…");
  return request<{ address: string }>("/wallet/proof", token, proof);
}
export async function proveWalletOwnership(token: string, network: string, progress: (message: string) => void = () => {}, connector?: WalletConnector) {
  const chainId = network === "ethereum" ? evmNetwork.chainId : chainIdForNetwork(network);
  if (network !== "everscale" && chainId === null
    && !["near", "tron", "solana", "sui", "aptos", "ton"].includes(network)) {
    throw new Error("Wallet ownership proof is unavailable for this network.");
  }
  progress("Connecting wallet…");
  const wallet = await connectWallet(network === "ethereum" ? walletNetwork("ethereum") : network, connector);
  const challenge = await request<WalletChallenge>("/wallet/challenge", token, { chain: network, address: wallet.address });
  progress("Confirm wallet ownership…");
  const proof = await walletProof(wallet, challenge, network, chainId ?? undefined);
  progress("Verifying wallet…");
  return request<{ chain: string; address: string; verified: boolean }>("/wallet/proof", token, proof);
}
export async function getWalletCustody(token: string, network: string, address: string): Promise<WalletCustodyPreference> {
  const query = new URLSearchParams({ network, address });
  return request(`/wallet/custody?${query}`, token);
}
export async function setWalletCustody(token: string, network: string, address: string, custodial: boolean): Promise<WalletCustodyPreference> {
  return request("/wallet/custody", token, { network, address, custodial }, undefined, "PUT");
}
/** Persist a studio image for all wallets verified on this OTC account. */
export async function setAvatar(token: string, avatar: string) {
  return request<{ avatar: string; wallets: VerifiedWallet[] }>("/avatar", token, { avatar });
}
const nearRedirectKey = "pay3flow.otc.near-redirect";

function rememberNearRedirect(attempt: Attempt): string {
  sessionStorage.setItem(nearRedirectKey, attempt.id);
  const callback = new URL(window.location.href);
  callback.searchParams.set("pay3flow_execution", attempt.id);
  return callback.toString();
}

export async function recoverNearOtcReference(token: string, attempts: Attempt[]): Promise<boolean> {
  const id = sessionStorage.getItem(nearRedirectKey);
  const attempt = attempts.find(item => item.id === id);
  if (!attempt) return false;
  const referenceKey = `pay3flow.otc.reference.${attempt.id}`;
  const callback = new URL(window.location.href);
  const returned = callback.searchParams.get("pay3flow_execution") === attempt.id;
  if (returned) {
    const hash = callback.searchParams.get("transactionHashes");
    if (hash && /^[1-9A-HJ-NP-Za-km-z]{32,44}$/.test(hash)) {
      sessionStorage.setItem(referenceKey, hash);
    }
    for (const key of ["pay3flow_execution", "transactionHashes", "errorCode", "errorMessage"]) {
      callback.searchParams.delete(key);
    }
    history.replaceState(history.state, "", callback);
  }
  const reference = sessionStorage.getItem(referenceKey);
  if (attempt.state !== "prepared" || (returned && !reference)) {
    sessionStorage.removeItem(nearRedirectKey);
    return false;
  }
  if (!reference) return false;
  await request(attempt.instructions.submit_path || `/p2p/attempts/${attempt.id}/reference`, token, { reference });
  sessionStorage.removeItem(nearRedirectKey);
  return true;
}

/** Called once after a durable handoff; an exception leaves the attempt unknown. */
export async function sendAttempt(token: string, attempt: Attempt, beforeSend?: () => void): Promise<void> {
  if (attempt.instructions.source_asset) {
    await sendCrossNetworkAttempt(token, attempt);
    return;
  }
  if (attempt.instructions.escrow) {
    const { everSigningAvailable } = await import("./escrow");
    const current = await request<import("./escrow").Escrow>(`/trades/${attempt.instructions.trade_id}/escrow`, token);
    if (!everSigningAvailable(current)) throw new Error("USDT escrow is unavailable or the final 30-minute settlement window has started.");
  }
  const leg = attempt.instructions.leg;
  // The signed handoff carries its own network: the desk and peer settlement can sit on different chains.
  const call = attempt.instructions.call;
  if (!call?.family) throw new Error("The payment instructions are incomplete");
  const net = call.chain_id ? evmNetworkFor(call.chain_id) : null;
  const wallet = await connectWallet(walletNetwork(leg.chain, net || undefined));
  let sameSender = sameWalletAddress(wallet.family, wallet.address, leg.sender);
  if (!sameSender && call.family === "ton") {
    try {
      const { Address } = await import("@ton/core");
      sameSender = Address.parse(wallet.address).toRawString() === Address.parse(leg.sender).toRawString();
    } catch { /* fall through to the mismatch error */ }
  }
  if (!sameSender) throw new Error("Connected wallet differs from the booked sender. Reconcile this saved attempt before sending.");
  let reference: string;
  if (call.family === "evm") {
    if (wallet.family !== "evm") throw new Error("Select an EVM wallet for this transfer.");
    if (!net) throw new Error("The EVM payment network is missing.");
    if (wallet.chainId !== net.chainId) throw new Error(`Switch to ${net.label}.`);
    const { sendTransaction } = await import("@wagmi/core");
    const nonce = BigInt(call.nonce!);
    if (nonce > BigInt(Number.MAX_SAFE_INTEGER)) throw new Error("Wallet nonce cannot be represented safely.");
    try {
      beforeSend?.();
      reference = await sendTransaction(wallet.config as Parameters<typeof sendTransaction>[0], { chainId: net.chainId, account: wallet.address, to: call.to as `0x${string}`, data: call.data as `0x${string}`, value: 0n, nonce: Number(nonce) });
    } catch (error) {
      const message = walletErrorMessage(error, "");
      if (/insufficient|balance|revert/i.test(message)) throw new Error("Недостаточно USDT в сети EVM для отправки этой суммы");
      throw walletError(error, "The EVM wallet did not send the transfer. Try again.");
    }
  } else if (call.family === "everscale") {
    if (wallet.family !== "everscale") throw new Error("Select an EVER Wallet for this transfer.");
    const state = await wallet.provider.request({ method: "getProviderState" });
    if (state.selectedConnection !== "mainnet") throw new Error("Switch EVER Wallet to Everscale mainnet.");
    if (attempt.instructions.escrow) {
      const { everSigningAvailable } = await import("./escrow");
      const current = await request<import("./escrow").Escrow>(`/trades/${attempt.instructions.trade_id}/escrow`, token);
      if (!everSigningAvailable(current)) throw new Error("USDT escrow is unavailable or the final 30-minute settlement window has started.");
    }
    // A deposit into a temporary wallet that is not deployed yet must be
    // non-bounceable, otherwise the network returns it to this wallet.
    const bounce = call.bounce !== false;
    let result: { transaction: { id: { hash: string } } };
    try {
      beforeSend?.();
      result = await wallet.provider.request({ method: "sendMessage", params: { sender: leg.sender, recipient: leg.recipient, amount: leg.transfer_amount, bounce } });
    } catch (error) {
      throw walletError(error, "EVER Wallet did not send the transfer. Try again.");
    }
    reference = result.transaction.id.hash;
  } else {
    const { executeOtcTransfer } = await import("$lib/wallet-execution");
    beforeSend?.();
    reference = await executeOtcTransfer(call, wallet, call.family === "near" ? rememberNearRedirect(attempt) : undefined);
  }
  // Keep the original result available if the reference POST response is lost.
  sessionStorage.setItem(`pay3flow.otc.reference.${attempt.id}`, reference);
  await request(attempt.instructions.submit_path || `/attempts/${attempt.id}/reference`, token, { reference });
}

async function sendCrossNetworkAttempt(token: string, attempt: Attempt) {
  const instructions = attempt.instructions;
  const network = instructions.source_network;
  if (!network || !instructions.source_asset || !instructions.source_amount
    || !instructions.source_address || !instructions.token_contract
    || !instructions.deposit_address || !instructions.destination_asset
    || !instructions.recipient || !instructions.quote_expires_at) {
    throw new Error("The cross-network payment instructions are incomplete");
  }
  const wallet = await connectWallet(walletNetwork(network, p2pNetwork));
  if (!sameWalletAddress(wallet.family, wallet.address, instructions.source_address)) {
    throw new Error("Connected wallet differs from the wallet used for this quote. Prepare a new quote.");
  }
  const execution: RouteExecution = {
    id: attempt.id,
    route_id: `otc:${instructions.trade_id || ""}`,
    provider: "near-intents",
    status: "awaiting_signature",
    from_asset: instructions.source_asset,
    to_asset: instructions.destination_asset,
    input_amount: instructions.source_amount,
    expected_output: instructions.expected_output,
    expected_fee: instructions.expected_fee,
    source_address: instructions.source_address,
    recipient: instructions.recipient,
    action: {
      kind: "near_deposit",
      network,
      asset: instructions.source_asset,
      amount: instructions.source_amount,
      deposit_address: instructions.deposit_address,
      deposit_memo: instructions.deposit_memo,
      asset_id: instructions.source_asset_id || "",
      decimals: instructions.source_decimals,
      token_contract: instructions.token_contract,
      expected_output: instructions.expected_output,
    },
    quote_expires_at: instructions.quote_expires_at,
    updated_at: new Date().toISOString(),
  };
  const { prepareWalletAction } = await import("$lib/wallet-execution");
  const prepared = await prepareWalletAction(execution, wallet);
  if (network === "near") rememberNearRedirect(attempt);
  const submission = await prepared.submit();
  if (submission.kind !== "transaction_hash") throw new Error("The wallet did not return a transaction reference");
  sessionStorage.setItem(`pay3flow.otc.reference.${attempt.id}`, submission.reference);
  await request(attempt.instructions.submit_path || `/attempts/${attempt.id}/reference`, token, { reference: submission.reference });
}
