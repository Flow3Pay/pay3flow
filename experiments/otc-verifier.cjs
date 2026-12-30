// Run against PocketIC with its real threshold-key API and mocked HTTPS.
// See docs/otc-intents.md. This test never contacts a live chain.
const assert = require("node:assert/strict")
const { createHash, createPublicKey, verify } = require("node:crypto")
const { IDL } = require("@icp-sdk/core/candid")
const { PocketIc, PocketIcServer, SubnetStateType } = require("@dfinity/pic")
const bytes = value => Buffer.from(JSON.stringify(value))
const digest = value => createHash("sha256").update(value).digest()
const blob = IDL.Vec(IDL.Nat8)
const headers = IDL.Vec(IDL.Tuple(IDL.Text, IDL.Text))
const request = IDL.Record({ method: IDL.Text, headers, body: blob })
const response = IDL.Record({ status_code: IDL.Nat16, headers, body: blob, upgrade: IDL.Opt(IDL.Bool) })
const idlFactory = () => IDL.Service({
  activate: IDL.Func([], [IDL.Text], []),
  http_request: IDL.Func([request], [response], ["query"]),
  http_request_update: IDL.Func([request], [response], []),
})
const config = { direct: "direct.near", swap: "swap.near", access_sha256: digest("quota").toString("hex"),
  rpcs: Object.fromEntries(["near","solana","ethereum","everscale"].map(net =>
    [net, ["a","b"].map(name => `https://${name}.${net}.example.com`)])) }
const bid = { id:"deposit.near", order:"buyer", buy:true, vault:config.direct, network:"near",
  symbol:"USDT", net:"5000000", ever:"6000000", gross:"5150000", budget:"5000000",
  output:"5000000", payer:"alice.near", payee:"0:"+"a".repeat(64) }
const sale = { ...bid, id:"0:"+"b".repeat(64), buy:false, order:"seller", gross:"7000000",
  payer:"0:"+"c".repeat(64), payee:"seller.near" }
const terms = { network:bid.network, symbol:bid.symbol, payer:bid.payer, ever_payee:bid.payee, deposit:"hash",
  net:bid.net, ever:bid.ever, budget:bid.budget, mirror:{ wallet:sale.id, deposit:"d".repeat(64), payer:sale.payer,
    payee:sale.payee, network:sale.network, net:sale.net, ever:sale.ever, output:bid.output } }
const receipt = "e".repeat(64)
const internal = "f".repeat(64)
const timestamp = 2000000000
const asset = "nep141:usdt.tether-token.near"
const account = "4".repeat(64)
const sol = "nep141:sol-c800a4bd850783ccb82c2b2c7e84175443606352.omft.near"
const deadline = "2040-01-01T00:00:00.000Z"
function reply(call, bounced, op) {
  if (call.url.startsWith("https://1click.chaindefuser.com/v0/status?")) {
    if (call.url.endsWith("depositAddress="+account)) {
      const delivered = op === "delivered"
      return {status:delivered ? "SUCCESS" : "PENDING_DEPOSIT", quoteResponse:{
        quoteRequest:{dry:false,swapType:"EXACT_INPUT",depositMode:"SIMPLE",slippageTolerance:0,deadline,
          originAsset:sol,destinationAsset:sol,depositType:"INTENTS",recipientType:"DESTINATION_CHAIN",
          recipient:sale.payee,refundType:"INTENTS",refundTo:bid.vault,appFees:[],amount:bid.output},
        quote:{amountIn:bid.output,minAmountOut:bid.net,depositAddress:account,deadline,timeWhenInactive:deadline}},
        swapDetails: delivered ? {amountIn:bid.output,amountOut:bid.net,refundedAmount:"0",
          destinationChainTxHashes:[{hash:"solsig"}]} : {depositedAmount:null}}
    }
    assert.ok(call.url.endsWith("depositAddress="+bid.id))
    return { status:"SUCCESS", quoteResponse:{ quote:{depositAddress:bid.id}, quoteRequest:{
      originAsset:asset, destinationAsset:asset, depositType:"ORIGIN_CHAIN", recipientType:"INTENTS", recipient:bid.vault }},
      swapDetails:{ amountIn:bid.gross, amountOut:bid.gross, originChainTxHashes:[{hash:"hash"}] }}
  }
  const req = JSON.parse(Buffer.from(call.body))
  if (req.method === "getTransaction") {
    assert.equal(req.params[0],"solsig")
    assert.equal(req.params[1].commitment,"finalized")
    return {result:{slot:123,blockTime:timestamp,transaction:{signatures:["solsig"]},meta:{err:null,
      preTokenBalances:[],postTokenBalances:[{owner:sale.payee,mint:"Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB",
        uiTokenAmount:{amount:bid.net}}]}}}
  }
  if (req.method === "tx") {
    const args = bytes({ receiver_id:bid.id, amount:bid.gross }).toString("base64")
    return { result:{ final_execution_status:"FINAL", status:{ SuccessValue:"" }, transaction_outcome:{ block_hash:"block" },
      transaction:{ hash:"hash", signer_id:bid.payer, receiver_id:asset.slice(7),
        actions:[{ FunctionCall:{method_name:"ft_transfer",args} }] } }}
  }
  if (req.method === "block") return {result:{header:{ timestamp:String(timestamp)+"000000000" }}}
  const id = req.variables.id
  assert.ok([terms.mirror.deposit,receipt,internal].includes(id))
  const deposit = id === terms.mirror.deposit
  const tx = { in_msg:id, now:timestamp, status:3, aborted:false, compute:{ success:true }, action:{ success:true },
    account_addr:id === internal ? bid.payee : sale.id }
  if (id === receipt) tx.out_messages = [{ id:internal, src:sale.id, dst:bid.payee, value:bid.ever, bounced:false }]
  else {
    tx.in_message = { id, src:deposit ? sale.payer : sale.id, dst:tx.account_addr,
      value:deposit ? sale.gross : bid.ever, bounced:!deposit && bounced }
    tx.balance_delta = String(Number(tx.in_message.value)-10)
  }
  return { data:{ transactions:[tx] }}
}

