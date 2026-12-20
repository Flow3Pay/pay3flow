import test from "node:test";
import assert from "node:assert/strict";
import {
  p2pAction, p2pActive, p2pBothConfirmed, p2pCompatibleSources, p2pDefaultSourceAsset, p2pDirectAssetMatch, p2pKind, p2pLegActive, p2pLegAsset, p2pLegDone,
  p2pFeeStatus, p2pFormatUnits, p2pLegFailed, p2pOpenAttempt, p2pOverdue, p2pPaymentNetwork, p2pShortAddress, p2pStatus, p2pViewerLegs,
  type P2pDeal,
} from "../src/lib/otc/p2p.ts";

test("payment networks are restricted to routes for the exact destination token", () => {
  const sources = [
    { asset: "USDT@ethereum", asset_id: "eth-usdt", destination_asset_ids: ["eth-usdt", "near-usdt"] },
    { asset: "USDC@ethereum", asset_id: "eth-usdc", destination_asset_ids: ["near-usdt"] },
    { asset: "USDT@tron", asset_id: "tron-usdt", destination_asset_ids: ["sol-usdt"] },
  ];
  assert.deepEqual(p2pCompatibleSources(sources, "near-usdt"), [sources[0], sources[1]]);
  assert.deepEqual(p2pCompatibleSources(sources, "missing"), []);
  assert.equal(p2pDirectAssetMatch(sources[0], "USDT@ethereum", "eth-usdt", "ethereum"), true);
  assert.equal(p2pDirectAssetMatch(sources[0], "USDT@ethereum", "lookalike", "ethereum"), false);
  for (const network of [
    "base", "optimism", "bnb-smart-chain", "gnosis",
    "polygon-pos", "avalanche-c", "arbitrum-one",
  ]) {
    const asset = `USDT@${network}`;
    assert.equal(
      p2pDirectAssetMatch(
        { ...sources[0], asset, asset_id: `${network}-usdt` },
        asset,
        `${network}-usdt`,
        network,
      ),
      true,
    );
  }
  for (const network of ["sei", "ton", "solana", "near"]) {
    const asset = `USDT@${network}`;
    assert.equal(
      p2pDirectAssetMatch(
        { ...sources[0], asset, asset_id: `${network}-usdt` },
        asset,
        `${network}-usdt`,
        network,
      ),
      true,
    );
    assert.equal(p2pDirectAssetMatch(sources[0], asset, `${network}-usdt`, network), false);
  }
  assert.equal(p2pDirectAssetMatch(
    { ...sources[0], asset: "USDT@tron", asset_id: "tron-usdt" },
    "USDT@tron", "tron-usdt", "tron",
  ), false);
});

function deal(overrides: Partial<P2pDeal> = {}): P2pDeal {
  return {
    id: "deal-1", offer_id: "offer-1", state: "payment_pending", role: "taker",
    counterparty: "https://relay.example/actors/owner",
    terms: {
      direction: "sell", ever_amount: "100", usdt_amount: "11.889",
      ever_units: "100000000000", usdt_units: "11889000",
      usdt_payer: "0:buyer", usdt_payee: "0:seller",
      ever_payer: "0:seller", ever_payee: "0:buyer",
    },
    my_leg: "payment", counterparty_leg: "payout",
    my_ever: "0:buyer", counterparty_ever: "0:seller",
    my_confirmed: false, counterparty_confirmed: false,
    pay_by: "2099-01-01T00:00:00Z", payout_by: null,
    created_at: "2026-11-03T12:00:00Z", attempts: [],
    ...overrides,
  };
}

function attempt(state: string, kind = "payment") {
  return { id: `${kind}-${state}`, kind, state, instructions: {}, reference: null } as any;
}

/** A handoff the backend matched in a block the chain has not finalized yet. */
function deposited(kind = "payment") {
  return {
    ...attempt("confirming", kind), phase: "deposit_seen",
    deposit_seen_at: "2026-11-03T12:00:05Z",
  };
}

const sources = [
  { asset: "USDT@ethereum", symbol: "USDT", network: "ethereum", asset_id: "eth-usdt", destination_asset_ids: ["near-usdt", "eth-usdt"] },
  { asset: "USDT@tron", symbol: "USDT", network: "tron", asset_id: "tron-usdt", destination_asset_ids: ["near-usdt", "sol-usdt"] },
  { asset: "USDT@near", symbol: "USDT", network: "near", asset_id: "near-usdt", destination_asset_ids: [] },
];
const destinations = [
  { asset: "USDT@near", asset_id: "near-usdt" },
  { asset: "USDT@ethereum", asset_id: "eth-usdt" },
];

