// Run from the repository root after building the release Wasm. Each call
// gets fresh linear memory, persistent storage and a mock NEAR receipt.
import { createHash, verify } from 'node:crypto'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'

const fee_recipient = 'fees.near'
let vault = "example.near"
let wasm
let storage
let blockTime = 100n

function call(method, args, caller = vault, result = undefined) {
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
    ed25519_verify(sl, sp, ml, mp, kl, kp) {
      const key = Buffer.concat([Buffer.from("302a300506032b6570032100", "hex"),read(kl,kp)])
      return BigInt(verify(null,read(ml,mp),{key,format:"der",type:"spki"},read(sl,sp)))
    },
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

const direct = "example.near"
const swap = "swap.near"
const token = "usdt.tether-token.near"
const ever = "1000000000"
const net = "5150000"
const payer = "buyer.near"
let id
const buyer = "0:"+"1".repeat(64)
const seller = "0:"+"2".repeat(64)
const wallet = "0:"+"3".repeat(64)
const cmd = (op, extra={}) => call("command",{id,op,...extra})
const phase = () => call("order",{id}).phase
const paid = (success=true) => call("transferred",{id},vault,success?undefined:false)
const modules = Object.fromEntries(["direct","swap"].map(mode=>[mode,new WebAssembly.Module(readFileSync("contracts/otc-intents/target/otc-"+mode+".wasm"))]))
function start(mode) {
  vault = mode === "direct" ? direct : swap
  wasm = modules[mode]
  storage = new Map()
  blockTime = 1798654000n
  call("new",mode === "direct" ? {swap,fee_recipient,costs_recipient:"costs.near",execution:"1000"} : {escrow:direct})
}
function prepare(network,payee,refund=false,source="near",sender=payer) {
  id = source === "near" ? "deposit.near" : "11111111111111111111111111111111"
  start("direct")
  const order = "1".repeat(36)
  const budget = "5500000"
  const symbol = "USDT"
  const terms = {net,ever,network:source,symbol,payer:sender,budget,ever_payee:buyer,deposit:"hash",
    mirror:refund ? null : {net,ever,network,wallet,payer:seller,payee,deposit:"hash2",output:budget}}
  const registration = {order,id,network:source,buy:true,symbol,net,ever,payer:sender,payee:buyer,gross:"5655500",budget}
  assert.throws(()=>call("command",{op:"register",id,registration},"server.near"))
  cmd("register",{registration})
  assert.throws(()=>cmd("register",{registration:{...registration,payer:"server.near"}}))
  cmd("register",{id:wallet,registration:{...registration,order:"2".repeat(36),id:wallet,payer:seller,payee,network,buy:false}})
  assert.throws(()=>cmd("lock",{terms}))
  const deposit = {sender_id:"intents.near",amount:"5655500",msg:order}
  assert.throws(()=>call("ft_on_transfer",deposit,"other.near"))
  assert.throws(()=>call("ft_on_transfer",{...deposit,amount:"5655499"},token))
  assert.equal(call("ft_on_transfer",deposit,token),"0")
  assert.throws(()=>call("ft_on_transfer",deposit,token))
  assert.throws(()=>cmd("lock",{terms:{...terms,payer:"server.near"}}))
  if (!refund) assert.throws(()=>cmd("lock",{terms:{...terms,mirror:{...terms.mirror,payee:"server.near"}}}))
  cmd("lock",{terms})
  assert.throws(()=>cmd("lock",{terms}))
}
function transfer(recipient,amount,fail=false) {
  const actions = cmd("progress")
  assert.equal(actions[0].method,"storage_deposit")
  assert.equal(actions[1].to,token)
  assert.equal(actions[1].method,"ft_transfer")
  assert.deepEqual(actions[1].args,{receiver_id:recipient,amount})
  assert.throws(()=>cmd("progress"))
  assert.throws(()=>call("transferred",{id},"server.near"))
  paid(!fail)
}
prepare("near","seller.near")
assert.equal(phase(),"Matched")
assert.throws(()=>cmd("progress"))
cmd("release",{receipt:"hash3"})
transfer("seller.near",net,true)
assert.equal(phase(),"PayoutDue")
transfer("seller.near",net)
transfer(fee_recipient,"154500",true)
transfer(fee_recipient,"154500")
transfer("costs.near","351000")
assert.equal(phase(),"Settled")
assert.throws(()=>cmd("progress"))
prepare("near","seller.near",true)
transfer(payer,"5655500",true)
assert.equal(phase(),"RefundDue")
transfer(payer,"5655500")
assert.equal(phase(),"Refunded")
console.log("Direct escrow, credit isolation, fee, callback failures and refunds passed")

for (const [chain,network] of [["sol","solana"],["eth","ethereum"]]) {
  // Recorded 1Click quotes. No deposits or private keys are needed.
  const {quoteRequest,quote,signature,timestamp} = JSON.parse(readFileSync("experiments/fixtures/signed-"+chain+".json"))
  const {depositMode,appFees,insured,confidentiality,...request}=quoteRequest
  const fields={...request,...quote,timestamp}
  prepare(network,request.recipient)
  assert.equal(phase(),"Pricing")
  const [reserve]=cmd("route",{quote:{fields,signature}})
  assert.equal(reserve.to,swap)
  assert.equal(reserve.method,"reserve")
  const original = storage
  start("swap")
  const book=(args)=>call("reserve",args,direct)
  assert.throws(()=>call("reserve",reserve.args,"server.near"))
  assert.throws(()=>book({...reserve.args,quote:{fields:{...fields,depositAddress:"a".repeat(64)},signature}}))
  for (const overrides of [{recipient:"mallory.near"},{refund:true},{net:"1"},{budget:"1"},{symbol:"USDC"}]) {
    assert.throws(()=>book({...reserve.args,target:{...reserve.args.target,...overrides}}))
  }
  const route=book(reserve.args)
  assert.throws(()=>book(reserve.args))
  assert.equal(route.account,quote.depositAddress)
  vault=direct
  wasm=modules.direct
  storage=original
  call("reserved",{id},vault,route)
  assert.equal(phase(),"Matched")
  cmd("release",{receipt:"hash4"})
  transfer(quote.depositAddress,quote.amountIn)
  assert.equal(phase(),"Bridging")
  cmd("delivered",{receipt:"hash5"})
  transfer(fee_recipient,"154500")
  transfer("costs.near",String(5501000-Number(quote.amountIn)))
  assert.equal(phase(),"Settled")
  console.log(network,"signed quote verification, tamper resistance and delivery passed")
}

// An unavailable solver can be retried or cancelled before EVER is released.
prepare("solana","7cuUHfeapsxvtXWy2WsCPHpqrjXucV7A86ieYcDMzTjW")
cmd("route",{quote:{}})
call("reserved",{id},vault,false)
assert.equal(phase(),"Pricing")
assert.throws(()=>cmd("cancel_unfilled"))
blockTime+=1801n
cmd("cancel_unfilled")
assert.throws(()=>cmd("release",{receipt:"late"}))
transfer(payer,"5655500")
assert.equal(phase(),"Refunded")

// Return the entire credit to the original Solana wallet via EXACT_INPUT.
{
  const {quoteRequest,quote,signature,timestamp} = JSON.parse(readFileSync("experiments/fixtures/return-sol.json"))
  const {depositMode,appFees,insured,confidentiality,...request}=quoteRequest
  const fields={...request,...quote,timestamp}
  prepare("near","seller.near",true,"solana",request.recipient)
  const [reserve]=cmd("route",{quote:{fields,signature}})
  const original=storage
  start("swap")
  const target=reserve.args.target
  assert.equal(target.refund,true)
  for (const overrides of [{recipient:"attacker"},{budget:"5655501"},{refund:false}]) {
    assert.throws(()=>call("reserve",{...reserve.args,target:{...target,...overrides}},direct))
  }
  const route=call("reserve",reserve.args,direct)
  vault=direct
  wasm=modules.direct
  storage=original
  call("reserved",{id},vault,route)
  transfer(quote.depositAddress,quote.amountIn,true)
  transfer(quote.depositAddress,quote.amountIn)
  assert.equal(phase(),"Returning")
  assert.throws(()=>cmd("progress"))
  cmd("delivered",{receipt:"refundhash"})
  assert.equal(phase(),"Refunded")
  assert.throws(()=>cmd("progress"))
  console.log("Unfilled cancellation, signed Solana refund and failed transfer retry passed")
}
