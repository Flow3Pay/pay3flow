# NEAR Intents for funded OTC orders

The [terminal](otc-service.md#background-p2p-orders) supports USDT and USDC on
Ethereum, Solana and NEAR. Both orders are funded at creation. After supplying
the addresses and making one transfer, either trader can close the site.
OTC matches the orders and verifies EVER. The existing temporary EverWallet
remains on Everscale. No operator signs individual trades or provides swap
liquidity.

## Build and verify

Run from the repository root on a trusted device with Rust, Node, pnpm and jq.
The build produces two Wasm files.

```sh
pnpm --dir pay3flow-svelte-frontend install --frozen-lockfile
rustup target add wasm32-unknown-unknown
scripts/build-otc-intents.sh mainnet
sha256sum otc/contracts/near/target/otc-{direct,swap}.wasm
cargo test --locked --manifest-path otc/contracts/near/Cargo.toml
cargo test --locked --manifest-path otc/contracts/near/Cargo.toml --features swap
node experiments/otc-intents-wasm.mjs
```

The Node test executes both Wasm modules in a simulated host with recorded
1Click quotes, simulated NEAR receipts and real Ed25519 verification.

### NEAR testnet harness

The harness trades 0.05 test NEAR for 5.15 units of a six-decimal test USDT
twice. The first pair settles in the [NEAR Intents Verifier](https://github.com/near/intents/releases/tag/defuse%2Fv0.4.2).
The second uses the same Verifier to fund the OTC escrow, which handles
matching, payouts and fees. Only the `testnet` build of the escrow accepts
a NEAR sale. The mainnet contract and the OTC service continue to use EVER.

To verify the [recorded trade](../experiments/fixtures/near-testnet-order.json)
with Node alone, run the following from the repository root.

```sh
node examples/otc-near-testnet.mjs
```

The script checks the deployed Verifier's Wasm against the release SHA-256,
compares the published orders with the signed pair in `execute_intents` and
checks the final receipts. It also reads both escrow registrations at the
block where the buyer published the mirror order and checks the final
`Settled` state. It compares historical NEAR and USDT wallet balances for
each trade separately. Set `NEAR_TESTNET_RPC_URL` to an archival testnet RPC
if the public endpoint is rate-limited or lacks historical data.

#### Run a new trade

Use a disposable testnet environment with Rust, Node, a POSIX shell and Chromium.
Set `PLAYWRIGHT_CHROMIUM_EXECUTABLE` for an existing browser or install
Chromium with `npx playwright-core install chromium` in the test directory
after installing the dependencies.

```sh
rustup target add wasm32-unknown-unknown
(cd otc/contracts/near/test && npm install --no-package-lock && npm run testnet)
```

Playwright requests a top-up at <https://near-faucet.io/> and uses the NEAR
testnet helper to create funded deployer, seller and Verifier accounts.
The seller contributes to storage for the 1.46 MB Verifier. The deployer
funds the buyer and deploys the test token, direct and swap contracts. The
harness downloads `defuse.wasm` from the pinned release or uses the file at
`OTC_TESTNET_DEFUSE_WASM`. It checks the same digest as the local sandbox
before deploying the contract with zero protocol fees. The build pins
`OTC_TESTNET_USDT` and `OTC_TESTNET_INTENTS` to those accounts. Use
`OTC_TESTNET_SKIP_BUILD=1` only with matching artifacts.

The harness saves private keys in `otc/contracts/near/test/.state/testnet.json`.
Keep this file private. Reruns reuse the wallets and check the deployed code
hashes. For a fresh deployment after changing the contracts, set
`OTC_TESTNET_STATE` to a new file in the same ignored directory.

#### Signed orders in NEAR Intents

1. The seller wraps native NEAR at `wrap.testnet` and deposits wNEAR into
   the Verifier. Each trader registers their own Ed25519 public key.
2. The seller publishes a signed `token_diff` and a USDT withdrawal in a
   `simulate_intents` transaction. The signed order is public in the transaction
   arguments. Its unmatched deltas prevent settlement by itself.
3. The buyer deposits test USDT and publishes the pair in a second transaction.
   The buyer signs the opposite deltas, a reference to the seller's UUID in
   the memo and a native withdrawal. The Verifier reports balanced amounts.
4. The deployer relays both signed payloads to `execute_intents`. The Verifier
   matches the deltas atomically, then pays the seller in test USDT and unwraps
   NEAR for the buyer. The harness checks both debits, both wallet credits and
   rejection of a replay. Publication uses testnet transaction history, with
   no separate order book service.

#### Direct OTC escrow

1. The seller calls `sell_near` with 0.05 test NEAR attached. The escrow
   publishes the sale under its order UUID. For this pair the v5 `ever`
   field holds yoctoNEAR and `ever_payee` is the buyer's testnet account.
2. The buyer withdraws 5.81 test USDT from the Verifier. The withdrawal
   commits to the seller's UUID and matching terms. The restricted command
   key registers the funded bid. Both sides are visible through
   `registration({id})` until `lock` consumes them.
3. The escrow transfers NEAR to the buyer. A failed transfer returns the order
   to `Matched` for retry. Only a successful callback allows payment of 5.15
   test USDT to the seller. The harness checks the fee, reserve and cost split
   and prints a JSON record. Save that JSON object and pass its path to
   `node examples/otc-near-testnet.mjs` to verify the new trade independently.

The harness also checks access restrictions, refunds an unmatched buy order
and rejects tampered 1Click quotes. The recorded quote is bound to
`example.near`, so the live swap test checks rejection. The local Wasm test
covers signed-route success, a failed NEAR transfer and a retry. Run it
after installing the test dependencies.

```sh
scripts/build-otc-intents.sh mainnet
scripts/build-otc-intents.sh testnet
node experiments/otc-intents-wasm.mjs --testnet
node --test experiments/otc-testnet-bootstrap.mjs
```

#### Local sandbox

For a local chain test, install the frontend dependencies and put
[`near-sandbox`](https://github.com/near/near-sandbox-rs) 2.15.3 on PATH
or set `NEAR_SANDBOX_BIN_PATH` to the executable. Fetch the nearcore test
token from the same release and the [NEAR Intents contract v0.4.2](https://github.com/near/intents/releases/tag/defuse%2Fv0.4.2).
The test checks SHA-256 digests of the token, Defuse and wNEAR binaries before deployment.

```sh
ft=$(mktemp)
wnear=$(mktemp)
defuse=$(mktemp)
gh api 'repos/near/nearcore/contents/runtime/near-test-contracts/res/fungible_token.wasm?ref=2.15.3' \
  --jq .content | base64 -d > "$ft"
gh api -H 'Accept: application/octet-stream' repos/near/intents/releases/assets/356892441 > "$defuse"
gh api 'repos/near/intents/contents/releases/wnear.wasm?ref=defuse%2Fv0.4.2' --jq .content | base64 -d > "$wnear"
node experiments/otc-intents-sandbox.mjs "$ft" "$defuse" "$wnear"
rm "$ft" "$defuse" "$wnear"
```

The test starts an isolated loopback node with disposable keys. It removes
deployment keys and attempts unauthorized calls. It deposits test tokens
in Intents and calls `ft_withdraw` with the order commitment. It verifies the
Intents balance after short and duplicate transfers and refunds an unmatched
order to the original payer. It disables `ft_transfer` on the
test token to verify rollback, restores the token and checks the payout,
fee and costs after retry. For the Solana route it verifies the signed
quote and pays the solver deposit address on the local chain. Once the
recorded quote expires it checks rejection instead. To exercise a new
reservation, pass a fresh signed response to the same request as a fourth
file argument. The simulated host above always replays the recorded success
path. The sandbox simulates the solver initiating the withdrawal, the EVER
receipt and external delivery. For signed, unexpired refill quotes it also
credits wrapped NEAR to the escrow in Defuse, tests withdrawal and unwrapping
and checks that each account gains spendable NEAR. The sandbox uses 600 bps
to exercise the reserve cap and profit on two small trades. It sends no
mainnet transactions. The recorded refill quotes can be replaced in
`experiments/fixtures/signed-{gas,swap-gas}.json` using the same request
with a fresh deadline. Always use separate, unfunded quotes.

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
Fund both accounts at deployment so that **after** code and initial storage
their liquid balances exceed the target. Confirm this with `fuel_status`
on the direct contract and `liquid` on the swap contract. The thresholds
are in yoctoNEAR. Set the price limit in millionths of USDT or USDC per NEAR.

```sh
export OTC_INTENTS_VAULT=direct.example.near
export OTC_INTENTS_SWAP_VAULT=swap.example.near
export OTC_FEE_RECIPIENTS='["near=fees.example.near"]'
costs=costs.example.near
execution=1000
fee_bps=300
minimum=3000000000000000000000000
target=4000000000000000000000000
max_price=3000000
fee=$(printf '%s' "$OTC_FEE_RECIPIENTS" | jq -er '.[] | select(startswith("near=")) | ltrimstr("near=")')
for mode in swap direct; do
  vault=$OTC_INTENTS_SWAP_VAULT
  init=$(jq -nc --arg escrow "$OTC_INTENTS_VAULT" '{escrow:$escrow}')
  if [ "$mode" = direct ]; then
    vault=$OTC_INTENTS_VAULT
    init=$(jq -nc --arg swap "$OTC_INTENTS_SWAP_VAULT" --arg fee "$fee" \
      --arg costs "$costs" --arg execution "$execution" \
      --argjson bps "$fee_bps" --arg lo "$minimum" --arg hi "$target" --arg price "$max_price" \
      '{swap:$swap,fee_recipient:$fee,costs_recipient:$costs,execution:$execution,fee_bps:$bps,
        fuel:{minimum:$lo,target:$hi,max_price:$price}}')
  fi
  near contract deploy "$vault" use-file "otc/contracts/near/target/otc-$mode.wasm" \
    with-init-call new json-args "$init" prepaid-gas '50 Tgas' attached-deposit '0 NEAR' \
    network-config mainnet sign-with-keychain send
  near contract call-function as-read-only "$vault" config json-args '{}' network-config mainnet now
done
```

Check the deployed code hashes and version 5 configuration, including the
paired account IDs and both recipients. Register the direct escrow with
both stablecoins and wrapped NEAR. Verify that `intents.near` is registered
with each token. Check their current storage minimums first.

```sh
for token in wrap.near usdt.tether-token.near 17208628f84f5d6ad33f0da3bbbeb27ffcb398eac501a31bd6ad2011e36133a1; do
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

1. OTC saves the terms privately. Creating or abandoning an unpaid order
   and entering a QR destination require no NEAR transaction. A buyer's
   deposit quote commits to the terms before instructions are returned. A buyer prepays the maximum quoted outbound cost
   for enabled seller networks or the route to a known seller. A seller
   deposits EVER plus its forwarding reserve.
2. 1Click routes the buyer's deposit to native NEAR USDT or USDC using
   `EXACT_OUTPUT` and `customRecipientMsg` of the form
   `v5:SYMBOL:locked:hash`. The hash is base58 SHA-256 of a compact UTF-8
   JSON array of order UUID, explicit target or null, network, net units,
   EVER units, routing budget, payer, payee and browser public key or null.
   Amounts are decimal strings. The locked total includes service and
   execution fees.
   The [direct contract](../otc/contracts/near/src/escrow.rs) accepts a
   single exact `ft_on_transfer` from the pinned token with sender
   `intents.near`. Before publishing, OTC also checks the origin transfer,
   1Click status and final on-chain credit. A provider status alone cannot
   create a credit. OTC registers each funded order after finality. The
   escrow checks the buyer's preimage and any QR signature at registration.
   For a seller OTC verifies the temporary wallet deposit on Everscale.
3. The direct contract locks a compatible pair against this credit. It
   checks the registrations, quantities, explicit targets, destinations and
   uniqueness of the seller deposit. Either order may have been created first.
   A NEAR seller receives the native token. For Ethereum or Solana the
   [swap contract](../otc/contracts/near/src/quote.rs) checks the 1Click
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
   contract records the fee once, replenishes the reserve up to its cap
   and pays any excess directly to the fixed fee recipient. OTC checks the external destination
   transaction hash, assets, recipient, input and output. The remaining
   execution charge and unused routing reserve go to the fixed costs account.
   Both transfers use the deposited stablecoin. OTC records collection after
   the final callback.

The fee is `ceil(net × fee_bps / 10000)` in six-decimal units, independent of the
wallet connector. At 300 bps, for 5 USDT net the fee is 0.15 USDT. The inbound quote,
outbound reserve and execution charge are separate from the fee. A resting
buyer's delivery budget can exceed the eventual cost. Inspect the full gross
before signing. The contract cannot debit the buyer for a later shortfall.
## Automatic NEAR refills

`fee_bps` accepts 1 through 10,000. The minimum must be 1 to 1,000 NEAR,
the target at least 0.1 NEAR higher and at most 1,001 NEAR. The maximum
price is a positive integer up to 1,000,000,000. Treat the example
settings as a sizing exercise. They are immutable after deployment.

- The [escrow](../otc/contracts/near/src/fuel.rs) keeps independent USDT
  and USDC reserves. Each is capped at the maximum price of two refills
  from minimum to target. With the example settings this is 6 tokens per
  asset. Only earned service fees enter these reserves. Open and cancelled
  orders, cost receipts and unused delivery budgets contribute zero.
  Further profit is paid automatically in the deposited token. A failed
  profit transfer retries the same split.
- The [worker](../otc/src/otc/vault/fuel.rs) reads account balance less
  storage stake from two finalized RPCs, even with no pending trades.
  Below minimum it prioritizes the lower balance and buys whole 0.1 NEAR
  lots toward the target, limited by the reserve at the configured maximum
  price. It tries USDT first, then USDC. New instructions pause below half
  the minimum on either account. Existing settlements and refills continue.
- The swap contract checks the signed 1Click exact-output route and
  permanently consumes its deposit address. For a refill both the wrapped
  NEAR delivery and any zero-fee refund must go to the escrow in Intents.
  The contract that needs NEAR checks its own threshold. The direct
  contract pays from one reserve, withdraws wNEAR from Defuse, unwraps it
  and, for a swap-account refill, forwards exactly that native amount to
  the paired account. No server wallet, proprietary liquidity or routine
  manual top-up is used.
- Only one refill can run. A restart resumes the on-chain phase. Before
  payment a stale route can be discarded. After payment there is no
  second debit. The worker waits for the Intents balance, and the callback
  verifies the actual amount withdrawn. A reported `REFUNDED` swap only
  restores the reserve after the exact stablecoin input has been withdrawn
  back from Intents. Failed operations back off for five minutes. A stalled
  solver or incomplete refund keeps that job pending. Inspect `fuel_status`
  and `otc.intents.refill_pending` before attributing any external transfer.

### Sizing and limits

On 2026-12-30 two unfunded signed quotes priced 0.1 wNEAR at 0.246995
and 0.246795 USDT. Two 5 USDT trades at 3% earn 0.30 USDT, enough for one
lot under the example price ceiling. On near-sandbox 2.15.3 a direct
settlement including failed-call probes consumed about 0.01684 liquid NEAR.
After pending gas refunds, the 0.1 NEAR refills raised the direct and swap
balances by about 0.09522 and 0.09891 NEAR respectively. The latter figure
excludes costs paid by the direct contract. These are local measurements,
not mainnet fee guarantees. See NEAR's [gas](https://docs.near.org/protocol/transactions/gas)
and [storage](https://docs.near.org/protocol/storage/storage-staking) rules.

Budget the minimum for peak pending work during quote, finality and solver
delays, including storage growth, cancellations and failed receipts.
Check that projected earned fees cover this usage and the refill transactions
at the configured price ceiling. Insufficient trades, a price above the
ceiling, a prolonged provider failure or a leaked command key can exhaust
a finite gas endowment. The system cannot fund itself without enough
earned fees. It cannot use customer principal to cover a deficit.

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
