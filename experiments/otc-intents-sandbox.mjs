// Run after scripts/build-otc-intents.sh. See docs/otc-intents.md for the
// pinned nearcore test token and sandbox. Uses only a fresh local chain.
import { message } from './otc-intents-message.mjs'
import assert from 'node:assert/strict'
import { execFileSync, spawn } from 'node:child_process'
import { createHash, randomUUID } from 'node:crypto'
import { once } from 'node:events'
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { createServer } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as delay } from 'node:timers/promises'

const require = createRequire(new URL('../pay3flow-svelte-frontend/package.json', import.meta.url))
const near = require('@near-js/transactions')
const fromNear = createRequire(require.resolve('@near-js/transactions'))
const { KeyPair } = fromNear('@near-js/crypto')
const { baseDecode } = fromNear('@near-js/utils')
const action = near.actionCreators
const binary = process.env.NEAR_SANDBOX_BIN_PATH || 'near-sandbox'
const ft = readFileSync(process.argv[2])
const defuse = readFileSync(process.argv[3])
const wnear = readFileSync(process.argv[4])
const ONE = 10n ** 24n
const hash = bytes => createHash('sha256').update(bytes).digest()
assert.equal(hash(wnear).toString('hex'), 'b72c26d390b23f4517d091a8aab06b0369d465356ec5fb337d5fda076da38ac0')
assert.equal(hash(ft).toString('hex'), 'b10ed11ac6d60698c6809ef7e96b578f2e5768354fe4b15d044843c2b6ab8a04')
assert.equal(hash(defuse).toString('hex'), 'f67f9559b3b512c52dfa11723a28b9119bcf773ac01780370d6409e5f1fb20e5')
const direct = 'example.near', swap = 'swap.near', token = 'usdt.tether-token.near'
const wasm = mode => readFileSync('contracts/otc-intents/target/otc-' + mode + '.wasm')
const home = mkdtempSync(join(tmpdir(), 'otc-near-'))
const read = file => JSON.parse(readFileSync(join(home, file)))
const local = '127.0.0.1'
let node, endpoint, owner
const commandKey = KeyPair.fromRandom('ed25519')

async function freePort() {
  const server = createServer().listen(0, local)
  await once(server, 'listening')
  const port = server.address().port
  server.close()
  return local + ':' + port
}

async function rpc(method, params) {
  const response = await fetch(endpoint, {
    method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ jsonrpc: '2.0', id: 1, method, params })
  })
  const { result, error } = await response.json()
  if (error) throw Error(JSON.stringify(error))
  return result
}

async function start() {
  execFileSync(binary, ['--home', home, 'init', '--fast'])
  owner = KeyPair.fromRandom('ed25519')
  const genesis = read('genesis.json')
  genesis.records.find(r => r.AccessKey?.account_id === 'near').AccessKey.public_key =
    owner.getPublicKey().toString()
  writeFileSync(join(home, 'genesis.json'), JSON.stringify(genesis))
  const config = read('config.json')
  config.telemetry.endpoints = []
  config.network.boot_nodes = ''
  writeFileSync(join(home, 'config.json'), JSON.stringify(config))
  const addr = await freePort()
  endpoint = 'http://' + addr
  node = spawn(binary, ['--home', home, 'run', '--rpc-addr', addr, '--network-addr', await freePort()], {
    stdio: ['ignore', 'ignore', 'inherit'],
    env: { ...process.env, RUST_LOG: 'error', RAYON_NUM_THREADS: '1', TOKIO_WORKER_THREADS: '2' }
  })
  for (let i = 0; i < 180; ++i) {
    if (node.exitCode !== null || node.signalCode) throw Error('Sandbox stopped during startup')
    const status = await rpc('status', []).catch(() => null)
    if (status?.sync_info.latest_block_height > 3) return
    await delay(250)
  }
  throw Error('Sandbox did not produce blocks')
}

async function send(signer, receiver, actions, key = owner) {
  const pk = key.getPublicKey()
  const access = await rpc('query', {
    request_type: 'view_access_key', finality: 'optimistic', account_id: signer, public_key: pk.toString()
  })
  const transaction = near.createTransaction(signer, pk, receiver, BigInt(access.nonce) + 1n,
    actions, baseDecode(access.block_hash))
  const { signature } = key.sign(hash(transaction.encode()))
  const signed = new near.SignedTransaction({
    transaction, signature: new near.Signature({ keyType: 0, data: signature })
  })
  const result = await rpc('broadcast_tx_commit', [Buffer.from(signed.encode()).toString('base64')])
  if (result.status.Failure) throw Error(JSON.stringify(result.status.Failure))
  return result.receipts_outcome.map(r => r.outcome.status.Failure).filter(Boolean)
}
async function view(account_id, method_name, args) {
  const response = await rpc('query', {
    request_type: 'call_function', finality: 'optimistic', account_id, method_name,
    args_base64: Buffer.from(JSON.stringify(args)).toString('base64')
  })
  return JSON.parse(Buffer.from(response.result))
}
const call = (method, args, deposit = 0n, gas = 160n) =>
  action.functionCall(method, args, gas * 10n ** 12n, deposit)
