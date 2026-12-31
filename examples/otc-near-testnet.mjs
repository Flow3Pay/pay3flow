// Read-only replay of a public OTC testnet result. No wallet or dependencies.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { rpc, view } from "../otc/contracts/near/test/rpc.mjs";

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

function args(tx, method) {
  const [action] = tx.transaction.actions;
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
const token = await command(trade.usdtPayout, "progress");
const settlement = await command(trade.settlement, "progress");
const phase = async block => (await view(escrow, "order", { id: paymentId }, block)).phase;
assert.equal(await phase(native.block), "PayingNear");
assert.equal(await phase(token.block), "Paying");
assert.equal(await phase(settlement.block), "PayingCosts");
const near = async block_id => BigInt((await rpc("query", {
  request_type: "view_account", account_id: buyer, block_id,
})).amount);
const usdt = async block => BigInt(await view(withdrawal.token, "ft_balance_of", { account_id: seller }, block));
const receivedNear = await near(token.block) - await near(native.block);
const receivedUsdt = await usdt(settlement.block) - await usdt(token.block);
assert.equal(receivedNear, BigInt(terms.ever));
assert.equal(receivedUsdt, BigInt(terms.net));
assert.equal(String(receivedNear), trade.buyerReceivedYoctoNEAR);
assert.equal(String(receivedUsdt), trade.sellerReceivedMicroUSDT);
console.log(paymentId, order.phase, buyer, "+", String(receivedNear), "yoctoNEAR",
  seller, "+", String(receivedUsdt), "micro-USDT");