test("the deal modal never defaults to a source that cannot be routed", () => {
  const nearDeal = deal({
    terms: {
      ...deal().terms,
      stablecoin: "USDT",
      stablecoin_network: "near",
      stablecoin_asset_id: "near-usdt",
      payer_network: undefined,
      payer_asset_id: null,
    },
  });
  // Same-network NEAR is not a route: the fallback must be a routable source.
  assert.equal(p2pDefaultSourceAsset(nearDeal, sources, destinations), "USDT@ethereum");
  // The source the payer picked when accepting wins over everything.
  assert.equal(
    p2pDefaultSourceAsset(nearDeal, sources, destinations, "USDT@tron"),
    "USDT@ethereum",
  );
  // A stale preference that no longer routes is ignored.
  assert.equal(
    p2pDefaultSourceAsset(nearDeal, sources, destinations, "USDT@near"),
    "USDT@ethereum",
  );
  // The source booked with the deal is honoured without an in-memory pick.
  assert.equal(
    p2pDefaultSourceAsset(
      { ...nearDeal, terms: { ...nearDeal.terms, payer_network: "tron", payer_asset_id: "tron-usdt" } },
      sources,
      destinations,
    ),
    "USDT@ethereum",
  );
  // An EVM destination can still default to its own network.
  const evmDeal = deal({
    terms: {
      ...deal().terms,
      stablecoin: "USDT",
      stablecoin_network: "ethereum",
      stablecoin_asset_id: "eth-usdt",
      payer_network: undefined,
      payer_asset_id: null,
    },
  });
  assert.equal(p2pDefaultSourceAsset(evmDeal, sources, destinations), "USDT@ethereum");
  // No compatible source means no default at all.
  assert.equal(p2pDefaultSourceAsset(nearDeal, [], destinations), "");
  assert.equal(
    p2pDefaultSourceAsset({ ...nearDeal, terms: { ...nearDeal.terms, stablecoin_asset_id: "missing" } }, sources, []),
    "",
  );
});

test("each party confirms once and the payment payer waits for the counterparty", () => {
  assert.equal(p2pAction(deal()), "confirm");
  assert.equal(p2pAction(deal({ my_confirmed: true, counterparty_confirmed: false })), null);
  assert.equal(p2pAction(deal({ my_confirmed: true, counterparty_confirmed: true })), "send");
  assert.equal(p2pBothConfirmed(deal({ my_confirmed: true, counterparty_confirmed: true })), true);
});

test("the open leg follows the deal state and the viewer's side", () => {
  assert.equal(p2pKind(deal()), "payment");
  assert.equal(p2pKind(deal({ my_leg: "payout" })), null);
  assert.equal(p2pKind(deal({ state: "delivery_pending", my_leg: "payout" })), "payout");
  assert.equal(p2pKind(deal({ state: "delivery_pending", my_leg: "payment" })), null);
  assert.equal(p2pKind(deal({ state: "completed" })), null);
  const feePaid = attempt("verified", "fee");
  assert.equal(p2pAction(deal({
    state: "delivery_pending", my_leg: "payout", my_confirmed: true, counterparty_confirmed: true,
    fee_accrued: true, attempts: [feePaid],
  })), "send");
  assert.equal(p2pAction(deal({
    state: "delivery_pending", my_leg: "payout", my_confirmed: true, counterparty_confirmed: true,
    fee_accrued: true,
  })), null);
});

test("an unresolved attempt blocks another signature and a failed one retries", () => {
  const both = { my_confirmed: true, counterparty_confirmed: true };
  const prepared = deal({ ...both, attempts: [attempt("prepared")] });
  assert.equal(p2pAction(prepared), "send");
  assert.equal(p2pOpenAttempt(prepared, "payment")?.state, "prepared");
  assert.equal(p2pAction(deal({ ...both, attempts: [attempt("submitted")] })), null);
  assert.equal(p2pAction(deal({ ...both, attempts: [attempt("confirming")] })), null);
  assert.equal(p2pAction(deal({ ...both, attempts: [attempt("failed")] })), "retry");
  assert.equal(p2pLegFailed(deal({ ...both, attempts: [attempt("failed")] }), "payment"), true);
  assert.equal(p2pLegFailed(deal({ ...both, attempts: [attempt("prepared")] }), "payment"), false);
  // A verified leg is paid: the modal must not offer a second send.
  const verified = deal({ ...both, attempts: [attempt("verified")] });
  assert.equal(p2pLegDone(verified, "payment"), true);
  assert.equal(p2pAction(verified), null);
  const verifiedPayout = deal({
    ...both, state: "delivery_pending", my_leg: "payout", attempts: [attempt("verified", "payout")],
  });
  assert.equal(p2pLegDone(verifiedPayout, "payout"), true);
  assert.equal(p2pAction(verifiedPayout), null);
});

