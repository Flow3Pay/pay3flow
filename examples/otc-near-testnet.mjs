// Read-only replay of a public OTC testnet result. No wallet or dependencies.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { rpc, view } from "../otc/contracts/near/test/rpc.mjs";
import { verifyDefuse } from "../otc/contracts/near/test/defuse.mjs";

const file = process.argv[2] || new URL("../experiments/fixtures/near-testnet-order.json", import.meta.url);
const trade = JSON.parse(readFileSync(file, "utf8"));
const { escrow, seller, buyer, paymentId, sellerOrder } = trade;

async function transaction(tx_hash, sender_account_id = escrow) {
  const tx = await rpc("tx", { tx_hash, sender_account_id, wait_until: "FINAL" });
  assert.equal(tx.transaction.hash, tx_hash);
  assert.equal(tx.transaction.signer_id, sender_account_id);
  assert.equal(tx.final_execution_status, "FINAL");
  assert.ok(Object.hasOwn(tx.status, "SuccessValue"));
  for (const receipt of tx.receipts_outcome) assert.ok(!receipt.outcome.status.Failure);
  return tx;
}

function args(tx, method, index = 0) {
  const action = tx.transaction.actions[index];
  assert.equal(action.FunctionCall.method_name, method);
  return JSON.parse(Buffer.from(action.FunctionCall.args, "base64"));
}

async function command(hash, op) {
  const tx = await transaction(hash);
  assert.equal(tx.transaction.receiver_id, escrow);
  const data = args(tx, "command");
  assert.equal(data.op, op);
  assert.equal(data.id, paymentId);
  // The command runs in the first receipt. Transfers and callbacks execute later.
  return { data, block: tx.receipts_outcome[0].block_hash };
}

assert.equal((await rpc("status", [])).chain_id, "testnet");
const order = await view(escrow, "order", { id: paymentId });
assert.equal(order.phase, "Settled");
assert.equal(trade.phase, order.phase);
const { terms } = order;
assert.equal(terms.payer, buyer);
assert.equal(terms.ever_payee, buyer);
assert.equal(terms.mirror.payee, seller);
assert.equal(terms.mirror.wallet, sellerOrder);
assert.equal(terms.mirror.deposit, trade.sellTx);
assert.equal(terms.deposit, trade.deposit);

const sale = await transaction(trade.sellTx, seller);
assert.equal(sale.transaction.receiver_id, escrow);
assert.deepEqual(args(sale, "sell_near"), { order: sellerOrder, net: terms.net });
assert.equal(sale.transaction.actions[0].FunctionCall.deposit, terms.ever);
const funding = await transaction(trade.deposit, buyer);
assert.equal(funding.transaction.receiver_id, trade.intents.verifier);
const withdrawal = args(funding, "ft_withdraw");
assert.equal(withdrawal.receiver_id, escrow);

// Both registrations must have existed together before the match consumed them.
const publication = await command(trade.publication, "register");
const ask = await view(escrow, "registration", { id: sellerOrder }, publication.block);
const bid = await view(escrow, "registration", { id: paymentId }, publication.block);
assert.equal(ask.payer, seller);
assert.equal(ask.order, sellerOrder);
assert.equal(ask.buy, false);
assert.equal(bid.buy, true);
assert.equal(bid.payer, buyer);
assert.deepEqual(bid, publication.data.registration);
assert.equal(bid.order, trade.buyerOrder);
assert.equal(bid.target, ask.order);
assert.equal(bid.gross, withdrawal.amount);
assert.equal(bid.ever, ask.ever);
assert.equal(bid.net, ask.net);
assert.deepEqual((await command(trade.match, "lock")).data.terms, terms);

// Compare historical balances between successive commands, before any later trades.
const native = await command(trade.nearPayout, "release");
const payment = await command(trade.usdtPayout, "progress");
const settlement = await command(trade.settlement, "progress");
const phase = async block => (await view(escrow, "order", { id: paymentId }, block)).phase;
assert.equal(await phase(native.block), "PayingNear");
assert.equal(await phase(payment.block), "Paying");
assert.equal(await phase(settlement.block), "PayingCosts");
const near = async block_id => BigInt((await rpc("query", {
  request_type: "view_account", account_id: buyer, block_id,
})).amount);
const usdt = async block => BigInt(await view(withdrawal.token, "ft_balance_of", { account_id: seller }, block));
const receivedNear = await near(payment.block) - await near(native.block);
const receivedUsdt = await usdt(settlement.block) - await usdt(payment.block);
assert.equal(receivedNear, BigInt(terms.ever));
assert.equal(receivedUsdt, BigInt(terms.net));
assert.equal(String(receivedNear), trade.buyerReceivedYoctoNEAR);
assert.equal(String(receivedUsdt), trade.sellerReceivedMicroUSDT);
console.log(paymentId, order.phase, buyer, "+", String(receivedNear), "yoctoNEAR",
  seller, "+", String(receivedUsdt), "micro-USDT");