const command = (op, id, data = {}) =>
  send(direct, direct, [call('command', { op, id, ...data })], commandKey)
const balance = account_id => view(token, 'ft_balance_of', { account_id })
const intentsBalance = () => view('intents.near', 'mt_balance_of', {
  account_id: 'near', token_id: 'nep141:' + token
})

// Keep storage_deposit working, but make the second action in the same
// receipt fail. Only the test token is upgraded, preserving its state.
async function interruptTransfer(id, recipient, gross) {
  const offline = Buffer.from(ft)
  const name = Buffer.from('\x0bft_transfer\x00') // length, function name, export kind
  const offset = offline.indexOf(name)
  assert.ok(offset > 0 && offset === offline.lastIndexOf(name))
  offline.write('xt_transfer', offset + 1)
  await send(token, token, [action.deployContract(offline)])
  const failed = await command('progress', id)
  assert.match(JSON.stringify(failed), /MethodNotFound/)
  assert.equal((await view(direct, 'order', { id })).phase, 'PayoutDue')
  assert.equal(await balance(direct), gross)
  assert.equal(await balance(recipient), '0')
  assert.equal(await view(token, 'storage_balance_of', { account_id: recipient }), null)
  await send(token, token, [action.deployContract(ft)])
  console.log('Failed ft_transfer rolled back both registration and payment')
}

async function deploy() {
  for (const account of ['tether-token.near', token, 'wrap.near', 'intents.near', swap, direct]) {
    const parent = account.slice(account.indexOf('.') + 1)
    const funding = account === token ? 25n : 100n
    await send(parent, account, [action.createAccount(), action.transfer(funding * 10n ** 24n),
      action.addKey(owner.getPublicKey(), action.fullAccessKey())])
  }
  await send('wrap.near', 'wrap.near', [action.deployContract(wnear), call('new', {})])
  for (const account_id of [direct, 'intents.near', 'near']) {
    await send('near', 'wrap.near', [call('storage_deposit', { account_id, registration_only: true }, 10n ** 22n)])
  }
  const supply = '100000000'
  await send(token, token, [action.deployContract(ft),
    call('new_default_meta', { owner_id: 'near', total_supply: supply })])
  await send('intents.near', 'intents.near', [action.deployContract(defuse),
    call('new', { config: { wnear_id: 'wrap.near', fees: { fee: 0, fee_collector: 'near' } } }),
    action.deleteKey(owner.getPublicKey())])
  await send(swap, swap, [action.deployContract(wasm('swap')), call('new', { escrow: direct }),
    action.deleteKey(owner.getPublicKey())])
  await send(direct, direct, [action.deployContract(wasm('direct')), call('new', {
    swap, fee_recipient: 'fees.near', costs_recipient: 'costs.near', execution: '1000',
    fee_bps: 600, fuel: { minimum: String(101n * ONE), target: String(101n * ONE + ONE / 10n), max_price: '3000000' }
  }), action.addKey(commandKey.getPublicKey(), action.functionCallAccessKey(direct, ['command'])),
    action.deleteKey(owner.getPublicKey())])
  for (const account_id of [direct, 'intents.near']) {
    await send('near', token, [call('storage_deposit', { account_id, registration_only: true }, 10n ** 22n)])
  }
  assert.deepEqual(await send('near', token, [call('ft_transfer_call', {
    receiver_id: 'intents.near', amount: supply, msg: ''
  }, 1n)]), [])
  assert.equal(await intentsBalance(), supply)
  const keys = async account_id => (await rpc('query', {
    request_type: 'view_access_key_list', finality: 'optimistic', account_id
  })).keys
  assert.deepEqual(await keys(swap), [])
  const remaining = await keys(direct)
  assert.equal(remaining.length, 1)
  assert.deepEqual(remaining[0].access_key.permission.FunctionCall.method_names, ['command'])
  assert.equal(remaining[0].access_key.permission.FunctionCall.receiver_id, direct)
  console.log('Both contracts deployed and sealed')
}

