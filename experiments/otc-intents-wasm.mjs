// Run from the repository root after building the release Wasm. Each call
// gets fresh linear memory, persistent storage and a mock NEAR receipt.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'

const wasm = new WebAssembly.Module(readFileSync(
  'contracts/otc-intents/target/wasm32-unknown-unknown/release/otc_intents.wasm'
))
const vault = 'vault.near'
const observer = 'observer.near'
const fee_recipient = 'fee.near'
let storage = new Map()
let blockTime = 100n

function call(method, args, caller = observer, success = true) {
  const store = new Map(storage)
  const reg = new Map()
  const calls = []
  const receivers = []
  let output
  const read = (len, ptr) => Buffer.from(new Uint8Array(instance.exports.memory.buffer, Number(ptr), Number(len)))
  const write = (ptr, buf) => new Uint8Array(instance.exports.memory.buffer, Number(ptr), buf.length).set(buf)
  const key = (len, ptr) => read(len, ptr).toString('hex')
  function get(k, r) {
    if (!store.has(k)) return 0n
    reg.set(r, store.get(k))
    return 1n
  }
  function action(index, nl, np, al, ap, deposit) {
    calls.push({
      to: receivers[index], method: read(nl, np).toString(),
      args: JSON.parse(read(al, ap)), deposit: read(16, deposit).toString('hex')
    })
  }
  const env = {
    block_timestamp: () => blockTime * 1_000_000_000n,
    input: r => reg.set(r, Buffer.from(JSON.stringify(args))),
    attached_deposit: p => write(p, Buffer.alloc(16)),
    current_account_id: r => reg.set(r, Buffer.from(vault)),
    predecessor_account_id: r => reg.set(r, Buffer.from(caller)),
    register_len: r => BigInt(reg.get(r)?.length ?? -1),
    read_register: (r, p) => write(p, reg.get(r)),
    storage_read: (l, p, r) => get(key(l, p), r),
    storage_has_key: (l, p) => BigInt(store.has(key(l, p))),
    storage_write(l, p, vl, vp, r) {
      const present = get(key(l, p), r)
      store.set(key(l, p), read(vl, vp))
      return present
    },
    value_return: (l, p) => { output = JSON.parse(read(l, p)) },
    promise_batch_create: (l, p) => BigInt(receivers.push(read(l, p).toString()) - 1),
    promise_batch_then: (_, l, p) => env.promise_batch_create(l, p),
    promise_batch_action_function_call: action,
    promise_batch_action_function_call_weight: action,
    promise_result(_, r) { reg.set(r, Buffer.alloc(0)); return success ? 1n : 2n },
    promise_return() {}
  }
  const instance = new WebAssembly.Instance(wasm, {
    env: new Proxy(env, { get: (target, name) => target[name] ?? (() => assert.fail(name)) })
  })
  instance.exports[method]()
  storage = store
  return output ?? calls
}

const terms = {
  buy: true, symbol: 'USDT', network: 'near', asset: 'nep141:usdt.tether-token.near',
  token: 'usdt.tether-token.near', payer: 'payer.near', payee: 'ever-buyer',
  net: '5000000', gross: '5150000', budget: '5000000', ever: '1000000000', supplement: '0'
}
const id = 'bid.near'
const seller = 'ever-deposit'
const checkTransfer = (calls, receiver_id, amount) => {
  assert.deepEqual(calls[0], {
    to: 'intents.near', method: 'mt_transfer', deposit: '01' + '00'.repeat(15),
    args: { receiver_id, token_id: terms.asset, amount, memo: id }
  })
  assert.equal(calls.length, 2)
  assert.equal(calls[1].to, vault)
  assert.equal(calls[1].method, 'resolved')
  assert.deepEqual(calls[1].args, { id })
}

assert.throws(() => call('new', { observer, fee_recipient }), WebAssembly.RuntimeError)
call('new', { observer, fee_recipient }, vault)
assert.deepEqual(call('config', {}), { observer, fee_recipient, version: 1 })
assert.throws(() => call('open', { id, terms }, 'attacker.near'), WebAssembly.RuntimeError)
for (const [key, order] of [
  [id, terms],
  [seller, { ...terms, buy: false, payer: 'ever-seller', payee: 'seller.near', gross: '1050000000' }]
]) {
  call('open', { id: key, terms: order })
  call('credit', { id: key, payer: order.payer, payee: order.payee, received: order.gross })
  assert.equal(call('order', { id: key }).phase, 'Funded')
  assert.equal(call('order', { id: key }).opened_at, 100)
}
blockTime = 200n
call('pair', { id, seller })
for (const key of [id, seller]) assert.equal(call('order', { id: key }).matched_at, 200)
const dispatch = (receiver = 'quote.near') => call('dispatch', { id, refund: false, receiver })
checkTransfer(dispatch(), 'quote.near', terms.net)
assert.throws(() => call('resolved', { id }), WebAssembly.RuntimeError)
call('resolved', { id }, vault, false)
assert.throws(dispatch, WebAssembly.RuntimeError)
checkTransfer(dispatch('next.near'), 'next.near', terms.net)
call('resolved', { id }, vault)
assert.equal(call('order', { id }).phase, 'Sent')
const returned = amount => call('returned', { id, receiver: 'next.near', amount })
assert.throws(() => returned('1'), WebAssembly.RuntimeError)
returned(terms.net)
checkTransfer(dispatch('third.near'), 'third.near', terms.net)
call('resolved', { id }, vault)
assert.throws(() => returned(terms.net), WebAssembly.RuntimeError)
assert.throws(() => dispatch('fourth.near'), WebAssembly.RuntimeError)
checkTransfer(call('delivered', { id }), fee_recipient, '150000')
call('resolved', { id }, vault)
for (const key of [id, seller]) assert.equal(call('order', { id: key }).phase, 'Settled')
assert.throws(() => call('delivered', { id }), WebAssembly.RuntimeError)
console.log('Wasm escrow, callbacks, replay protection and 3% fee passed')
