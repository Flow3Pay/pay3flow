// Run from the repository root after building the release Wasm. Each call
// gets fresh linear memory, persistent storage and a mock NEAR receipt.
import { createHash, verify } from 'node:crypto'
import { message } from './otc-intents-message.mjs'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'

const fee_recipient = 'fees.near'
let vault = "example.near"
let wasm
let storage
let blockTime = 100n
const ONE = 10n ** 24n
let balance = ONE
let fee_bps = 300
let max_price = "500000"
const asBytes = n => Buffer.from(n.toString(16).padStart(32,'0'),'hex').reverse()

function call(method, args, caller = vault, result = undefined, deposit = 0n) {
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
    account_balance: p => write(p, asBytes(balance)),
    storage_usage: () => 1000n,
    promise_batch_action_transfer: (idx,p) => calls.push({to:receivers[idx], amount:read(16,p)}),
    block_timestamp: () => blockTime * 1_000_000_000n,
    input: r => reg.set(r, Buffer.from(JSON.stringify(args))),
    attached_deposit: p => write(p, asBytes(deposit)),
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
const load = mode => new WebAssembly.Module(readFileSync("otc/contracts/near/target/otc-"+mode+".wasm"))
const modules = { direct: load("direct"), swap: load("swap") }
for (const method of ["sell_near", "registration", "near_paid"]) {
  assert.ok(!WebAssembly.Module.exports(modules.direct).some(e => e.name === method))
}
function start(mode, contract = modules[mode]) {
  vault = mode === "direct" ? direct : swap
  wasm = contract
  storage = new Map()
  blockTime = 1798654000n
  call("new",mode === "direct" ? {swap,fee_recipient,costs_recipient:"costs.near",execution:"1000",fee_bps,fuel:{minimum:String(ONE),target:String(ONE+ONE/10n),max_price}} : {escrow:direct})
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
  assert.throws(()=>cmd("register",{registration}))
  assert.throws(()=>cmd("register",{registration:{...registration,payer:"server.near"}}))
  cmd("register",{id:wallet,registration:{...registration,order:"2".repeat(36),id:wallet,payer:seller,payee,network,buy:false}})
  assert.throws(()=>cmd("lock",{terms}))
  const amount = String(5501000 + Number(net) * fee_bps / 10000)
  const deposit = {sender_id:"intents.near",amount,msg:message(registration,amount)}
  assert.throws(()=>call("ft_on_transfer",deposit,"other.near"))
  assert.throws(()=>call("ft_on_transfer",{...deposit,amount:"5655499"},token))
  assert.equal(call("ft_on_transfer",deposit,token),"0")
  assert.throws(()=>call("ft_on_transfer",deposit,token))
  assert.throws(()=>cmd("register",{registration:{...registration,payer:"server.near"}}))
  cmd("register",{registration})
  cmd("register",{registration})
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
if (process.argv.includes("--testnet")) {
  start("direct", load("direct-testnet"))
  const seller = "seller.testnet", payer = "buyer.testnet", network = "near"
  const target = "2".repeat(36), budget = "5500000", gross = "5655500"
  const amount = ONE / 20n, ever = String(amount), symbol = "USDT"
  const sell = deposit => call("sell_near", {order:target, net}, seller, undefined, deposit)
  assert.throws(() => sell(0n))
  sell(amount)
  assert.throws(() => sell(amount))
  assert.equal(call("registration", {id:target}).ever, ever)
  id = "payment.testnet"
  const registration = {order:"1".repeat(36), id, target, network, buy:true, symbol, net,
    ever, payer, payee:payer, gross, budget}
  assert.throws(() => cmd("register", {registration}))
  const sender_id = process.env.OTC_TESTNET_INTENTS || "otc-intents.testnet"
  const usdt = process.env.OTC_TESTNET_USDT || "otc-usdt.testnet"
  call("ft_on_transfer", {sender_id, amount:gross, msg:message(registration,gross)}, usdt)
  assert.throws(() => cmd("register", {registration:{...registration,target:null}}))
  cmd("register", {registration})
  const mirror = {wallet:target, deposit:"sale", payer:seller, payee:seller, network, net, ever, output:budget}
  const terms = {net, ever, network, symbol, payer, budget, ever_payee:payer, deposit:"buy", mirror}
  for (const change of [{ever:"1"}, {payee:payer}, {payer:"other.testnet"}]) {
    assert.throws(() => cmd("lock", {terms:{...terms,mirror:{...mirror,...change}}}))
  }
  cmd("lock", {terms})
  for (const success of [false, true]) {
    assert.equal(phase(), "Matched")
    const [payment, callback] = cmd("release")
    assert.deepEqual(payment, {to:payer, amount:asBytes(amount)})
    assert.equal(callback.method, "near_paid")
    assert.throws(() => cmd("release"))
    assert.throws(() => cmd("progress"))
    assert.throws(() => call("near_paid", {id}, seller))
    call("near_paid", {id}, vault, success ? undefined : false)
  }
  assert.equal(phase(), "PayoutDue")
  assert.throws(() => cmd("release"))
  assert.throws(() => call("near_paid", {id}))
  const [, payout] = cmd("progress")
  assert.equal(payout.to, usdt)
  assert.deepEqual(payout.args, {receiver_id:seller, amount:net})
  paid()
  assert.equal(phase(), "FeeDue")
  console.log("Testnet NEAR order, targeted mirror, native retry and payout isolation passed")
}

prepare("near","seller.near")
assert.equal(phase(),"Matched")
assert.throws(()=>cmd("progress"))
cmd("release",{receipt:"hash3"})
transfer("seller.near",net,true)
assert.equal(phase(),"PayoutDue")
transfer("seller.near",net)
transfer(fee_recipient,"54500",true)
transfer(fee_recipient,"54500")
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
  transfer(fee_recipient,"54500")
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

const fuel = () => call("fuel_status",{}).fuel
const {quoteRequest,quote,signature,timestamp} = JSON.parse(readFileSync("experiments/fixtures/signed-gas.json"))
const {depositMode,appFees,insured,confidentiality,...request} = quoteRequest
const fields = {...request,...quote,timestamp}
const refill = payee => cmd("refuel",{id:"USDT",payee,quote:{fields,signature}})
const step = () => cmd("fuel_step",{id:quote.depositAddress})
const callback = result => call("fuel_result",{id:quote.depositAddress},direct,result)
max_price="3000000"
fee_bps=600
for (const payee of [direct,swap]) {
  prepare("near","seller.near")
  assert.equal(fuel().usdt,"0")
  assert.throws(()=>refill(payee))
  cmd("release",{receipt:"hash6"})
  transfer("seller.near",net)
  assert.throws(()=>refill(payee))
  cmd("progress")
  assert.equal(fuel().usdt,"309000")
  assert.throws(()=>refill("attacker.near"))
  balance=2n*ONE
  assert.throws(()=>refill(direct))
  balance=ONE
  assert.equal(call("fuel_status",{}).liquid,String(ONE-10n**22n))
  const [reserve]=refill(payee)
  assert.throws(()=>refill(payee))
  const original=storage
  start("swap")
  if (payee === swap) {
    balance=2n*ONE
    assert.throws(()=>call("reserve",reserve.args,direct))
    balance=ONE
  }
  const book = target => call("reserve",{...reserve.args,target},direct)
  for (const override of [{budget:"1"},{recipient:"server.near"},{network:"solana"},{refund:true}]) {
    assert.throws(()=>book({...reserve.args.target,...override}))
  }
  const route=book(reserve.args.target)
  assert.throws(()=>book(reserve.args.target))
  vault=direct
  wasm=modules.direct
  storage=original
  call("fuel_reserved",{id:"USDT"},direct,route)
  assert.throws(()=>cmd("fuel_step",{id:"wrong"}))
  assert.equal(step()[1].args.receiver_id,quote.depositAddress)
  assert.throws(step)
  callback(false)
  assert.throws(step)
  assert.equal(fuel().usdt,"309000")
  blockTime+=301n
  assert.equal(step()[1].args.amount,quote.amountIn)
  callback()
  assert.equal(fuel().usdt,String(309000-Number(quote.amountIn)))
  assert.throws(()=>refill(payee))
  const awaiting = storage
  const recover = () => cmd("recover_fuel",{id:quote.depositAddress})
  const [withdraw] = recover()
  assert.equal(withdraw.args.token,token)
  assert.equal(withdraw.args.amount,quote.amountIn)
  callback("0")
  assert.equal(fuel().job.step,"Awaiting")
  blockTime+=301n
  recover()
  callback(quote.amountIn)
  assert.equal(fuel().usdt,"309000")
  assert.equal(fuel().job,null)
  assert.throws(recover)
  storage=awaiting
  assert.equal(step()[0].method,"ft_withdraw")
  callback("0")
  blockTime+=301n
  assert.equal(step()[0].method,"ft_withdraw")
  callback(quote.amountOut)
  assert.equal(step()[0].method,"near_withdraw")
  callback(false)
  blockTime+=301n
  assert.equal(step()[0].method,"near_withdraw")
  callback()
  if(payee===swap) {
    assert.deepEqual(step()[0],{to:swap,amount:asBytes(BigInt(quote.amountOut))})
    callback(false)
    blockTime+=301n
    assert.equal(step()[0].to,swap)
    callback()
  }
  assert.equal(fuel().job,null)
  assert.throws(step)
  console.log(payee,"earned-fee isolation, signed refill, single debit, retries and destination passed")
}