// The separate signed trade is settled entirely by the upstream Verifier.
const { verifier, relayer, deposit, sale: offer, mirror, execution } = trade.intents;
const wrap = await transaction(deposit, seller);
assert.equal(wrap.transaction.receiver_id, "wrap.testnet");
assert.deepEqual(args(wrap, "near_deposit"), {});
assert.equal(wrap.transaction.actions[0].FunctionCall.deposit, terms.ever);
assert.deepEqual(args(wrap, "ft_transfer_call", 1), { receiver_id: verifier, amount: terms.ever, msg: "" });

const first = await transaction(offer, seller);
const second = await transaction(mirror, buyer);
const match = await transaction(execution, relayer);
for (const tx of [first, second, match]) assert.equal(tx.transaction.receiver_id, verifier);
const { signed } = args(match, "execute_intents");
assert.equal(signed.length, 2);
assert.deepEqual(args(first, "simulate_intents").signed, [signed[0]]);
assert.deepEqual(args(second, "simulate_intents").signed, signed);
const simulation = tx => JSON.parse(Buffer.from(tx.status.SuccessValue, "base64"));
assert.equal(simulation(first).invariant_violated.error, "unmatched_deltas");
assert.ok(!simulation(second).invariant_violated);
const executedEvent = match.receipts_outcome[0].outcome.logs
  .filter(line => line.startsWith("EVENT_JSON:"))
  .map(line => JSON.parse(line.slice("EVENT_JSON:".length)))
  .find(event => event.standard === "dip4" && event.event === "intents_executed");
assert.deepEqual(executedEvent.data, simulation(second).intents_executed);
assert.deepEqual(executedEvent.data.map(entry => entry.account_id), [seller, buyer]);
const [sell, buy] = signed.map(({ payload }) => JSON.parse(payload));
assert.equal(sell.signer_id, seller);
assert.equal(buy.signer_id, buyer);
assert.equal(sell.verifying_contract, verifier);
assert.equal(buy.verifying_contract, verifier);
const token = withdrawal.token;
const memo = sell.intents[0].memo;
assert.ok(memo);
assert.deepEqual(sell.intents, [
  { intent: "token_diff", memo, diff: { "nep141:wrap.testnet": "-" + terms.ever, [`nep141:${token}`]: terms.net } },
  { intent: "ft_withdraw", token, receiver_id: seller, amount: terms.net },
]);
assert.deepEqual(buy.intents, [
  { intent: "token_diff", memo: "mirror:" + memo, diff: { "nep141:wrap.testnet": terms.ever, [`nep141:${token}`]: "-" + terms.net } },
  { intent: "native_withdraw", receiver_id: buyer, amount: terms.ever },
]);

const executed = match.receipts_outcome[0].block_hash;
const code = await rpc("query", { request_type: "view_code", account_id: verifier, block_id: executed });
verifyDefuse(Buffer.from(code.code_base64, "base64"));
let previous = 0;
for (const tx of [wrap, first, second]) {
  const { block_height, code_hash } = await rpc("query", {
    request_type: "view_account", account_id: verifier, block_id: tx.receipts_outcome[0].block_hash,
  });
  assert.equal(code_hash, code.hash);
  assert.ok(previous < block_height && block_height < code.block_height);
  previous = block_height;
}
// The relayer pays gas. Check balances at the actual payout receipts.
const payout = id => match.receipts_outcome.find(r => r.outcome.executor_id === id).block_hash;
assert.equal(await near(payout(buyer)) - await near(executed), receivedNear);
assert.equal(await usdt(payout(token)) - await usdt(executed), receivedUsdt);
console.log(verifier, "defuse/v0.4.2", execution, "both signed orders and payouts verified");
