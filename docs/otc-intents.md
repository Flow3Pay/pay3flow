# NEAR Intents custody for funded OTC orders

The [terminal and funding API](otc-service.md#background-p2p-orders) keep the
existing wallet, QR and tracking flow. The seller deposits EVER into a fresh
EverWallet. The buyer sends a single exact amount to a 1Click deposit address.
Its recipient is one of two immutable NEAR accounts on the `intents.near`
ledger. OTC never receives a stablecoin key or a gas treasury.

## What is trusted

The [contracts](../contracts/otc-intents/src/lib.rs) have no admin withdrawal,
upgrade or server role. Two distinct device accounts must independently approve
identical terms and receipts. Use separate operators, independently sourced
RPCs and records of the original customer instructions. Both devices are
needed for each match, release, external delivery and refund. Keep recoverable
backups of both device accounts offline. Losing either account can strand funds.

The matcher and its database are untrusted. Even with both compromised, an
attacker cannot approve a lock, redirect a withdrawal, change the fee account
or obtain swap input without first delivering the entire agreed output.
**Never approve a destination solely because it appears in the database.**
This includes QR instructions. Independently verify the original parties'
authorization of both receiving addresses, amounts and the specific deposits.
A compromised site can still substitute an address *before* a user deposits,
steal the retained EverWallet keys, interrupt settlement or mislead an operator.
Custody protection starts at the genuine contract credit. It depends on both
devices checking instructions, ledger and bridge integrity, and the deployed
code having no remaining access keys.

NEAR contracts cannot query 1Click HTTP status or Everscale GraphQL.
[Signed intents](https://github.com/near/intents/blob/2709cb80e6ad38bb73c6ffe4708a29e9b644ad84/contracts/defuse/src/intents.rs)
do not prove an EVER credit. A ledger balance alone cannot identify its payer.
The two device approvals are the external trust assumption. There is no
observer server, signing daemon or automatic cross-chain finality guarantee.
To remove the EVER attestation, first implement and audit an Everscale light
client on NEAR that verifies validator changes, finalized inclusion of the
outgoing and receiving messages, value, endpoints and replay protection.
A permissionless relayer could then submit those proofs. Source credit,
customer authorization and destination bridge proofs would still be required.

## Generate, test and deploy once

Build on a trusted device from the repository root. Use Rust, Node and the
[NEAR CLI](https://github.com/near/near-cli-rs). Both operators should check
the same source revision and artifacts.

```sh
rustup target add wasm32-unknown-unknown
scripts/build-otc-intents.sh
sha256sum contracts/otc-intents/target/otc-{direct,swap}.wasm
cargo test --locked --manifest-path contracts/otc-intents/Cargo.toml
cargo test --locked --manifest-path contracts/otc-intents/Cargo.toml --features swap
node experiments/otc-intents-wasm.mjs
cargo build --locked -p pay3flow-otc
```

The Node test runs both compiled ABIs in a simulated NEAR host. For the
matching and worker fixtures set `OTC_TEST_DATABASE_URL` to an isolated
PostgreSQL database with schema creation privileges and run
`cargo test -p pay3flow-otc --lib otc::tests::vault -- --ignored --test-threads=1`.

Create two fresh funded contract accounts with no previous Intents keys or
delegations. Use separate existing accounts for each device and the fee wallet.
Replace every example name. Only public configuration goes to OTC and users.

```sh
export OTC_CONFIG_FILE=/etc/pay3flow/otc.json
export OTC_INTENTS_VAULT=direct.example.near
export OTC_INTENTS_SWAP_VAULT=swap.example.near
export OTC_FEE_RECIPIENTS='["near=fees.example.near"]'
```

On the deployment device only, sign as each contract account and initialize
in the same transaction. Review the selected mainnet and account before sending.

```sh
device_a=first.example.near
device_b=second.example.near
fee=$(printf '%s' "$OTC_FEE_RECIPIENTS" | jq -er '.[] | select(startswith("near=")) | ltrimstr("near=")')
init=$(jq -nc --arg a "$device_a" --arg b "$device_b" --arg fee "$fee" '{devices:[$a,$b],fee_recipient:$fee}')
for mode in direct swap; do
  vault=$OTC_INTENTS_VAULT
  if [ "$mode" = swap ]; then vault=$OTC_INTENTS_SWAP_VAULT; fi
  near contract deploy "$vault" use-file "contracts/otc-intents/target/otc-$mode.wasm" \
    with-init-call new json-args "$init" prepaid-gas '50 Tgas' attached-deposit '0 NEAR' \
    network-config mainnet sign-with-keychain send
  near contract call-function as-read-only "$vault" config json-args '{}' network-config mainnet now
  near account list-keys "$vault" network-config mainnet now
done
```

Verify the deployed code hash, `version=2`, both devices, fee account and
`swap=false` or `true` respectively. **Before enabling deposits**, remove
*all* keys on each contract account, including function-call keys. Deleting
the last full-access key is irreversible. Use the last full-access key to
remove itself, after removing all others. Repeat the following for each
contract with its actual account and public keys.

```sh
near account delete-keys "$vault" public-keys "$public_keys" network-config mainnet sign-with-keychain send
near account list-keys "$vault" network-config mainnet now
```

Both lists must be empty. Never delete the operator or fee account keys.
A change to device IDs, fee account or code needs fresh contracts and a drain
of outstanding orders. Operators and takers pay NEAR transaction gas from
their devices. Budget for contract code, persistent storage per approved order
and one yoctoNEAR per ledger transfer or withdrawal. Users pay their own
sending network gas. Monitor contract balances and top up storage as needed.

## Configure and migrate

Use the corresponding `PAY3FLOW_OTC_*` inputs in the deployment renderer.
Set `public_offers_enabled` and `p2p_enabled` true, `demo` false and configure
the relay, session and EVER encryption secrets, approved EverWallet hashes and
token catalog. Provide independent mainnet pairs for `ethereum_rpc`,
`everscale_graphql`, `p2p_chain_rpcs.near` and `p2p_chain_rpcs.solana` in the
[configuration](../otc/otc.example.json). NEAR reads are required on every
route. `NEAR_INTENTS_JWT` is optional for 1Click. The device verifier needs
its own trusted public configuration, readers and matching EVER reserve.
Use `min_usdt` to select the product minimum (default 30). Set `"0.000001"`
for any positive six-decimal amount within the order and provider limits.

Pause intake and reconcile old trades on an isolated recovery host.
`OTC_LEGACY_DRAIN=1` is mutually exclusive with either contract. The old
`OTC_TEMP_WALLETS` flag cannot enable new stablecoin wallets. Retire treasury
credentials and any old observer keys and remove old private material from
the public database, backups, environment files and secrets. A process with
the old database and encryption secret can still recover old keys.
Apply migrations, configure both contracts and verify deposits, payouts and
refunds with isolated accounts before customer use. Never put a device key,
contract key or fee account key on the application host.

## Amounts, approvals and settlement

1. Both contracts accept [specific USDT and USDC representations](../core/wallets/src/intents_asset.rs)
   on Ethereum, Solana and NEAR. The service fee in atomic units is
   `ceil(net × 3 / 100)` for any net, with no connector surcharge. For example
   5 USDT costs 5.15 before infrastructure costs and 11.889 costs 12.24567.
   The [PoA withdrawal estimate](https://github.com/defuse-protocol/sdk-monorepo/blob/983d2ac35f67d2def9e3740f75add05e0c5d00d9/packages/intents-sdk/src/bridges/poa-bridge/poa-bridge.ts)
   funds the outbound reserve. A cross-network order also uses a dry preview
   to price the taker's input budget. The only executable 1Click quote credits
   the contract with the **same asset** from the origin chain. The buyer sends
   exactly `gross_units`, including the input budget, service fee and inbound
   costs. `route_cost_units` excludes the fee. With 0.025 outbound and 0.001
   inbound cost the direct 5 USDT example requires **5.176 USDT**.
2. A cross-network buyer needs a specific compatible funded seller. A resting
   bid can match only on its source network. The service verifies final deposits,
   checks 1Click success, pairs exact quantities and waits for both device votes
   on `lock`. The contract checks distinct references, matching amounts,
   destination, mode and available unreserved ledger balance. An unmatched
   cancellation, expiry or lost target uses `mirror=null` for a return to the
   original payer including the fee, less irreversible network costs.
3. Direct orders enter `Matched`. For `AwaitingFill`, an independent taker
   supplies exactly `mirror.output` in the destination representation via
   [NEP-245](https://github.com/near/intents/blob/2709cb80e6ad38bb73c6ffe4708a29e9b644ad84/contracts/defuse/src/contract/tokens/nep245/core.rs).
   The contract implements the [escrow swap](https://github.com/near/intents/tree/2709cb80e6ad38bb73c6ffe4708a29e9b644ad84/contracts/escrow-swap)
   pattern. Only `intents.near` can report the transfer. The contract pays
   the input budget to the actual taker and waits for success before matching.
   Arrange liquidity independently. A preview guarantees no fill. Until a
   fill arrives the two devices may call `cancel_unfilled` with `{"id":"…"}`.
   The contract refunds the buyer and the worker returns EVER after confirmation.
4. Only two agreeing finalized `Matched` reads for the exact terms enable the
   EverWallet worker. Both devices verify the fresh EVER payout and receiving
   credit before `release`. The contract calls
   [ft_withdraw](https://github.com/near/intents/blob/2709cb80e6ad38bb73c6ffe4708a29e9b644ad84/contracts/defuse/src/contract/tokens/nep141/withdraw.rs)
   to the fixed NEAR recipient (register token storage first) or burns through
   the [PoA token](https://github.com/near/intents/blob/2709cb80e6ad38bb73c6ffe4708a29e9b644ad84/contracts/poa/token/src/lib.rs)
   using `WITHDRAW_TO:<address>`. For `Bridging` or `Returning` both operators
   must independently trace that burn to the final external transaction and
   verify the token, recipient, finality and amount (at least the seller's net,
   or the payer's refund less bridge costs). Then each calls `delivered` with
   `{"id":"…","receipt":"…"}` using the same destination hash.
5. The contract automatically sends the 3% in the original token to the
   configured fee account **on the Intents ledger** after successful delivery.
   The operator can withdraw separately. The backend marks the fee collected
   only at `Settled`. Refunds charge no service fee.

### Device commands

Export the untrusted proposal from the matching database, substituting the
trade UUID for the `psql` variable `trade`. Use `psql -At` to get a JSON file.

```sql
SELECT jsonb_build_object('order',jsonb_build_object(
  'id',t.body->'vault_order','terms',t.body->'vault_terms',
  'swap',t.body->'vault_swap','gross',t.body#>'{fee_policy,gross_units}'),
  'reference',s.ever_reference)
FROM otc_p2p_trades t JOIN otc_temp_settlements s ON s.trade_id=t.id
WHERE t.id=:'trade';
```

On each device build `approved.json` independently in the shape of the inner
`order` object. Validate each address, ledger asset, exact integer amount,
deposit hash, original authorization and bridge cost against independent
records. Never copy the export into the approved file. Re-export after EVER
delivery for the release. The verifier reads public endpoints and emits
unsigned arguments. It opens no listener or DB connection.

```sh
target/debug/pay3flow-otc --verify-intents approved.json < proposal.json > review.json
cat review.json
```

After reviewing, set `vault` to the trusted deployment, `device` to this
device's NEAR account and `method` to the expected `lock` or `release`.
For a manual `delivered`, `cancel_unfilled` or `revoke` use the corresponding
reviewed JSON arguments. Only the first voter can revoke its outstanding vote
with `{"id":"…"}`. Never pipe server output into a signer.

```sh
args=$(jq -ec --arg v "$vault" --arg m "$method" 'select(.vault==$v and .method==$m) | .args' review.json)
near contract call-function as-transaction "$vault" "$method" json-args "$args" \
  prepaid-gas '280 Tgas' attached-deposit '0 NEAR' sign-as "$device" \
  network-config mainnet sign-with-keychain send
```

A taker uses its own ledger balance, account `taker`, order `id`, destination
`asset` and atomic `output` from the finalized swap order.

```sh
fill=$(jq -nc --arg receiver_id "$OTC_INTENTS_SWAP_VAULT" --arg token_id "$asset" \
  --arg amount "$output" --arg msg "$id" '{receiver_id:$receiver_id,token_id:$token_id,amount:$amount,msg:$msg}')
near contract call-function as-transaction intents.near mt_transfer_call json-args "$fill" \
  prepaid-gas '280 Tgas' attached-deposit '1 yoctoNEAR' sign-as "$taker" \
  network-config mainnet sign-with-keychain send
```

### Recovery

Check `order` on the contract, both RPCs, `otc.intents.*` and
`otc_temp_settlements.last_error`. Anyone can retry `progress` with only the
order ID in `Unconfirmed`, `SolverDue`, `PayoutDue`, `RefundDue` or `FeeDue`.
The contract determines the action, amount and receiver. Only an explicit zero
withdrawal result permits a new withdrawal. A partial or missing result,
disagreement, bridge delay or fee increase must be investigated. A resting
order uses a provisional address for pricing. Recheck actual fees before
approval. If costs rise, wait for adequate coverage. If a bridge delivers
less than net, resolve the shortfall before attesting delivery. There is no
arbitrary recovery transfer. Never pay twice or reuse a deposit address.