async function run(pic) {
  const wasm = "contracts/otc-verifier/target/wasm32-unknown-unknown/release/otc_verifier.wasm"
  const arg = IDL.encode([IDL.Text],[JSON.stringify(config)])
  const { actor, canisterId } = await pic.setupCanister({ idlFactory, wasm, arg })
  const deferred = pic.createDeferredActor({ idlFactory, canisterId })
  const verifier = await actor.activate()
  assert.match(verifier,/^[0-9a-f]{64}$/)
  const publicKey = createPublicKey({key: Buffer.from("302a300506032b6570032100"+verifier,"hex"),format:"der",type:"spki"})
  async function post(data, count=0, bounced=false) {
    const body = bytes({verifier,id:bid.id,nonce:42,block:Buffer.alloc(32,1).toString("base64"),...data})
    const req = {method:"POST",headers:[["Authorization","Bearer quota"]],body}
    assert.deepEqual((await actor.http_request(req)).upgrade,[true])
    const finish = await deferred.http_request_update(req)
    let handled = 0
    for (let i=0; i<60 && handled<count; ++i) {
      await pic.tick()
      for (const call of await pic.getPendingHttpsOutcalls()) {
        await pic.mockPendingHttpsOutcall({ ...call, response:{type:"success",statusCode:200,headers:[],body:bytes(reply(call,bounced,data.op))} })
        handled++
      }
    }
    const result = JSON.parse(Buffer.from((await finish()).body))
    assert.equal(handled,count,JSON.stringify(result))
    if (result.transaction) {
      const raw = Buffer.from(result.transaction,"base64")
      const tx = raw.subarray(0,-65)
      assert.equal(raw.at(-65),0)
      assert.ok(verify(null,digest(tx),publicKey,raw.subarray(-64)))
      assert.equal(tx.subarray(4,68).toString(),verifier)
      assert.equal(tx.readBigUInt64LE(101),42n)
      assert.equal(tx.subarray(113,113+bid.vault.length).toString(),bid.vault)
      const index = 113 + bid.vault.length + 32
      assert.equal(tx.readUInt32LE(index),1)
      assert.equal(tx[index+4],2)
      assert.equal(tx.subarray(index+9,index+9+tx.readUInt32LE(index+5)).toString(),data.op)
      const offset = index+9+data.op.length
      const args = JSON.parse(tx.subarray(offset+4, offset+4+tx.readUInt32LE(offset)))
      assert.equal(args.id,bid.id)
      if (data.op === "lock") {
        assert.deepEqual(args.terms,terms)
        if (bid.vault === config.swap) assert.deepEqual(args.route,{account,expires:Date.parse(deadline)/1000-600})
        else assert.equal(args.route,null)
      }
      if (data.op === "delivered") assert.deepEqual(args,{id:bid.id,account,receipt:"solsig"})
      assert.deepEqual(tx.subarray(-16),Buffer.alloc(16))
    }
    return result
  }
  for (const registration of [bid,sale]) assert.deepEqual(await post({op:"register",registration,id:registration.id}),{ok:true})
  assert.ok((await post({op:"lock",terms:{...terms,ever_payee:sale.payer}})).error)
  const swap = bid.vault === config.swap
  assert.ok((await post({op:"lock",terms,account:swap ? account : null},swap ? 8 : 7)).transaction)
  assert.ok((await post({op:"ft_withdraw",terms})).error)
  assert.ok((await post({op:"release",terms,receipt},4,true)).error)
  assert.ok((await post({op:"release",terms,receipt},4)).transaction)
  if (swap) {
    const delivery = {op:"delivered",terms,account,refund:false}
    assert.ok((await post({...delivery,refund:true})).error)
    assert.ok((await post({...delivery,account:"5".repeat(64)})).error)
    assert.ok((await post(delivery,3)).transaction)
  }
  console.log("Verifier Wasm checked deposits, EVER and constrained NEAR calls for",bid.vault)
}
async function main() {
  const server = await PocketIcServer.start({binPath:process.env.POCKET_IC_BIN})
  try {
    const pic = await PocketIc.create(server.getUrl(),{fiduciary:{state:{type:SubnetStateType.New}}})
    try {
      await run(pic)
      Object.assign(bid,{vault:config.swap,target:sale.order,budget:"5025000",output:"5025000",gross:"5175000"})
      Object.assign(sale,{network:"solana",payee:"7cuUHfeapsxvtXWy2WsCPHpqrjXucV7A86ieYcDMzTjW"})
      terms.budget = bid.budget
      Object.assign(terms.mirror,{network:sale.network,payee:sale.payee,output:bid.output})
      await run(pic)
    } finally { await pic.tearDown() }
  } finally { await server.stop() }
}
main().catch(err=>{ console.error(err); process.exitCode=1 })