test("the deal status follows the open leg through signature, broadcast and finality", () => {
  const both = { my_confirmed: true, counterparty_confirmed: true };
  // The viewer pays: the status names the viewer's own handoff progress.
  assert.equal(p2pStatus(deal(both)).key, "payment_send");
  assert.equal(p2pStatus(deal({ ...both, attempts: [attempt("prepared")] })).key, "payment_prepare");
  assert.equal(p2pStatus(deal({ ...both, attempts: [attempt("submitted")] })).key, "payment_submitted");
  // Funds are only reported as arrived when the backend saw the exact transfer.
  assert.equal(p2pStatus(deal({ ...both, attempts: [attempt("confirming")] })).key, "payment_checking");
  assert.equal(p2pStatus(deal({ ...both, attempts: [deposited()] })).key, "payment_confirming");
  assert.equal(p2pStatus(deal({ ...both, attempts: [attempt("failed")] })).key, "payment_failed");
  // The counterparty pays. A broadcast or detected transfer is progress, not
  // "waiting for the counterparty".
  const payee = { ...both, my_leg: "payout" as const };
  assert.equal(p2pStatus(deal(payee)).key, "payment_wait");
  assert.equal(p2pStatus(deal({ ...payee, attempts: [attempt("prepared")] })).key, "payment_preparing");
  assert.equal(p2pStatus(deal({ ...payee, attempts: [attempt("submitted")] })).key, "payment_broadcast");
  assert.equal(p2pStatus(deal({ ...payee, attempts: [attempt("confirming")] })).key, "payment_checking");
  assert.equal(p2pStatus(deal({ ...payee, attempts: [deposited()] })).key, "payment_finalizing");
  // A deal-level phase is enough when the attempt does not carry one.
  assert.equal(p2pStatus(deal({ ...payee, phase: "payment_deposit_seen", attempts: [attempt("confirming")] })).key, "payment_finalizing");
  assert.equal(p2pStatus(deal({ ...payee, attempts: [attempt("failed")] })).key, "payment_failed_other");
});

test("payment leg status names the payment chain, not the settlement chain", () => {
  const both = { my_confirmed: true, counterparty_confirmed: true };
  const crossNetwork = deal({
    ...both,
    terms: {
      ...deal().terms,
      stablecoin: "USDT",
      stablecoin_network: "solana",
      payer_network: "ethereum",
    },
  });
  const sender = { ...crossNetwork, attempts: [deposited()] };
  assert.equal(p2pStatus(sender).key, "payment_confirming");
  assert.equal(p2pPaymentNetwork(sender), "ethereum");
  const payee = { ...crossNetwork, my_leg: "payout" as const, attempts: [deposited()] };
  assert.equal(p2pStatus(payee).key, "payment_finalizing");
  assert.equal(p2pPaymentNetwork(payee), "ethereum");
  // The attempt's own leg is authoritative when a route was started from another source.
  const routed = deal({
    ...both,
    terms: { ...crossNetwork.terms, payer_network: "solana" },
    attempts: [{
      ...deposited(),
      instructions: { leg: { chain: "base" }, source_network: "base", source_asset: "USDT@base" },
    }],
  });
  assert.equal(p2pPaymentNetwork(routed), "base");
  // Older attempts without leg metadata fall back to the booked payer network.
  const legacy = { ...crossNetwork, attempts: [{ ...deposited(), instructions: {} }] };
  assert.equal(p2pPaymentNetwork(legacy as P2pDeal), "ethereum");
  // Without any payer network recorded, the settlement network remains the fallback.
  const noPayer = deal({
    ...both,
    terms: { ...crossNetwork.terms, payer_network: undefined },
    attempts: [{ ...deposited(), instructions: {} }],
  });
  assert.equal(p2pPaymentNetwork(noPayer), "solana");
});

