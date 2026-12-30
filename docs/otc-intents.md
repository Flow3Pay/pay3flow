# NEAR Intents for funded OTC orders

The [terminal](otc-service.md#background-p2p-orders) supports USDT and USDC on
Ethereum, Solana and NEAR. Both orders are funded at creation. After supplying
the addresses and making one transfer, either trader can close the site.
OTC matches the orders and verifies EVER. The existing temporary EverWallet
remains on Everscale. No operator signs individual trades or provides swap
liquidity.

## Build and verify

Run from the repository root on a trusted device with Rust, Node and jq.
The build produces two Wasm files.

```sh
rustup target add wasm32-unknown-unknown
scripts/build-otc-intents.sh
sha256sum contracts/otc-intents/target/otc-{direct,swap}.wasm
cargo test --locked --manifest-path contracts/otc-intents/Cargo.toml
cargo test --locked --manifest-path contracts/otc-intents/Cargo.toml --features swap
node experiments/otc-intents-wasm.mjs
```

The Node test executes both Wasm modules in a simulated host with recorded
1Click quotes, simulated NEAR receipts and real Ed25519 verification.

For a local chain test, install the frontend dependencies and put
[`near-sandbox`](https://github.com/near/near-sandbox-rs) 2.15.3 on PATH
or set `NEAR_SANDBOX_BIN_PATH` to the executable. Fetch the nearcore test
token from the same release and the [NEAR Intents contract v0.4.2](https://github.com/near/intents/releases/tag/defuse%2Fv0.4.2).
The test checks both SHA-256 digests before deployment.

```sh
pnpm --dir pay3flow-svelte-frontend install --frozen-lockfile
ft=$(mktemp)
defuse=$(mktemp)
gh api 'repos/near/nearcore/contents/runtime/near-test-contracts/res/fungible_token.wasm?ref=2.15.3' \
  --jq .content | base64 -d > "$ft"
gh api -H 'Accept: application/octet-stream' repos/near/intents/releases/assets/356892441 > "$defuse"
node experiments/otc-intents-sandbox.mjs "$ft" "$defuse"
rm "$ft" "$defuse"
```

The test starts an isolated loopback node with disposable keys. It removes
deployment keys and attempts unauthorized calls. It deposits test tokens
in Intents and calls `ft_withdraw` with the order UUID. It verifies the
Intents balance after short and duplicate transfers and refunds an unmatched
order to the original payer. It disables `ft_transfer` on the
test token to verify rollback, restores the token and checks the payout,
fee and costs after retry. For the Solana route it verifies the signed
quote and pays the solver deposit address on the local chain. Once the
recorded quote expires it checks rejection instead. To exercise a new
reservation, pass a fresh signed response to the same request as a third
file argument. The simulated host above always replays the recorded success
path. The sandbox simulates the solver initiating the withdrawal, the EVER
receipt and external delivery. It sends no mainnet transactions.

Use a throwaway PostgreSQL database for the worker tests.

```sh
OTC_TEST_DATABASE_URL="$TEST_DATABASE_URL" cargo test --locked -p pay3flow-otc \
  otc::tests::vault:: -- --ignored --test-threads=1
```

## One-time mainnet deployment

Use the [NEAR CLI](https://github.com/near/near-cli-rs) on the deployment
device. Create two fresh named accounts with separate full-access keys and
budget NEAR for code, storage growth and execution. Keep full-access keys,
fee and cost account keys off the server. Replace all example accounts.
`execution` is a fixed charge in millionths of a stablecoin for storage and
execution. Estimate it before deployment. The example charges 0.001.

```sh
export OTC_INTENTS_VAULT=direct.example.near
export OTC_INTENTS_SWAP_VAULT=swap.example.near
export OTC_FEE_RECIPIENTS='["near=fees.example.near"]'
costs=costs.example.near
execution=1000
fee=$(printf '%s' "$OTC_FEE_RECIPIENTS" | jq -er '.[] | select(startswith("near=")) | ltrimstr("near=")')
for mode in swap direct; do
  vault=$OTC_INTENTS_SWAP_VAULT
  init=$(jq -nc --arg escrow "$OTC_INTENTS_VAULT" '{escrow:$escrow}')
  if [ "$mode" = direct ]; then
    vault=$OTC_INTENTS_VAULT
    init=$(jq -nc --arg swap "$OTC_INTENTS_SWAP_VAULT" --arg fee "$fee" \
      --arg costs "$costs" --arg execution "$execution" \
      '{swap:$swap,fee_recipient:$fee,costs_recipient:$costs,execution:$execution}')
  fi
  near contract deploy "$vault" use-file "contracts/otc-intents/target/otc-$mode.wasm" \
    with-init-call new json-args "$init" prepaid-gas '50 Tgas' attached-deposit '0 NEAR' \
    network-config mainnet sign-with-keychain send
  near contract call-function as-read-only "$vault" config json-args '{}' network-config mainnet now
done
```

Check the deployed code hashes and version 4 configuration, including the
paired account IDs and both recipients. Register the direct escrow with
both tokens. Check their current storage minimums first.

```sh
for token in usdt.tether-token.near 17208628f84f5d6ad33f0da3bbbeb27ffcb398eac501a31bd6ad2011e36133a1; do
  near contract call-function as-transaction "$token" storage_deposit \
    json-args "$(jq -nc --arg id "$OTC_INTENTS_VAULT" '{account_id:$id,registration_only:true}')" \
    prepaid-gas '30 Tgas' attached-deposit '0.01 NEAR' sign-as "$OTC_INTENTS_VAULT" \
    network-config mainnet sign-with-keychain send
done
```

Generate a dedicated command credential. The following Bash example writes
only the 32-byte seed in base64 to a private file outside the checkout. Store
it securely as `OTC_COMMAND_KEY` for the OTC process. Never reuse a wallet or
deployment key. Keep a secure backup before removing full access.

```sh
umask 077
command_seed=$(mktemp)
command_public=$(node - "$command_seed" <<'JS'
const {publicKey, privateKey} = require('node:crypto').generateKeyPairSync('ed25519')
const raw = key => key.export({format:'jwk'})
const seed = Buffer.from(raw(privateKey).d, 'base64url')
require('node:fs').writeFileSync(process.argv[2], seed.toString('base64'))
const bytes = Buffer.from(raw(publicKey).x, 'base64url')
let n = BigInt('0x' + bytes.toString('hex')), digits = ''
while (n > 0n) {
  digits = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'[Number(n % 58n)] + digits
  n /= 58n
}
for (const byte of bytes) {
  if (byte) break
  digits = '1' + digits
}
console.log('ed25519:' + digits)
JS
)
near account add-key "$OTC_INTENTS_VAULT" grant-function-call-access \
  --allowance unlimited --contract-account-id "$OTC_INTENTS_VAULT" --function-names command \
  use-manually-provided-public-key "$command_public" network-config mainnet sign-with-keychain send
```

NEAR restricts this key to zero-deposit calls to `command` on the direct
contract itself. The worker checks the receiver and exact method list on
both readers. The key cannot transfer tokens, attach NEAR, call callbacks,
invoke the swap contract, replace code or add keys. Unlimited allowance
covers gas for the lifetime of the installation. A leaked credential can
consume the contract's available gas and storage budget.

**Removing the last full-access key is irreversible.** Inspect the keys on
each account. Remove every other key from the direct account and every key
from the swap account. Remove the deployment key last, using itself. Repeat
the commands for each account, specifying the actual keys to remove.

```sh
near account list-keys "$vault" network-config mainnet now
near account delete-keys "$vault" public-keys "$public_keys" network-config mainnet sign-with-keychain send
near account list-keys "$vault" network-config mainnet now
```

Before accepting deposits verify that only the restricted key remains on
the direct account and the swap key list is empty. No maintenance key can
rescue funds. Changes to the contract, manager key or fixed parameters
require a new deployment. Drain open orders first.

## Funding and settlement

1. OTC registers the order ID, deposit address, optional target, network,
   symbol, amounts, payer and payout address or browser key before returning
   funding instructions. A buyer prepays the maximum quoted outbound cost
   for enabled seller networks or the route to a known seller. A seller
   deposits EVER plus its forwarding reserve.
2. 1Click routes the buyer's deposit to native NEAR USDT or USDC using
   `EXACT_OUTPUT` and `customRecipientMsg` equal to the order UUID.
   The [direct contract](../contracts/otc-intents/src/escrow.rs) accepts a
   single exact `ft_on_transfer` from the pinned token with sender
   `intents.near`. Before publishing, OTC also checks the origin transfer,
   1Click status and final on-chain credit. A provider status alone cannot
   create a credit.
3. The direct contract locks a compatible pair against this credit. It
   checks the registrations, quantities, explicit targets, destinations and
   uniqueness of the seller deposit. Either order may have been created first.
   A NEAR seller receives the native token. For Ethereum or Solana the
   [swap contract](../contracts/otc-intents/src/quote.rs) checks the 1Click
   manager signature, assets, exact output, recipient, refund account,
   deadline and maximum input. It reserves the signed deposit address once.
   Only the escrow can request a reservation. Anyone relaying a different
   destination or amount invalidates the quote.
4. The EVER worker waits for the finalized match. OTC uses
   `verify_ever_receipt` before reporting the unique EVER receipt. The
   contract funds the fixed recipient or the reserved solver route. An
   expired route requires a fresh signed quote against the same terms.
   If no route fits within 30 minutes before EVER release, the worker can
   cancel the unfilled match and refund both sides.
5. After direct delivery or confirmed 1Click delivery to the seller, the
   contract pays the fee account once. OTC checks the external destination
   transaction hash, assets, recipient, input and output. The remaining
   execution charge and unused routing reserve go to the fixed costs account.
   Both transfers use the deposited stablecoin. OTC records collection after
   the final callback.

The fee is `ceil(net × 3 / 100)` in six-decimal units, independent of the
wallet connector. For 5 USDT net the fee is 0.15 USDT. The inbound quote,
outbound reserve and execution charge are separate from the fee. A resting
buyer's delivery budget can exceed the eventual cost. Inspect the full gross
before signing. The contract cannot debit the buyer for a later shortfall.
Monitor both contract balances. Gas and storage consume NEAR, while cost
recovery is in stablecoins. There is no server gas wallet or automatic
conversion of cost receipts to NEAR. Deployment capacity is finite.

## QR and refunds

A buyer without a connected paying wallet enters the sending address before
the deposit QR is issued. 1Click fixes `refundTo` to that address. A short
deposit stays private during `INCOMPLETE_DEPOSIT`. OTC tracks the provider
through `REFUNDED`, subject to provider deadlines, fees and minimum amounts.
For a short EVER QR payment the worker checks the unique final credit after
expiry and returns the spendable balance less the network reserve. Multiple
ambiguous senders and amounts below network fees cannot be refunded safely
by this path. Make one transfer from a wallet you control.

For a missing destination the browser stores a non-exportable Ed25519 key in
IndexedDB and registers its base64 public `destination_key`. Address entry
signs four UTF-8 lines joined by LF without a trailing LF. The lines are
`pay3flow/otc/v3`, the funding UUID, the deposit address and the canonical
payee. Submit the base64 `signature` with the address. The escrow permits
only one value. Finish this step in the original browser. Without a
destination the deposit remains private until expiry and refund.

A cancelled or expired full deposit goes back to its original payer. For
Solana or Ethereum a signed `EXACT_INPUT` swap returns the escrow credit
less routing costs. The escrow batches NEP-145 registration and NEP-141
transfer in one receipt. Failure rolls back the debit and the callback
restores the pending step. After a successful transfer to a solver the
worker waits for proof of delivery. It never resends the funds on a lost
response. A provider refund after that handoff requires reconciliation
with 1Click. A bare transfer back to the escrow has no order attribution.

## Configuration, migration and trust

Use the corresponding `PAY3FLOW_OTC_*` inputs in the deployment renderer.
Set `public_offers_enabled` and `p2p_enabled` true, `demo` false and configure
the session and EVER encryption secrets, approved EverWallet hashes and
token catalog. Provide independent pairs for `ethereum_rpc`,
`everscale_graphql`, `p2p_chain_rpcs.near` and `p2p_chain_rpcs.solana` in
the [configuration](../otc/otc.example.json). NEAR reads are required for
every route. `NEAR_INTENTS_JWT` is optional. Set `min_usdt` (default 30)
to the product minimum within provider limits.

Pause intake and reconcile old trades on an isolated recovery host.
`OTC_LEGACY_DRAIN=1` is mutually exclusive with either contract. Remove
old treasury credentials and encrypted private material from the public
database, backups and application secrets. Apply migrations. Test all
routes with isolated accounts before accepting customers. In particular
verify actual 1Click delivery via `ft_transfer_call` and the order message.
The SDK marks custom recipient messages experimental. Successful quote
requests and simulated receipts alone cannot verify this dependency.

NEAR cannot independently verify Everscale. The server is trusted for
matching and reporting EVER receipts. A compromised server can stall
orders, compromise temporary EVER funds or register a fictitious compatible
seller and falsely report EVER delivery against an open bid. A compromised
website can also show incorrect instructions before registration. These
are material limits on protection against host compromise. The contract
prevents changing locked destinations, using another credit, arbitrary
withdrawals and altering the fee. Verify the initial terms independently.
Trust also extends to the pinned token contracts, the 1Click manager,
solver delivery infrastructure and chain readers.