async function settle({ signedQuote, refund = false } = {}) {
  const n = refund ? '3' : signedQuote ? '2' : '1'
  const id = 'deposit' + n + '.near', order = randomUUID()
  const wallet = '0:' + n.repeat(64)
  const payer = 'buyer.near', buyer = '0:' + 'a'.repeat(64), seller = '0:' + 'b'.repeat(64)
  const network = signedQuote ? 'solana' : 'near'
  const payee = signedQuote?.quoteRequest.recipient ?? 'seller.near'
  const amount = { net: '5150000', ever: '1000000000' }
  const budget = '5500000', gross = '5810000'
  const registration = { id, order, network: 'near', symbol: 'USDT', payer, payee: buyer,
    ...amount, budget, gross, buy: true }
  const initial = BigInt(await balance(direct))
  const msgCredit = message(registration, gross)
  await assert.rejects(command('register', id, { registration }), /FunctionCallError/)
  const phase = async () => (await view(direct, 'order', { id })).phase
  const terms = { ...amount, payer, ever_payee: buyer, network: 'near', symbol: 'USDT',
    budget, deposit: 'buy' + n }
  const withdraw = amount => send('near', 'intents.near', [
    call('ft_withdraw', { token, receiver_id: direct, amount, msg: msgCredit }, 1n)
  ])
  const before = await intentsBalance()
  const short = await withdraw((BigInt(gross) - 1n).toString())
  assert.match(JSON.stringify(short), /FunctionCallError/)
  assert.equal(await view(direct, 'credited', { id: msgCredit }), false)
  assert.equal(await intentsBalance(), before)
  assert.deepEqual(await withdraw(gross), [])
  assert.equal(BigInt(await balance(direct)), initial + BigInt(gross))
  assert.equal(await view(direct, 'credited', { id: msgCredit }), true)
  await command('register', id, { registration })
  const remaining = await intentsBalance()
  assert.equal(BigInt(before) - BigInt(remaining), BigInt(gross))
  const rejected = await withdraw(gross)
  // A release Wasm panic may appear only as an unreachable instruction.
  assert.match(JSON.stringify(rejected), /FunctionCallError/)
  assert.equal(await intentsBalance(), remaining)
  assert.equal(BigInt(await balance(direct)), initial + BigInt(gross))
  await assert.rejects(send(direct, token, [call('ft_transfer', {
    receiver_id: 'intents.near', amount: gross
  }, 1n)], commandKey), /ReceiverMismatch|DepositWithFunctionCall/)
  await assert.rejects(send(direct, direct, [call('transferred', { id })], commandKey), /MethodNameMismatch/)
  const costsBefore = BigInt(await balance('costs.near'))
  const feesBefore = BigInt(await balance('fees.near'))
  if (refund) {
    await command('lock', id, { terms })
    assert.equal(await phase(), 'RefundDue')
    assert.deepEqual(await command('progress', id), [])
    assert.equal(await phase(), 'Refunded')
    assert.equal(await balance(payer), gross)
    assert.equal(BigInt(await balance(direct)), initial)
    assert.equal(BigInt(await balance('fees.near')), feesBefore)
    assert.equal(BigInt(await balance('costs.near')), costsBefore)
    console.log('Unmatched order refunded in full to the original payer')
    return
  }
  const qr = KeyPair.fromRandom('ed25519')
  const sale = { ...registration, id: wallet, order: randomUUID(), buy: false, network,
    payer: seller, payee: '', key: Buffer.from(qr.getPublicKey().data).toString('base64') }
  const msg = ['pay3flow/otc/v3', sale.order, wallet, payee].join('\n')
  const signature = Buffer.from(qr.sign(Buffer.from(msg)).signature).toString('base64')
  await command('register', wallet, { registration: sale, payee, signature })
  const mirror = { ...amount, wallet, payer: seller, payee, network, output: budget, deposit: 'sale' + n }
  await assert.rejects(command('lock', id, {
    terms: { ...terms, mirror: { ...mirror, payee: 'attacker.near' } }
  }), /FunctionCallError/)
  await command('lock', id, { terms: { ...terms, mirror } })
  if (signedQuote) {
    const { quoteRequest, quote, timestamp, signature } = signedQuote
    const { depositMode, appFees, insured, confidentiality, ...request } = quoteRequest
    const fields = { ...request, ...quote, timestamp }
    const invalid = await command('route', id, {
      quote: { fields: { ...fields, depositAddress: 'f'.repeat(64) }, signature }
    })
    assert.match(JSON.stringify(invalid), /FunctionCallError/)
    assert.equal(await phase(), 'Pricing')
    const expiry = Math.min(Date.parse(quote.timeWhenInactive), Date.parse(request.deadline))
    if (expiry <= Date.now() + 900000) {
      const stale = await command('route', id, { quote: { fields, signature } })
      assert.match(JSON.stringify(stale), /FunctionCallError/)
      assert.equal(await phase(), 'Pricing')
      console.log('Past the booking deadline. Checked stale quote rejection instead of solver payment.')
      return
    }
    assert.deepEqual(await command('route', id, { quote: { fields, signature } }), [])
  }
  assert.equal(await phase(), 'Matched')
  await command('release', id, { receipt: 'ever' + n })
  assert.equal(await phase(), 'PayoutDue')
  const recipient = signedQuote?.quote.depositAddress ?? payee
  const paid = signedQuote?.quote.amountIn ?? amount.net
  if (!signedQuote) await interruptTransfer(id, recipient, gross)
  assert.deepEqual(await command('progress', id), [])
  assert.equal(await balance(recipient), paid)
  if (signedQuote) {
    assert.equal(await phase(), 'Bridging')
    await command('delivered', id, { receipt: 'delivery' + n })
  }
  assert.equal(await phase(), 'FeeDue')
  assert.deepEqual(await command('progress', id), [])
  const profit = initial + 309000n > 600000n ? initial + 309000n - 600000n : 0n
  assert.equal(BigInt(await balance('fees.near')) - feesBefore, profit)
  assert.equal(await phase(), 'CostsDue')
  assert.deepEqual(await command('progress', id), [])
  assert.equal(BigInt(await balance('costs.near')) - costsBefore, 5501000n - BigInt(paid))
  assert.equal(await phase(), 'Settled')
  await assert.rejects(command('progress', id), /FunctionCallError/)
  assert.equal(await balance(recipient), paid)
  assert.equal(BigInt(await balance(direct)), initial + 309000n - profit)
  console.log(network, 'escrow, QR signature, restricted access, callbacks, fee and costs passed')
}

