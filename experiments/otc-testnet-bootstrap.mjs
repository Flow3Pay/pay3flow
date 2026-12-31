// Exercise the testnet harness against a local RPC and funding helper only.
import assert from 'node:assert/strict'
import { execFile } from 'node:child_process'
import { once } from 'node:events'
import { existsSync, mkdtempSync, rmSync, statSync } from 'node:fs'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { test } from 'node:test'
import { promisify } from 'node:util'
import { verifyDefuse } from '../otc/contracts/near/test/defuse.mjs'

test('reject a substitute for the pinned NEAR Intents Verifier', () => {
  assert.throws(() => verifyDefuse(Buffer.from('0061736d01000000', 'hex')), /near\/intents defuse/)
})

test('reject other networks and retry helper funding with the same public key', {timeout: 30000}, async t => {
  const home = mkdtempSync(join(tmpdir(), 'otc-testnet-'))
  const file = join(home, 'testnet.json')
  const requests = []
  let chain_id = 'mainnet'
  let visible = false
  const server = createServer(async (req, res) => {
    let body = ''
    for await (const data of req) body += data
    const input = JSON.parse(body)
    const reply = data => res.end(JSON.stringify(data))
    if (req.url === '/account') {
      requests.push(input)
      // The second request creates the account but the gateway loses its response.
      res.writeHead(503)
      return res.end()
    }
    if (input.method === 'status') return reply({result: {chain_id}})
    if (requests.length < 2) return reply({error: 'UNKNOWN_ACCOUNT'})
    if (visible) return reply({error: 'stop after helper recovery'})
    visible = true
    reply({result: {amount: '1'}})
  })
  t.after(() => {
    server.close()
    rmSync(home, {recursive: true, force: true})
  })
  server.listen(0, '127.0.0.1')
  await once(server, 'listening')
  const url = 'http://127.0.0.1:' + server.address().port
  const run = () => promisify(execFile)(process.execPath, ['otc/contracts/near/test/testnet.mjs'], {
    env: {...process.env, OTC_TESTNET_STATE: file, NEAR_TESTNET_RPC_URL: url,
      NEAR_TESTNET_HELPER_URL: url + '/account', NEAR_FAUCET_URL: url},
    signal: t.signal,
  })
  await assert.rejects(run(), /refusing non-testnet RPC/)
  assert.equal(existsSync(file), false)
  assert.equal(requests.length, 0)
  chain_id = 'testnet'
  await assert.rejects(run(), /stop after helper recovery/)
  assert.equal(requests.length, 2)
  assert.deepEqual(requests[0], requests[1])
  assert.deepEqual(Object.keys(requests[0]).sort(), ['newAccountId', 'newAccountPublicKey'])
  assert.match(requests[0].newAccountId, /\.testnet$/)
  assert.match(requests[0].newAccountPublicKey, /^ed25519:/)
  if (process.platform !== 'win32') assert.equal(statSync(file).mode & 0o077, 0)
})
