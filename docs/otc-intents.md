# NEAR Intents custody for funded OTC orders

The [terminal and funding API](otc-service.md#background-p2p-orders) keep the
existing wallet, QR and tracking flow. The seller deposits EVER into a fresh
EverWallet. The buyer sends a single exact amount to a 1Click deposit address.
Its recipient is one of two immutable NEAR accounts on the `intents.near`
ledger. OTC never receives a stablecoin key or a gas treasury.

## What is trusted

The [NEAR contracts](../contracts/otc-intents/src/lib.rs) have no admin
withdrawal, upgrade or application key. Each accepts settlement instructions
only from one implicit account. Its Ed25519 key is held in shares by an
Internet Computer (IC) subnet. The [verifier canister](../contracts/otc-verifier/src/gateway.rs)
requests a threshold signature only over a NEAR transaction it constructs
itself. It fixes the contract, method, arguments, gas and zero attached deposit.
OTC supplies the current nonce and block, relays bytes and reads final state.
No Pay3Flow operator, device, separate observer or sponsor process participates
in the order loop.

NEAR contracts cannot directly fetch the Everscale transactions or 1Click
status. [Signed intents](https://github.com/near/intents/blob/2709cb80e6ad38bb73c6ffe4708a29e9b644ad84/contracts/defuse/src/intents.rs)
provide no proof of EVER receipt. The verifier uses [replicated HTTPS outcalls](https://docs.internetcomputer.org/guides/backends/https-outcalls)
and [threshold Ed25519 signing](https://docs.internetcomputer.org/guides/chain-fusion/solana).
This adds a consensus and oracle assumption. It is neither an Everscale
validator light client nor an atomic exchange. Trust the IC subnet, the two
independent providers pinned per chain, 1Click and its selected bridge, the ledger
and deployed code. A public RPC endpoint may rate limit replicated requests.
Test the chosen readers for consensus, latency and capacity before enabling
a pair. A reader outage or disagreement stops progress.

The protection applies to genuine registered instructions and credited funds.
The matcher can stop relaying, force a refund to the proven payer before a lock,
consume cycles or gas, or steal the retained EverWallet secrets. It cannot
rewrite registered payees, invent a receipt or choose a withdrawal destination.
An already compromised website can lie **before** a deposit, including showing
a different address or collecting a key for different terms. A compromised
origin can also misuse a browser key while its QR address is pending. Independently
verify the application, deployment and funding instructions. Do not assume this
protects the EVER keys or the integrity of the website.

## Generate, test and deploy once

Build on a trusted device from the repository root. Use Rust, Node, jq,
[dfx](https://docs.internetcomputer.org/) and the [NEAR CLI](https://github.com/near/near-cli-rs).
Record the source revision and hashes of all three artifacts.

```sh
rustup target add wasm32-unknown-unknown
scripts/build-otc-intents.sh
sha256sum contracts/otc-intents/target/otc-{direct,swap}.wasm
cargo test --locked --manifest-path contracts/otc-intents/Cargo.toml
cargo test --locked --manifest-path contracts/otc-intents/Cargo.toml --features swap
node experiments/otc-intents-wasm.mjs
cargo test --locked --manifest-path contracts/otc-verifier/Cargo.toml
cargo build --locked --release --target wasm32-unknown-unknown --manifest-path contracts/otc-verifier/Cargo.toml
sha256sum contracts/otc-verifier/target/wasm32-unknown-unknown/release/otc_verifier.wasm
```

The Node test runs both compiled ABIs in a simulated NEAR host. For the
matching and worker fixtures set `OTC_TEST_DATABASE_URL` to an isolated
PostgreSQL database with schema creation privileges and run
`cargo test -p pay3flow-otc --lib otc::tests::vault -- --ignored --test-threads=1`.

The PocketIC integration test installs the actual verifier Wasm, simulates
HTTPS receipts, and verifies the signature, receiver, nonce and single
zero-deposit action. Use a local [PocketIC 16.1 binary](https://github.com/dfinity/pocketic/releases/tag/16.1.0).

```sh
export POCKET_IC_BIN=/absolute/path/to/pocket-ic
pic=$(mktemp -d)
npm install --prefix "$pic" --ignore-scripts @dfinity/pic@0.25.0
NODE_PATH="$pic/node_modules" node experiments/otc-verifier.cjs
```

The QR browser tests cover reload, destination signatures and connected
wallets. For a local run with limited memory, install frontend dependencies
and Chromium, then start the focused Vite server from the repository root.

```sh
(cd pay3flow-svelte-frontend && pnpm install --frozen-lockfile && node scripts/build-hot-kit.mjs)
GOMEMLIMIT=220MiB GOMAXPROCS=1 node experiments/otc-qr-server.mjs
```

Run the following in a second terminal and stop Vite after the run.

```sh
cd pay3flow-svelte-frontend
pnpm run test:e2e tests/otc-public-offers.spec.ts --workers=1 \
  -g 'guest QR|QR .*connected asks|QR near deposits|QR deposit does not try|empty payout opens'
```

### Deployment

Create two fresh funded NEAR contract accounts without prior Intents keys or
delegations, and separate fee and liquidity accounts. Replace all examples.
The verifier token is random quota access for OTC. It confers no authority
to withdraw or bypass proof checks. Keep it out of logs and source control.

```sh
export OTC_CONFIG_FILE=/etc/pay3flow/otc.json
export OTC_VERIFIER_TOKEN=$(openssl rand -hex 32)
export OTC_INTENTS_VAULT=direct.example.near
export OTC_INTENTS_SWAP_VAULT=swap.example.near
export OTC_FEE_RECIPIENTS='["near=fees.example.near"]'
```

On the deployment device, create a funded IC identity and set the eight
HTTPS URLs below to two independently operated mainnet providers per chain.
Use Everscale GraphQL and JSON-RPC elsewhere. The URL configuration is
immutable. Use endpoints suitable for public deployment. Check the module
hash and the returned 64-hex-digit account. Fund this fresh implicit NEAR
account by transfer for gas. Never import a signing key on the server.

```sh
cd contracts/otc-verifier
access=$(printf '%s' "$OTC_VERIFIER_TOKEN" | sha256sum | cut -d' ' -f1)
cfg=$(jq -nc --arg direct "$OTC_INTENTS_VAULT" --arg swap "$OTC_INTENTS_SWAP_VAULT" \
  --arg access_sha256 "$access" --arg a "$EVER_GRAPHQL_A" --arg b "$EVER_GRAPHQL_B" \
  --arg c "$NEAR_RPC_A" --arg d "$NEAR_RPC_B" --arg e "$ETH_RPC_A" --arg f "$ETH_RPC_B" \
  --arg g "$SOL_RPC_A" --arg h "$SOL_RPC_B" \
  '{direct:$direct,swap:$swap,access_sha256:$access_sha256,rpcs:{everscale:[$a,$b],near:[$c,$d],ethereum:[$e,$f],solana:[$g,$h]}}')
dfx deploy otc_verifier --network ic --argument "($(jq -n --arg cfg "$cfg" '$cfg'))"
canister=$(dfx canister id otc_verifier --network ic)
verifier=$(dfx canister call otc_verifier activate '()' --network ic | cut -d'"' -f2)
dfx canister status otc_verifier --network ic
cd ../..
```

Sign the NEAR deploy and initialization as each contract account in one
transaction. Set the fixed liquidity provider on the swap contract only.

```sh
lp=liquidity.example.near
fee=$(printf '%s' "$OTC_FEE_RECIPIENTS" | jq -er '.[] | select(startswith("near=")) | ltrimstr("near=")')
for mode in direct swap; do
  vault=$OTC_INTENTS_VAULT
  if [ "$mode" = swap ]; then vault=$OTC_INTENTS_SWAP_VAULT; fi
  init=$(jq -nc --arg v "$verifier" --arg c "$canister" --arg fee "$fee" --arg lp "$lp" --arg mode "$mode" \
    '{verifier:$v,canister:$c,fee_recipient:$fee,liquidity_provider:(if $mode=="swap" then $lp else null end)}')
  near contract deploy "$vault" use-file "contracts/otc-intents/target/otc-$mode.wasm" \
    with-init-call new json-args "$init" prepaid-gas '50 Tgas' attached-deposit '0 NEAR' \
    network-config mainnet sign-with-keychain send
  near contract call-function as-read-only "$vault" config json-args '{}' network-config mainnet now
  near account list-keys "$vault" network-config mainnet now
done
```

Verify the deployed code hash, `version=3`, verifier, canister, fee account and
`swap=false` or `true` respectively. **Before enabling deposits**, remove
*all* keys on each contract account, including function-call keys. Deleting
the last full-access key is irreversible. Use the last full-access key to
remove itself, after removing all others. Repeat the following for each
contract with its actual account and public keys.

```sh
near account delete-keys "$vault" public-keys "$public_keys" network-config mainnet sign-with-keychain send
near account list-keys "$vault" network-config mainnet now
```

Both key lists must be empty. **Remove every IC controller** after checking
the deployed Wasm and the configuration. This disables upgrades and is also
irreversible. Remove any other controller first. Save the canister ID and
check the public controller list after removal.

```sh
cd contracts/otc-verifier
dfx canister update-settings otc_verifier --network ic --remove-controller "$(dfx identity get-principal)"
dfx canister info otc_verifier --network ic
cd ../..
```

Keep the fee and liquidity account keys offline. A configuration or code
change requires a fresh deployment and draining the old orders first.
Budget for IC cycles (outcalls, signatures and persistent state), NEAR gas
in the implicit account, storage and one yoctoNEAR per ledger call in the
vaults. Monitor balances and replenish before exhaustion. Users pay their
sending-chain gas. The automatic path requires available capacity, funds
and liquidity. Losing state or allowing a canister to be deleted can strand
funds. No operator has an emergency withdrawal key.

## Configure and migrate

Use the corresponding `PAY3FLOW_OTC_*` inputs in the deployment renderer.
Set `public_offers_enabled` and `p2p_enabled` true, `demo` false and configure
the relay, session and EVER encryption secrets, approved EverWallet hashes and
token catalog. Provide independent mainnet pairs for `ethereum_rpc`,
`everscale_graphql`, `p2p_chain_rpcs.near` and `p2p_chain_rpcs.solana` in the
[configuration](../otc/otc.example.json). NEAR reads are required on every
route. `NEAR_INTENTS_JWT` is optional for 1Click. Only the OTC service needs `OTC_VERIFIER_TOKEN`.
It sends the token to the configured IC gateway in a bearer header.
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

## Registration and QR orders

OTC registers each unique deposit address, order ID, target, direction,
amounts, network, payer if known and destination before issuing instructions.
The verifier checks source inclusion times against registration. For a QR
order with a missing payout address the browser creates a non-exportable
Ed25519 key in IndexedDB and includes its base64 public `destination_key`.
The existing confirmation signs the four UTF-8 lines `pay3flow/otc/v3`,
funding UUID, deposit recipient and canonical payee joined by LF, without a
trailing LF. Solana preserves case. Submit the base64 `signature` to the
address endpoint. The verifier permits only one destination. A missing
sender is established from the transfer itself. Finish address entry on the
original browser before closing it. An incomplete order expires into the
existing refund path. A fully specified order needs no further browser session.

## Amounts and automatic settlement

1. Both contracts accept [specific USDT and USDC representations](../core/wallets/src/intents_asset.rs)
   on Ethereum, Solana and NEAR. The service fee in atomic units is
   `ceil(net × 3 / 100)` for any net, with no connector surcharge. For example
   5 USDT costs 5.15 before infrastructure costs and 11.889 costs 12.24567.
   A dry 1Click exact-output quote from Intents to the destination chain
   prices the outbound reserve for Ethereum or Solana. A cross-network order
   also uses a dry preview to price the taker's input budget. The executable
   inbound quote credits the contract with the **same asset** from the
   origin chain. Only the swap vault exchanges assets. The buyer sends
   exactly `gross_units`, including the input budget, service fee and inbound
   costs. `route_cost_units` excludes the fee. With 0.025 outbound and 0.001
   inbound cost the direct 5 USDT example requires **5.176 USDT**.
2. A cross-network buyer needs a specific compatible funded seller. A resting
   bid can match only on its source network. The service verifies final deposits,
   checks 1Click success and pairs exact quantities. The verifier rechecks
   the finalized stablecoin transfer, 1Click credit, seller's incoming
   message and outgoing quote against the registered terms before signing `lock`.
   For external delivery the verifier looks up a pending, unused 1Click
   exact-input quote. It requires the same token on both sides, a fixed amount
   and recipient, at least the seller's net, no app fees and refunds to the
   vault on Intents. It binds the unique deposit account to this order and
   direction. More than 15 minutes must remain before the earliest deadline
   or inactivity cutoff. The vault stops using the quote 10 minutes early.
   The contract checks distinct references, matching amounts,
   destination, mode and available unreserved ledger balance. An unmatched
   cancellation, expiry or lost target uses `mirror=null` for a return to the
   original payer including the fee, less irreversible network costs.
3. Direct orders enter `Matched`. The swap variant allocates the exact
   destination output from standing liquidity or accepts a full fill via
   [NEP-245](https://github.com/near/intents/blob/2709cb80e6ad38bb73c6ffe4708a29e9b644ad84/contracts/defuse/src/contract/tokens/nep245/core.rs).
   It follows the [escrow swap](https://github.com/near/intents/tree/2709cb80e6ad38bb73c6ffe4708a29e9b644ad84/contracts/escrow-swap)
   pattern. Only `intents.near` can report a fill. The vault pays the input
   budget to the actual provider and waits for success before matching.
   An unfilled `AwaitingFill` order expires after 1,800 seconds. The worker
   triggers `cancel_unfilled` and returns EVER after the stablecoin refund.
4. Two agreeing finalized `Matched` reads with the exact terms enable the
   existing EverWallet worker. The verifier checks the external message hash,
   successful send, one outgoing message with exact value, sender and
   recipient, and linked final non-bounced positive receiving credit on
   both readers. The vault checks the send timestamp against the actual
   match and consumes the proof once. The contract calls
   [ft_withdraw](https://github.com/near/intents/blob/2709cb80e6ad38bb73c6ffe4708a29e9b644ad84/contracts/defuse/src/contract/tokens/nep141/withdraw.rs)
   to the fixed NEAR recipient (register token storage first). For Ethereum
   and Solana the contract uses `mt_transfer` to fund the verified 1Click
   account on Intents. This lets 1Click select the current bridge, including
   [assets migrated to Omni Bridge](https://github.com/defuse-protocol/sdk-monorepo/blob/983d2ac35f67d2def9e3740f75add05e0c5d00d9/packages/intents-sdk/src/constants/poa-tokens-migrated-to-omni-bridge.ts).
   For `Bridging` or `Returning`, the verifier follows that account's successful
   quote to the final ERC-20 log or SPL balance change. It verifies the asset,
   recipient and amount before signing `delivered`. The seller must receive at
   least the net. A refund must credit the payer after bridge costs.
5. The contract automatically sends the 3% in the original token to the
   configured fee account **on the Intents ledger** after successful delivery.
   The operator can withdraw separately. The backend marks the fee collected
   only at `Settled`. Refunds charge no service fee.

### Standing liquidity

For unattended swaps fund the configured provider on the Intents ledger
with each supported destination asset. Set `taker` to that provider,
`asset` to the full NEP-245 token ID, and `output` to the amount in atomic
units. Replenish as needed. Only free liquidity can be removed by that
provider with `remove_liquidity`. A third party may instead fill an individual
pending swap with its deposit ID as `msg` and exactly `mirror.output`.

```sh
taker=$lp
asset=nep141:usdt.tether-token.near
output=500000000
id=liquidity
fill=$(jq -nc --arg receiver_id "$OTC_INTENTS_SWAP_VAULT" --arg token_id "$asset" \
  --arg amount "$output" --arg msg "$id" '{receiver_id:$receiver_id,token_id:$token_id,amount:$amount,msg:$msg}')
near contract call-function as-transaction intents.near mt_transfer_call json-args "$fill" \
  prepaid-gas '280 Tgas' attached-deposit '1 yoctoNEAR' sign-as "$taker" \
  network-config mainnet sign-with-keychain send
```

### Recovery

Check `order` on the contract, both RPCs, `otc.intents.*` and
`otc_temp_settlements.last_error`. The relay automatically retries `progress`
in `Unconfirmed`, `SolverDue` or `FeeDue`. For `PayoutDue` or `RefundDue`
it retries `progress` after a zero NEAR withdrawal result, or requests a
verified `route` after an expired quote, failed ledger transfer or unfilled
swap. Cancelling a swap discards any seller quote. A new refund quote must
pay the proven sender. The vault determines the action, amount and receiver.

A resting order uses a provisional address for dry pricing. The Solana
estimate allows for creating an associated token account. The verifier
checks actual coverage before matching. If costs rise, the relay waits for
adequate coverage. After a successful ledger transfer, a partial delivery,
provider refund to the vault, missing receipt or disagreement stops settlement
and blocks fee collection. Investigate with the provider. Never pay twice
or reuse a deposit address. Debug tracing for verification and broadcasts is opt-in.
