// Reproduce the exact commitment included in a 1Click deposit request.
import { createHash } from 'node:crypto'
import { createRequire } from 'node:module'
const require = createRequire(new URL('../pay3flow-svelte-frontend/package.json', import.meta.url))
const { baseEncode } = createRequire(require.resolve('@near-js/transactions'))('@near-js/utils')

export function message(r, locked) {
  const data = [r.order, r.target, r.network, r.net, r.ever, r.budget, r.payer, r.payee, r.key]
  const hash = createHash('sha256').update(JSON.stringify(data)).digest()
  return ['v5', r.symbol, locked, baseEncode(hash)].join(':')
}
