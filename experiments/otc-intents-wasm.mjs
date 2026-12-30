// Run from the repository root after building the release Wasm. Each call
// gets fresh linear memory, persistent storage and a mock NEAR receipt.
import { createHash } from 'node:crypto'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'

const verifier = 'a'.repeat(64)
const canister = 'aaaaa-aa'
const fee_recipient = 'fees.near'
const vault = 'vault.near'
let wasm
let storage
let blockTime = 100n

function call(method, args, caller = verifier, result = undefined) {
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
    sha256(l, p, r) { reg.set(r, createHash('sha256').update(read(l, p)).digest()) },
    storage_remove(l, p, r) { const k = key(l, p); const present = get(k, r); store.delete(k); return present },
    promise_result(_, r) {
      reg.set(r, result === undefined ? Buffer.alloc(0) : Buffer.from(JSON.stringify(result)))
      return result === false ? 2n : 1n
    },
    panic_utf8(l, p) { throw Error(read(l, p).toString()) },
    promise_return() {}
  }
  const instance = new WebAssembly.Instance(wasm, {
    env: new Proxy(env, { get: (target, name) => target[name] ?? (() => assert.fail(name)) })
  })
  instance.exports[method]()
  storage = store
  return output ?? calls
}

function attest(method, args) {
  assert.throws(() => call(method, args, 'server.near'))
  return call(method, args, verifier)
}

const sol = 'nep141:sol-c800a4bd850783ccb82c2b2c7e84175443606352.omft.near'
const near = 'nep141:usdt.tether-token.near'
const id = '11111111111111111111111111111111'
const payee = 'Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB'
const net = '5000000'
const ever = '1000000000'
const phase = () => call('order', { id }).phase
const check = (calls, method, args) => {
  assert.equal(calls.length, 2)
  assert.equal(calls[0].to, 'intents.near')
  assert.equal(calls[0].method, method)
  assert.deepEqual(calls[0].args, args)
  assert.equal(calls[1].to, vault)
}

