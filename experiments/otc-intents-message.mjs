// Reproduce the exact commitment included in a 1Click deposit request.
import { createHash } from 'node:crypto'
import { createRequire } from 'node:module'
import { fileURLToPath } from 'node:url'

// Both the standalone testnet harness and the frontend sandbox use this format.
const paths = ['otc/contracts/near/test', 'pay3flow-svelte-frontend']
  .map(dir => fileURLToPath(new URL('../' + dir, import.meta.url)))
const transactions = createRequire(import.meta.url).resolve('@near-js/transactions', { paths })
const { baseEncode } = createRequire(transactions)('@near-js/utils')

export function message(r, locked) {
  const data = [r.order, r.target, r.network, r.net, r.ever, r.budget, r.payer, r.payee, r.key]
  const hash = createHash('sha256').update(JSON.stringify(data)).digest()
  return ['v5', r.symbol, locked, baseEncode(hash)].join(':')
}