const status = () => view(direct, 'fuel_status', {})
const liquid = async account => BigInt(account === direct ? (await status()).liquid : await view(swap, 'liquid', {}))

// Account balances observed immediately after a callback can still exclude
// pending gas refunds. Let those receipts finalize before measuring costs.
async function settledBalance(account) {
  const height = (await rpc('status', [])).sync_info.latest_block_height
  for (let i=0; i<80; i++) {
    if ((await rpc('block', {finality:'final'})).header.height > height + 4) return liquid(account)
    await delay(150)
  }
  throw Error('Waiting for sandbox receipts')
}

async function refill(payee, file) {
  const { quoteRequest, quote, signature, timestamp } = JSON.parse(readFileSync('experiments/fixtures/' + file))
  const { depositMode, appFees, insured, confidentiality, ...request } = quoteRequest
  const fields = { ...request, ...quote, timestamp }
  const id = quote.depositAddress
  const before = BigInt(await balance(direct))
  if (before < BigInt(quote.amountIn) || Date.parse(fields.deadline) <= Date.now() + 900000) return
  const start = await settledBalance(payee)
  const book = () => command('refuel', 'USDT', { payee, quote: { fields, signature } })
  assert.deepEqual(await book(), [])
  await assert.rejects(book(), /FunctionCallError/)
  const step = async expected => {
    assert.equal((await status()).fuel.job.step, expected)
    assert.deepEqual(await command('fuel_step', id), [])
  }
  await step('Ready')
  assert.equal(await balance(id), quote.amountIn)
  assert.equal(BigInt(await balance(direct)), before - BigInt(quote.amountIn))
  // Model only the off-chain solver. The receipt, withdrawal and unwrap run
  // against the official Defuse and wrapped NEAR binaries on the local chain.
  await send('near', 'wrap.near', [call('near_deposit', {}, BigInt(quote.amountOut))])
  assert.deepEqual(await send('near', 'wrap.near', [call('ft_transfer_call', {
    receiver_id: 'intents.near', amount: quote.amountOut, msg: direct
  }, 1n)]), [])
  assert.equal(await view('intents.near', 'mt_balance_of', {
    account_id: direct, token_id: 'nep141:wrap.near'
  }), quote.amountOut)
  await step('Awaiting')
  assert.equal(await view('wrap.near','ft_balance_of',{account_id:direct}), quote.amountOut)
  await step('Unwrap')
  if (payee === swap) await step('Forward')
  assert.equal((await status()).fuel.job, null)
  assert.equal((await status()).fuel.usdt, await balance(direct))
  assert.equal(await balance(id), quote.amountIn)
  const delta = await settledBalance(payee) - start
  assert.ok(delta > 0n && delta <= BigInt(quote.amountOut))
  console.log(payee, 'refill completed, net liquid NEAR gained', Number(delta) / 1e24)
}

try {
  await start()
  await deploy()
  const initial = await settledBalance(direct)
  await settle()
  console.log('Direct order spendable NEAR used (including failure probes)', Number(initial - await settledBalance(direct)) / 1e24)
  await settle({ refund: true })
  const signedQuote = JSON.parse(readFileSync(process.argv[5] ?? 'experiments/fixtures/signed-sol.json'))
  await settle({ signedQuote })
  await refill(direct, 'signed-gas.json')
  await refill(swap, 'signed-swap-gas.json')
} finally {
  if (node && node.exitCode === null && !node.signalCode) {
    const exit = once(node, 'exit')
    node.kill('SIGTERM')
    await exit
  }
  rmSync(home, { recursive: true })
}