for (const swap of [false, true]) {
  const mode = swap ? 'swap' : 'direct'
  wasm = new WebAssembly.Module(readFileSync('contracts/otc-intents/target/otc-' + mode + '.wasm'))
  storage = new Map()
  blockTime = 100n
  const init = { verifier, canister, fee_recipient, liquidity_provider: swap ? 'maker.near' : null }
  assert.throws(() => call('new', init))
  assert.throws(() => call('new', { ...init, verifier: 'server.near' }, vault))
  call('new', init, vault)
  assert.deepEqual(call('config', {}), { ...init, version: 3, swap })
  const terms = {
    network: 'solana', symbol: 'USDT', net, ever, budget: '5025000',
    deposit: 'originTx', payer: 'EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v',
    ever_payee: '0:' + '1'.repeat(64),
    mirror: {
      network: swap ? 'near' : 'solana', net, ever, output: swap ? net : '5025000',
      wallet: '0:' + '2'.repeat(64), deposit: 'saleTx', payer: '0:' + '3'.repeat(64),
      payee: swap ? 'seller.near' : payee
    }
  }
  const route = swap ? null : {account:'4'.repeat(64), expires:500}
  if (!swap) assert.throws(() => call('lock', {id,terms,route:null}))
  const balance = attest('lock', { id, terms, route })
  check(balance,'mt_balance_of',{ account_id: vault, token_id: sol })
  assert.throws(() => call('checked', { id, debits: 0 }, 'server.near', '5175000'))
  call('checked', { id, debits: 0 }, vault, '5174999')
  assert.equal(phase(), 'Unconfirmed')
  call('progress', { id })
  call('checked', { id, debits: 0 }, vault, '5175000')
  assert.throws(() => call('lock', { id, terms }))
  const fill = { sender_id: 'solver.near', previous_owner_ids: ['solver.near'],
    token_ids: [near], amounts: [net], msg: id }
  assert.throws(() => call('mt_on_transfer', fill, 'server.near'))
  if (swap) {
    assert.equal(phase(), 'AwaitingFill')
    assert.throws(() => call('release', { id, receipt: 'proof', paid_at: 100 }))
    for (const wrong of [{ amounts: ['1'] }, { token_ids: [sol] }, { previous_owner_ids: ['other.near'] }]) {
      assert.throws(() => call('mt_on_transfer', { ...fill, ...wrong }, 'intents.near'))
    }
    assert.throws(() => call('cancel_unfilled', { id }))
    assert.deepEqual(call('mt_on_transfer', fill, 'intents.near'), ['0'])
    assert.throws(() => call('mt_on_transfer', fill, 'intents.near'))
    assert.throws(() => call('cancel_unfilled', { id }))
    call('transferred', { id }, vault, false)
    check(call('progress', { id }), 'mt_transfer', {
      receiver_id:'solver.near', token_id:sol, amount:terms.budget, memo:id
    })
    call('transferred', { id }, vault)
  } else {
    assert.throws(() => call('mt_on_transfer', fill, 'intents.near'))
  }
  assert.equal(phase(), 'Matched')
  const release = { id, receipt: 'proof', paid_at: 100 }
  assert.throws(() => call('release', { ...release, paid_at: 99 }))
  const payment = attest('release', release)
  assert.throws(() => call('release', release))
  assert.throws(() => call('progress', { id }))
  let fee
  if (swap) {
    check(payment, 'ft_withdraw', {token:near.slice(7),receiver_id:'seller.near',amount:net,memo:null,msg:null})
    assert.throws(() => call('withdrawn', { id }, vault, '1'))
    call('withdrawn', { id }, vault, '0')
    assert.deepEqual(call('progress', { id }), payment)
    fee = call('withdrawn', { id }, vault, terms.mirror.output)
  } else {
    check(payment, 'mt_transfer', {receiver_id:route.account,token_id:sol,amount:terms.mirror.output,memo:id})
    call('routed', {id}, vault, false)
    assert.equal(phase(), 'PayoutDue')
    assert.throws(() => call('route', {id,refund:false,route}))
    const fresh = {account:'5'.repeat(64),expires:500}
    assert.throws(() => call('route', {id,refund:true,route:fresh}))
    attest('route', {id,refund:false,route:fresh})
    call('routed', {id}, vault)
    assert.equal(phase(), 'Bridging')
    assert.throws(() => call('delivered', {id,receipt:'sellerTx',account:route.account}))
    fee = attest('delivered', { id, receipt:'sellerTx', account:fresh.account })
  }
  check(fee, 'mt_transfer', {receiver_id:fee_recipient, token_id:sol, amount:'150000', memo:id})
  call('transferred', { id }, vault, false)
  assert.deepEqual(call('progress', { id }), fee)
  call('transferred', { id }, vault)
  assert.equal(phase(), 'Settled')
  assert.throws(() => call('progress', { id }))
  const refund = { id: 'cancel.near', terms: { ...terms, network:'near', payer:'payer.near',
    deposit:'nextTx', mirror:null } }
  const read = attest('lock', refund)
  const returned = call('checked', read[1].args, vault, '5175000')
  check(returned, 'ft_withdraw', { token: near.slice(7), receiver_id:'payer.near',
    amount:'5175000', msg:null, memo:null })
  call('withdrawn', {id:refund.id}, vault, '5175000')
  assert.equal(call('order', {id:refund.id}).phase,'Refunded')
  if (swap) {
    const second = { ...terms, deposit:'anotherTx',
      mirror:{ ...terms.mirror, wallet:'0:' + '5'.repeat(64), deposit:'anotherSale' } }
    const next = { id:payee, terms:second }
    const checkBalance = attest('lock', next)
    call('checked', checkBalance[1].args, vault, '5175000')
    blockTime += 1800n
    assert.throws(() => call('mt_on_transfer', { ...fill, msg:payee }, 'intents.near'))
    attest('cancel_unfilled', { id:payee })
    const account = '6'.repeat(64)
    assert.throws(() => call('route', {id:payee,refund:true,route:{account,expires:1900}}))
    const calls = attest('route', {id:payee,refund:true,route:{account,expires:3000}})
    check(calls,'mt_transfer',{receiver_id:account,token_id:sol,amount:'5175000',memo:payee})
    assert.throws(() => call('mt_on_transfer', { ...fill, msg:payee }, 'intents.near'))
    call('routed', { id:payee }, vault)
    attest('delivered', { id:payee, receipt:'refundTx', account })
    assert.equal(call('order', {id:payee}).phase,'Refunded')
    const liquidity = { ...fill, msg:'liquidity', sender_id:'maker.near',
      previous_owner_ids:['maker.near'], amounts:['6000000'] }
    assert.throws(() => call('mt_on_transfer', { ...fill, msg:'liquidity' }, 'intents.near'))
    assert.deepEqual(call('mt_on_transfer', liquidity, 'intents.near'), ['0'])
    const third = { id: 'So11111111111111111111111111111111111111112',
      terms:{ ...terms, deposit:'fresh', mirror:{ ...terms.mirror, wallet:'0:' + '8'.repeat(64),deposit:'freshSale' } } }
    const ready = attest('lock', third)
    const auto = call('checked', ready[1].args, vault, '5175000')
    check(auto, 'mt_transfer', { receiver_id:'maker.near',token_id:sol,amount:'5025000',memo:third.id })
    assert.equal(call('liquidity', {asset:near}), '1000000')
    const take = { asset:near,amount:'1000000' }
    assert.throws(() => call('remove_liquidity', take, 'server.near'))
    assert.throws(() => call('remove_liquidity', { ...take, amount:'1000001' }, 'maker.near'))
    call('remove_liquidity', take, 'maker.near')
    call('removed', take, vault, false)
    assert.equal(call('liquidity', {asset:near}), '1000000')
    call('transferred', {id:third.id}, vault)
    assert.equal(call('order', {id:third.id}).phase, 'Matched')
  }
  console.log(mode, 'Wasm attestations, ledger settlement, retries, fee and refund passed')
}
