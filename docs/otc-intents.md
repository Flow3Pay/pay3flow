# NEAR Intents escrow for funded OTC orders

The buyer funds a single-use [1Click deposit](https://docs.near-intents.org/api-reference/oneclick/request-a-swap-quote).
The recipient on the NEAR Intents ledger is an order contract deployed from
[`contracts/otc-intents`](../contracts/otc-intents/src/lib.rs). The stablecoin
balance belongs to that contract's account on `intents.near`. The OTC service
has no stablecoin signing key or gas treasury. The seller deposits native EVER
into a fresh EverWallet as before. The browser still uses the existing
[funding API, QR flow and order tracker](otc-service.md#background-p2p-orders).

## Amounts and settlement

The contract admits six-decimal USDT and USDC representations from Ethereum,
Solana and NEAR. It holds the original ledger token until withdrawal. This
also permits same-chain orders when no conversion to the NEAR-native token
is available. A different receiving network needs a selected, matching ask
and an executable route for the same symbol. A resting bid can only match a
seller on its own network.

1. Before showing the address, the independent observer requests an exact-output
   withdrawal preview and a single-use exact-output deposit to the contract.
   The service fee for any order is **3% of the seller's net**, rounded up
   once to the next atomic unit. In six-decimal units the formula is
   `ceil(net × 3 / 100)`. For example, before other costs, 5 USDT requires
   **5.15 USDT**, while 11.889 USDT requires **12.24567 USDT**.
   Positive route costs and the existing, optional WalletConnect supplement
   increase the deposit. Only the supplement joins the service fee. The wallet
   must send exactly `leg.transfer_amount` before expiry.
2. The observer checks the chain transfer and the successful 1Click credit,
   including the source hash, deposit address, ledger token, recipient and
   amount. It checks EVER through independent Everscale readers and rejects
   deposits from before the contract opened the order. Only funded
   orders with both payout addresses can match. The contract locks each side
   to one mirror with the same quantities. PostgreSQL records the match and
   waits for that lock before allowing the EVER worker to sign.
3. After final EVER delivery to the buyer, the observer checks the outgoing
   message and receiving credit again. The payment must be at least as recent
   as the on-chain match. It requests a withdrawal to the seller
   with the reserved budget and checks that the minimum output covers the net.
   The contract calls [NEP-245 `mt_transfer`](https://github.com/near/intents/blob/main/contracts/defuse/src/contract/tokens/nep245/core.rs)
   on `intents.near` to fund that route. 1Click executes any conversion and
   destination-chain withdrawal. The chains do not settle atomically.
4. Only confirmed delivery to the seller releases the fee. The contract sends
   it to the configured NEAR account **on the Intents ledger** in the deposited
   asset. The operator withdraws separately from that account. A successful
   callback settles both orders. A failed fee transfer can retry without
   paying the seller twice.
5. Before matching, cancellation, loss of a selected offer or expiry returns
   the locked balance including the fee to the original payer, less withdrawal
   costs. The EVER worker handles EVER returns. A fully refunded 1Click
   withdrawal to the vault permits a new quote for the same obligation.
   Partial returns, disagreements, missing evidence or insufficient liquidity
   stay pending. Investigate `otc.intents.*`, `otc_temp_settlements.last_error`,
   the vault's `order` view and 1Click status before taking recovery action.
   Never send a second deposit to an existing address.

## Build and verify

From the repository root with Rust and Node installed, run

```sh
rustup target add wasm32-unknown-unknown
cargo build --locked --release --target wasm32-unknown-unknown \
  --manifest-path contracts/otc-intents/Cargo.toml
cargo test --locked --manifest-path contracts/otc-intents/Cargo.toml
node experiments/otc-intents-wasm.mjs
```

The artifact is
`contracts/otc-intents/target/wasm32-unknown-unknown/release/otc_intents.wasm`.
The Node check executes the compiled ABI against a simulated NEAR host.
The database tests need an isolated PostgreSQL database with schema creation
privileges. Set `OTC_TEST_DATABASE_URL` and run

```sh
cargo test -p pay3flow-otc --lib background_ -- --include-ignored --test-threads=1
cargo test -p pay3flow-otc --lib qr_ -- --include-ignored --test-threads=1
cargo test -p pay3flow-otc --lib vault::
cargo test -p pay3flow-otc --lib solana_bid_pays -- --ignored
```

## Deployment and trust boundaries

Use three distinct accounts for the vault, observer and fees. These example
names must be replaced by accounts under the operator's control. Configure
the OTC and users services with public values only.

```sh
export OTC_CONFIG_FILE=/etc/pay3flow/otc.json
export OTC_INTENTS_VAULT=escrow.example.near
export OTC_INTENTS_SPONSOR_URL=https://observer.example.org/v1/order
export OTC_FEE_RECIPIENTS='["near=fees.example.near"]'
```

Use the corresponding `PAY3FLOW_OTC_*` inputs for the deployment renderer.
Set `public_offers_enabled` and `p2p_enabled` to true, `demo` to false, and
configure the relay origin, approved EverWallet hashes, persistent session
and encryption secrets, token catalog and independent mainnet readers.
Provide two URLs each for `ethereum_rpc`, `everscale_graphql`,
`p2p_chain_rpcs.near` and `p2p_chain_rpcs.solana` in the
[OTC configuration](../otc/otc.example.json). Set `min_usdt` to the desired
order minimum. The default is 30. Set it to `"0.000001"` to allow any positive
six-decimal amount within the order limits and available 1Click routes.
The legacy Ethereum route floor does not apply. To disable the WalletConnect supplement
set `OTC_CONNECTION_FEE_USDT=0` consistently on all services.

Deploy from a separate administration machine. Use a fresh account, authorize
initialization as the vault itself and supply the same fee address as the
`near=` entry. For example, with NEAR CLI and an authorized deployment key,
use the following transaction after reviewing the code and network.

```sh
export OTC_OBSERVER_ACCOUNT=observer.example.near
fee_account=$(printf '%s' "$OTC_FEE_RECIPIENTS" | jq -er '.[] | select(startswith("near=")) | ltrimstr("near=")')
init=$(jq -nc --arg observer "$OTC_OBSERVER_ACCOUNT" --arg fee_recipient "$fee_account" '{observer:$observer,fee_recipient:$fee_recipient}')
near contract deploy "$OTC_INTENTS_VAULT" use-file \
  contracts/otc-intents/target/wasm32-unknown-unknown/release/otc_intents.wasm \
  with-init-call new json-args "$init" prepaid-gas '50 Tgas' attached-deposit '0 NEAR' \
  network-config mainnet sign-with-keychain send
near contract call-function as-read-only "$OTC_INTENTS_VAULT" config json-args '{}' network-config mainnet now
```

Verify the deployed code and `config` before enabling deposits. Remove full
access keys from the vault after review to prevent replacement code or direct
transfers. This is irreversible. The contract has no upgrade or owner withdrawal
method. Changing the fee account or observer account requires a new deployment
after draining old obligations. Keep the observer account's administrative
access offline so its restricted key can be rotated.

Run `pay3flow-otc --intents-sponsor` on an independently administered host.
Use the same public configuration, endpoints, fee settings and EVER reserve.
Set `OTC_OBSERVER_ACCOUNT` and inject `OTC_OBSERVER_FUNCTION_KEY` **only there**.
Use a finite-allowance NEAR function-call key restricted to the vault and
exactly `open,credit,pair,dispatch,returned,delivered`. Each signed call attaches
zero NEAR. The observer checks the permission and vault configuration at startup.
`NEAR_INTENTS_JWT` is optional for 1Click. The listener binds to
`127.0.0.1:8097/v1/order`. Publish it only through an authenticated, rate-limited
HTTPS proxy with private ingress, for example a mutually authenticated service
mesh. Restrict callers and egress. Keep observer secrets, database credentials
and the fee wallet on separate systems. Never share the observer key through
the application env files.

There is no platform gas top-up on Ethereum, NEAR or Solana. Users still pay
their own sending-chain costs. The observer sponsors NEAR transaction gas.
Provision the vault for code and persistent per-order storage plus one
yoctoNEAR per ledger transfer. Monitor balances, allowance and request volume.
Each order consumes storage even if the user abandons the deposit.

The observer is trusted to attest external receipts and select the withdrawal
account for the bound destination. Its compromise can divert withdrawals.
The vault enforces amounts, phases and the fixed fee account, but cannot
verify 1Click or Everscale on its own. A compromised application can also
mislead users before signing, supply a wrong initial QR destination, disrupt
settlement or expose the retained EVER keys. Verify the deposit instructions
and use independent monitoring. Test a complete funded round trip and a
refund in an isolated deployment before accepting customer funds.

## Migration

Pause new orders. Reconcile existing trades with the old configuration on an
isolated recovery host. `OTC_LEGACY_DRAIN=1` is mutually exclusive with the
vault and sponsor settings. The old `OTC_TEMP_WALLETS` switch cannot enable
new stablecoin wallets. Preserve the records needed for recovery outside
the public service, retire old treasury credentials and remove legacy key
material from the accessible database and backups before cutover. A process
with the old database and encryption key can still recover old secrets.
Apply the backend migrations, then enable the vault on a clean deployment.
Missing vault configuration disables new funded orders.