test("the payout leg reports delivery finality and temp-wallet forwarding", () => {
  const paid = { my_confirmed: true, counterparty_confirmed: true, state: "delivery_pending" };
  assert.equal(p2pStatus(deal({ ...paid, my_leg: "payout" })).key, "payout_send");
  assert.equal(p2pStatus(deal({ ...paid, my_leg: "payout", attempts: [attempt("submitted", "payout")] })).key, "payout_submitted");
  assert.equal(p2pStatus(deal({ ...paid, my_leg: "payout", attempts: [attempt("confirming", "payout")] })).key, "payout_checking");
  assert.equal(p2pStatus(deal({ ...paid, my_leg: "payout", attempts: [deposited("payout")] })).key, "payout_confirming");
  assert.equal(p2pStatus(deal({ ...paid, my_leg: "payment", attempts: [attempt("submitted", "payout")] })).key, "payout_broadcast");
  assert.equal(p2pStatus(deal({ ...paid, my_leg: "payment", attempts: [attempt("confirming", "payout")] })).key, "payout_checking");
  assert.equal(p2pStatus(deal({ ...paid, my_leg: "payment", attempts: [deposited("payout")] })).key, "payout_finalizing");
  assert.equal(p2pStatus(deal({ ...paid, my_leg: "payment", attempts: [attempt("verified", "payout")] })).key, "payout_delivered");
  // A payout routed through a deal temp wallet is verified but the deal keeps
  // settling while the worker forwards it.
  const temp = deal({
    ...paid, my_leg: "payment", attempts: [attempt("verified", "payout")],
    temp_wallets: [{ role: "ever", chain: "everscale", status: "active" }],
  });
  assert.equal(p2pStatus(temp).key, "payout_forwarding");
});

test("funded settlement phases suppress repeat transfers for both participants", () => {
  for (const my_leg of ["payment", "payout"] as const) {
    const active = deal({ my_leg, state: "delivery_pending", my_confirmed: true, counterparty_confirmed: true });
    for (const settlement_phase of ["intents_quote_retry", "intents_quote_over_budget", "intents_submitted", "intents_processing", "ever_pending", "ever_submitted", "stablecoin_pending"] as const) {
      const current = { ...active, settlement_phase };
      assert.equal(p2pAction(current), null);
      assert.deepEqual(p2pStatus(current), { key: settlement_phase, tone: "progress", leg: "payout" });
    }
    for (const settlement_phase of ["ever_failed", "ever_delayed", "ever_underfunded", "gas_delayed", "intents_review", "intents_refunded", "settlement_review"] as const) {
      const current = { ...active, settlement_phase };
      assert.equal(p2pAction(current), null);
      assert.equal(p2pStatus(current).tone, "error");
    }
    const processing = { ...active, state: "payment_pending", settlement_phase: "intents_processing" } as const;
    assert.equal(p2pAction(processing), null);
    assert.equal(p2pStatus(processing).leg, "payment");
    assert.equal(p2pStatus({ ...processing, state: "completed" }).key, "completed");
  }
});

test("confirmation, fee, and terminal phases have their own statuses", () => {
  assert.equal(p2pStatus(deal()).key, "confirm_self");
  assert.equal(p2pStatus(deal({ my_confirmed: true })).key, "confirm_counterparty");
  const both = { my_confirmed: true, counterparty_confirmed: true, state: "delivery_pending" };
  const fee = deal({
    ...both, my_leg: "payout", fee_accrued: true,
    terms: { ...deal().terms, fee_payer_actor: "actor-1" },
  });
  assert.equal(p2pStatus(fee, "actor-1").key, "fee_send");
  assert.equal(p2pStatus(fee, "actor-2").key, "fee_wait");
  assert.equal(p2pStatus({ ...fee, attempts: [attempt("confirming", "fee")] }, "actor-1").key, "fee_confirming");
  assert.equal(p2pStatus(deal({ state: "completed" })).key, "completed");
  assert.equal(p2pStatus(deal({ state: "expired" })).tone, "closed");
});

test("terminal deals do not render as active", () => {
  for (const state of ["completed", "expired", "cancelled"]) {
    assert.equal(p2pActive(deal({ state })), false);
    assert.equal(p2pAction(deal({ state })), null);
  }
  assert.equal(p2pActive(deal()), true);
  assert.equal(p2pActive(deal({ state: "delivery_pending" })), true);
});

test("leg visuals only mark the leg that is actually open", () => {
  const both = { my_confirmed: true, counterparty_confirmed: true };
  const payment = deal(both);
  assert.equal(p2pLegActive(payment, "payment"), true);
  assert.equal(p2pLegActive(payment, "payout"), false);
  assert.equal(p2pLegDone(payment, "payment"), false);

  const delivered = deal({ ...both, state: "delivery_pending" });
  assert.equal(p2pLegDone(delivered, "payment"), true);
  assert.equal(p2pLegActive(delivered, "payout"), false);

  const completed = deal({ ...both, state: "completed" });
  assert.equal(p2pLegDone(completed, "payment"), true);
  assert.equal(p2pLegDone(completed, "payout"), true);
});

test("the modal names the exact token each viewer sends and receives", () => {
  assert.equal(p2pLegAsset("payment"), "USDT");
  assert.equal(p2pLegAsset("payout"), "EVER");
  assert.deepEqual(p2pViewerLegs(deal()), {
    send: { asset: "USDT", amount: "11.889" },
    receive: { asset: "EVER", amount: "100" },
  });
  assert.deepEqual(p2pViewerLegs(deal({ my_leg: "payout" })), {
    send: { asset: "EVER", amount: "100" },
    receive: { asset: "USDT", amount: "11.889" },
  });
  assert.equal(p2pLegAsset("payment", "USDC"), "USDC");
  assert.deepEqual(p2pViewerLegs(deal({ terms: { ...deal().terms, stablecoin: "USDC" } })), {
    send: { asset: "USDC", amount: "11.889" },
    receive: { asset: "EVER", amount: "100" },
  });
  assert.deepEqual(p2pViewerLegs(deal({
    fee_policy: {
      version: "v1", rate: "0.03", floor: "0", basis_units: "11889000",
      fee_units: "356670", net_units: "11889000", precision: 6,
    },
  })), {
    send: { asset: "USDT", amount: "11.889" },
    receive: { asset: "EVER", amount: "100" },
  });
  assert.equal(p2pViewerLegs(deal({ my_leg: undefined })), null);
});

test("the payer funds the quoted deposit and the seller still receives the net", () => {
  const payer = deal({
    terms: { ...deal().terms, usdt_amount: "1", stablecoin: "USDC" },
    temp_wallets: [{ role: "usd_in", chain: "ethereum" }],
    fee_policy: {
      version: "v2", rate: "0.03", floor: "0", basis_units: "1000000", precision: 6,
      net_units: "1000000", fee_units: "530000", route_cost_units: "116123", gross_units: "1646123",
    },
  });
  assert.deepEqual(p2pViewerLegs(payer)?.send, { asset: "USDC", amount: "1.646123" });
  assert.deepEqual(p2pViewerLegs({ ...payer, my_leg: "payout" })?.receive, { asset: "USDC", amount: "1" });
  assert.equal(p2pViewerLegs({ ...payer, temp_wallets: [] })?.send.amount, "1");
});

test("late windows are visible without blocking a delivery retry", () => {
  const now = Date.parse("2026-11-03T12:00:00Z");
  assert.equal(p2pOverdue(deal({ pay_by: "2026-11-03T11:59:59Z" }), now), true);
  assert.equal(p2pOverdue(deal({ pay_by: "2099-01-01T00:00:00Z" }), now), false);
  const lateDelivery = deal({
    state: "delivery_pending", my_leg: "payout",
    my_confirmed: true, counterparty_confirmed: true,
    fee_accrued: true,
    attempts: [attempt("verified", "fee")],
    payout_by: "2026-11-03T11:00:00Z",
  });
  assert.equal(p2pOverdue(lateDelivery, now), true);
  assert.equal(p2pAction(lateDelivery), "send");
});

test("addresses stay readable in the modal", () => {
  assert.equal(p2pShortAddress("0:abcdef0123456789"), "0:abcd…6789");
  assert.equal(p2pShortAddress("short"), "short");
  assert.equal(p2pShortAddress(undefined), "");
});

test("fee collection status follows a verified fee attempt and formats exact USDT units", () => {
  const completed = deal({
    state: "completed",
    fee_accrued: true,
    fee_policy: {
      version: "v1", rate: "0.03", floor: "5", basis_units: "10000000",
      fee_units: "5000000", net_units: "10000000", precision: 6,
    },
  });
  assert.equal(p2pFeeStatus(completed), "accrued");
  assert.equal(p2pFeeStatus({ ...completed, attempts: [attempt("prepared", "fee")] }), "pending");
  assert.equal(p2pFeeStatus({ ...completed, attempts: [attempt("verified", "fee")] }), "collected");
  assert.equal(p2pFeeStatus({ ...completed, fee_collected: true }), "collected");
  // The backend collects a withheld fee before it releases the EVER payout.
  assert.equal(p2pFeeStatus({ ...completed, attempts: [attempt("verified", "payout")] }), "collected");
  assert.equal(p2pFormatUnits("5000000"), "5");
  assert.equal(p2pFormatUnits("1234567"), "1.234567");
  assert.equal(p2pFormatUnits("12x"), "");
});
