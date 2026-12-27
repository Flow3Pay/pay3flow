# OTC temporary multi-chain wallets (custodial intermediaries)

This document is the implementation contract for Pay3flow temporary
intermediary wallets. It supersedes the previous “OTC never holds blockchain
signing keys” rule **for platform temp wallets only**. Customer and desk login
keys are still never uploaded. Cross-network conversion still uses NEAR Intents
as an exchange hop; the platform now owns the deposit/source addresses on that
hop.

Related baselines:

- [OTC multi-chain stablecoin requirements](OTC_MULTI_CHAIN_REQUIREMENTS.md)
- [OTC service](otc-service.md)
- [NEAR Intents routes](near-intents-routes.md)
- [Temporary wallet incident runbook](otc-temp-wallet-runbook.md)

Status: **partially implemented; production custodial enablement is not ready**.
The flag is off by default. Signed USD custody supports configured EVM
networks, NEAR, Solana and TON with two independent endpoints. Accept
serializes concurrent reuse of eligible USD deposit slots. The deposit wallet
sends a same-network payout directly. For a cross-network deal it funds the
exact-output Intents quote. Intents delivers to the booked payee when their
receiving wallet has custody turned off, or to the separate `usd_out` address
that pays the recipient after verifying the output balance. The worker stores
the signed envelopes and references before sending. The 3% fee is withheld
from the stablecoin side and sub-$1 balances stay on the reusable slot.

The `ever` temp deposit and forward worker exist, with the network reserve
included in the incoming amount and no 3% EVER fee. The API reports treasury
native balances and reasons a custody route is paused. Deal wallets that lack
the configured native reserve are funded from the permanent treasury by a
signed transfer persisted in `otc_temp_gas` before broadcast; a retry after an
ambiguous RPC response replays the same envelope. Accept requires the treasury
to hold two reserves so it can fund the deal wallet and still pay its own
transaction. Solana creates the payee's associated token account in the
payout transaction. NEAR adds the token contract's current NEP-145 storage
minimum and includes registration in the same transaction when needed. TON
pairs the signed inbound envelope with the wallet transaction and verifies
the recipient's jetton credit. A confirmed customer payout completes the
trade independently of fee collection and wallet recycling. Custody incidents
page the operator and EVM treasury replenishment uses the configured Intents
provider. Operators fund non-EVM treasuries.
Everscale payout now persists the exact signed external message before
broadcast and retries that message after an ambiguous send. The worker can
replace an expired message and records a failure if it reaches its attempt
limit. Do not enable production custody until the remaining gaps and
operational checklist in §10 are closed. TRON remains unsupported for OTC.
Operational recovery is in [the runbook](otc-temp-wallet-runbook.md). See §10 for
the checklist and §10.1 for the shipped code paths and deviations.

---

## 1. Why temporary intermediaries

### Problem

Small USDT/USDC deals lose money on bridge/network fees. Peer-to-peer direct
settlement and Intents-only deposits do not give the desk a place to:

- hold the **3%** service fee on-chain before sweeping;
- pay same-network USD from a funded deal wallet after the EVER delivery;
- recycle dust below **$1** without burning a useful address forever.

### Decision

For each accepted P2P deal the backend **creates, stores (encrypted), and
signs** temporary wallets. Users send assets to those addresses. After both
legs are funded and accepted, the backend signs outbound transfers:

- from USD temp → NEAR Intents or the same-chain payee;
- from Everscale temp → the USD seller’s main Ever wallet.

### Custody boundary

| Asset | Who holds keys |
| --- | --- |
| User main wallets | User only |
| Desk login / inventory proof wallets | External; not generated here |
| **Temp intermediaries** | **Backend** (ciphertext + per-row salt in Postgres) |
| Main p3f treasury / reserve / fee recipients | Operator-configured; same encrypt pattern or secure env |
| NEAR Intents deposit address | Provider/solver (not our key) |

---

## 2. Supported networks and identities

Canonical network ids (match `route_execution` / route engine aliases):

| Spec name | Canonical id | Family | Address/key support | OTC settlement |
| --- | --- | --- | --- | --- |
| ETH | `ethereum` | EVM secp256k1 | BIP44 `m/44'/60'/0'/0/i` | Yes, with two configured RPC endpoints |
| Polygon | `polygon-pos` | EVM | same EVM key/address as ethereum family | Yes, with two configured RPC endpoints |
| Avalanche C | `avalanche-c` | EVM | same EVM key/address as ethereum family | Yes, with two configured RPC endpoints |
| TRON | `tron` | secp256k1 + Tron address | Address derivation / Base58Check only for the address generator | No; excluded from OTC offers, temp deal plans, and payouts |
| Solana | `solana` | ed25519 | Solana pubkey Base58 | Yes, with two configured RPC endpoints |
| NEAR | `near` | ed25519 | implicit account hex | Yes, with two configured RPC endpoints |
| TON | `ton` | ed25519 | TON-friendly address encoding | Yes, with two configured RPC endpoints |
| Aptos | `aptos` | ed25519 | `0x` + 32-byte account | Not yet |
| Everscale (EVER leg) | `everscale` | ed25519 / EverWallet | reuse `m/44'/396'/…` pattern from evernode-multisig | EVER deposit/forward only |

Stablecoins: **USDT** and **USDC** only, identified as `(stablecoin, network)`
plus catalog asset id. An EVM `0x…` address never implies the network.

Aliases when accepting config/UI input: `polygon` → `polygon-pos`,
`avalanche` → `avalanche-c`, `sol` → `solana`, `eth` → `ethereum`.

---

## 3. Amount floors and fees

### 3.1 P2P product minimum

The P2P product minimum is the operator-configured `min_usdt` (default
`"30"` USDT/USDC). Per-network technical route minimums can raise this floor.
Private desk RFQs use the same configured minimum.

### 3.2 Technical Intents floors

`otc::config::minimum_stablecoin_units` and `GET /api/otc/p2p/assets`
`swap_minimums` remain authoritative for **routable** amounts. TRON is excluded
from OTC regardless of its configured route minimum. An amount may be positive and
still be rejected for a specific route with a clear 400 naming amount, network,
and technical minimum.

Effective rule:

```text
required = max(configured min_usdt, network/leg Intents technical floor)
```

### 3.3 Service fee

- P2P policy charges **3%** USDT (`p2p-3pct-usdt-v2`), USDC basis at 1:1.
  A payer using WalletConnect also pays the configured supplement.
- Under this design the **3% is withheld on the USD temp wallet** after Accept
  and funding, then swept via `sendcommission()` (or left as dust and recycled).
- Prefer collecting commission on the payment network without bridging a tiny
  fee through Intents.

---

## 4. How many temp wallets per deal

Let:

- `send_chain_usd` = network where the USD seller pays stablecoin into p3f;
- `get_chain_usd` = network where the EVER seller should receive stablecoin;
- Everscale always present for the EVER leg.

| Condition | Temp wallets | Roles |
| --- | --- | --- |
| Cross-network, output custody enabled | **3** | `ever`, `usd_in`, `usd_out` |
| Cross-network, Intents pays the booked recipient | **2** | `ever`, `usd_in` |
| `send_chain_usd == get_chain_usd` | **2** | `ever`, `usd` |

Examples:

- EVER ↔ USDT on Ethereum only → 2 wallets (`everscale` + `ethereum`).
- Pay USDT on Ethereum, receive USDT with custody on Polygon, EVER on Everscale → 3 wallets
  (`everscale` + `ethereum` + `polygon-pos`).

Creation happens **once at Accept**, idempotent on `(trade_id, role)`.

---

## 5. Key material, salt, and database

### 5.1 Generator API (logical)

```text
generate(chain) -> WalletMaterial
address(material) -> String
derive_next(parent) -> WalletMaterial   // create_based_on
sign_transfer(material, instructions) -> SignedTx
```

- One **BIP39 master seed** (or chain-family seed) per temp wallet row.
- Secrets only in memory (`zeroize`); never in logs or API responses.
- Public surface: `id`, `chain`, `address`, `role`, `status`.

#### 5.1.1 Required libraries (do not hand-roll chain crypto)

Implementers must use maintained chain SDKs for key derivation, address
encoding, transaction serialization, signing, and broadcasting. Hand-written
RLP/BCS/protobuf/cell encoders are not acceptable for a custodial path.

| Chain family | Required crate / project | Use for |
| --- | --- | --- |
| EVM (`ethereum`, `polygon-pos`, `avalanche-c`) | [`alloy`](https://github.com/alloy-rs/alloy) | secp256k1 keys, addresses, EIP-155/EIP-1559 transactions, RPC providers |
| Solana | [official Solana Rust client](https://solana.com/docs/clients/official/rust) (`solana-sdk`, `solana-client`, `spl-token`) | ed25519 keys, associated token accounts, transaction build/sign |
| NEAR | [`near-api-rs`](https://github.com/near/near-api-rs) | implicit accounts, Borsh transactions, NEP-141 calls, RPC |
| TON | [`tonlib-rs`](https://github.com/ston-fi/tonlib-rs) | wallet contracts, cells/BoC, external messages, signing |
| TRON | [`anychain-tron`](https://crates.io/crates/anychain-tron) | Address encoding for the general address generator only; no OTC custody or settlement |
| Everscale | existing `evernode-multisig` + `everscale-types` | EverWallet address and contract messages |
| Aptos | [`aptos-bcs`](https://crates.io/crates/aptos-bcs) | ed25519 account, BCS transaction, FA transfer (the SDK's own codec; see the note below on `aptos-sdk`) |

Pin versions in `backend/Cargo.toml` and cover each family with the round-trip
sign/verify tests in Phase B. The wired crates are `solana-sdk` + `spl-token`,
`near-api-types` (the types crate of near-api-rs; the `near-api` RPC client
needs OpenSSL/pkg-config, which the build image does not provide),
`anychain-tron` (address derivation only; TRON is excluded from OTC), `tonlib-core` (the pure-Rust part of tonlib-rs), `aptos-bcs`
and `alloy` for EVM. Avoid the native `tonlib` crate: it needs cmake and a
compiled tonlib, and the pure-Rust core builds everywhere the backend does.
`aptos-sdk` is not linked: every 0.4–0.8 release force-enables
`serde_json/arbitrary_precision`, which changes `serde_json::Value` and breaks
the BestChange provider's untagged number parsing. The Aptos module encodes the
canonical BCS layout with `aptos-bcs` (the SDK's own codec) and pins it with an
`aptos-sdk`-produced golden vector. The generator API above stays chain-neutral; the
SDK lives behind it so callers never depend on a concrete chain crate.

### 5.2 Encryption at rest

Reuse application `SECRETS_KEY`, but **not** as a single global AES key alone:

1. Generate per-row random `salt` (e.g. 16–32 bytes).
2. Derive key: `HKDF-SHA-256(ikm = SECRETS_KEY, salt = salt, info = "otc-temp-wallet-v1")` → 32 bytes  
   (acceptable interim: `SHA-256(SECRETS_KEY || salt)` if HKDF is deferred).
3. Encrypt plaintext seed/private key with **AES-256-GCM**.
4. Store `nonce || ciphertext+tag` as `key_ciphertext` (BYTEA or base64 text).

Rotating `SECRETS_KEY` requires a re-encrypt job; document that ops must not
lose the old key while active temps exist.

### 5.3 Table `otc_temp_wallets`

Suggested columns:

| Column | Type | Notes |
| --- | --- | --- |
| `id` | UUID PK | |
| `trade_id` | UUID FK → `otc_trades` | nullable for recycled pool wallets |
| `role` | TEXT | `ever` \| `usd` \| `usd_in` \| `usd_out` |
| `chain` | TEXT | canonical network id |
| `address` | TEXT | normalized |
| `derivation_index` | INT | for HD / `create_based_on` |
| `salt` | BYTEA NOT NULL | per-row |
| `key_ciphertext` | BYTEA NOT NULL | AES-GCM blob |
| `status` | TEXT | `active` \| `recycled` \| `deleted` |
| `parent_wallet_id` | UUID NULL FK | set when derived from dust parent |
| `created_at` / `updated_at` | TIMESTAMPTZ | |
| Unique | `(trade_id, role)` where `trade_id` NOT NULL | |

Soft-delete: `status = deleted`; do not hard-delete rows that may need forensic
decrypt. Optional later: wipe ciphertext after legal retention.

### 5.4 Main / reserve wallets

Operator env (names illustrative):

- `OTC_TEMP_WALLETS=1` feature flag (default off).
- Per-chain gas RPC already via `p2p_evm_rpcs` / `p2p_chain_rpcs`.
- Permanent treasury signing material uses the same salt+ciphertext table
  (`role = treasury`); legacy reserve rows are migrated in place.
- Accept checks native gas on each treasury that funds a reserved USD wallet.

---

## 6. End-to-end workflow (happy paths)

### 6.0 User-facing workflow

The **EVER buyer** sends stablecoin and receives EVER. The **EVER seller** sends
EVER and receives stablecoin. Either party can publish the offer.

1. The offer records the EVER amount, stablecoin, network and address. The
   taker chooses the route, confirms the terms and accepts the deal.
2. Accept freezes the terms and reserves the two or three temporary wallets
   for that route. It shows each party the address for their deposit.
3. The EVER buyer sends the gross stablecoin amount to `usd` or `usd_in`. The
   EVER seller sends EVER with the network fee reserve to `ever`. The chain
   observers can confirm either deposit first.
4. After confirming both deposits, the worker sends the booked EVER amount
   from `ever` to the buyer. It waits for the EVER transfer to confirm before
   releasing the stablecoin leg.
5. The USD worker pays the seller on the same network or submits the
   exact-output Intents deposit. Use the booked recipient and net amount below.
6. The worker records final customer delivery, sweeps fees and retires or
   recycles the temporary addresses (§7).

If the EVER deposit never arrives and the deal expires before a payout was
signed, the refund worker can return the stablecoin deposit to its payer.

### 6.1 Cross-network USD (`send_chain_usd != get_chain_usd`)

Accept reserves `ever` and `usd_in`. A recipient with custody enabled also
gets `usd_out` on the booked output chain. Accept uses the dry exact-output
quote to add `max(amountIn - net_units, 0)` to the payer's deposit as
`route_cost_units`. This cost is separate from the service and connection
fees. See the [deposit calculation](otc-service.md#wallet-custody-preference).

The worker funds the source wallet's
native gas and requests an exact-output quote for `net_units`. The quote uses
`usd_in` as the refund address and the booked `usd_out` or recipient address as
the destination. Input must fit the deposited stablecoin balance. The quote's
route costs can use part of the withheld fee.

The worker persists the quote, deposit address, memo, signed envelope and
transfer reference before broadcasting. After an Intents `SUCCESS`, the worker
checks the delivered amount against `net_units` and validates the booked
recipient. When the destination is `usd_out`, it verifies that wallet's token
balance, funds its gas and signs its transfer to the seller. Final delivery
unlocks fee settlement.

### 6.2 Same-network USD (`send_chain_usd == get_chain_usd`)

Accept reserves `ever` and `usd`. After confirmed EVER delivery, the worker
checks `usd` for the gross deposit, funds its native gas shortfall and signs
its direct transfer for `net_units` to the seller. The fee remains on `usd`
until the worker sweeps it. The direct payout uses the booked token and
recipient and can proceed without an Intents quote.

### 6.3 Failure and refund

| Failure | Action |
| --- | --- |
| User underpays / wrong asset | Stay unfunded; expire deal per `payment_seconds` |
| Intents FAILED/REFUNDED | Refund lands on `usd_in`; incident + manual or automated return to USD seller main |
| Partial Intents out | Keep USD delivery unresolved and reconcile the quote against the booked output |
| Signing/RPC failure | Attempt stays `unknown`/`failed`; idempotent retry with same idempotency key |
| Treasury gas below the acceptance threshold | HTTP 409 before reserving temporary wallets |

Timeouts must not mark success. Persist enough to resume after process restart
(quote id, deposit address, memo, temp wallet ids, last status).

---

## 7. Post-deal lifecycle

After principal settlement (USD delivered to EVER seller path + EVER delivered
to USD seller):

```mermaid
flowchart TD
  done[Settlement complete]
  bal{"USD temp balance less than 1 USD"}
  reuse[Return the same USD temp to the pool]
  fee[Sweep the remaining balance to the treasury]
  markOld[After confirmation retire the wallet and return native gas]
  based[Soft-delete and prepare the replacement]
  done --> bal
  bal -->|yes| reuse
  bal -->|no| fee --> markOld --> based
```

### Rules

1. Measure USD temp liquid balance in six-decimal stablecoin units.
2. Below $1, detach the USD wallet from the deal and keep the same address
   for the same token after rechecking its reserve. Both funding and
   acceptance lock the slot while attaching it.
3. At $1 or more, sweep the full remaining balance to the treasury. After the
   sweep confirms, mark the address inactive, return recoverable native
   gas and mark it deleted. Pool replacements can derive the next index
   with a fresh salt and ciphertext. See the [activation and closure
   runbook](otc-temp-wallet-runbook.md#5-recycle-pool-and-dust).
4. Mark the EVER temporary wallet `deleted` once its payout verifies.
5. Never log decrypted keys during lifecycle.

---

## 8. NEAR Intents hop (platform-signed)

Differences from today’s user-signed Intents deposit:

| Topic | Today | Temp-wallet design |
| --- | --- | --- |
| Who sends to `depositAddress` | User wallet | Backend from `usd_in` / `usd` |
| Refund address | User source | Temp address we control |
| Gas on source chain | User | Platform keeps gas on temp or sponsors from treasury |
| Fee 3% | Separate user fee transfer when possible | Withheld on temp; not bridged |

### 8.1 Gas policy for temp wallets

The platform treasury funds native gas for the temporary stablecoin wallets.
The EVER payer includes the EVER forward fee reserve in the booking deposit.

**Treasury gas thresholds (per EVM network):**

| Condition | Action |
| --- | --- |
| Treasury native balance ≥ `temp_gas_low_threshold` | No treasury refill |
| Treasury native balance < `temp_gas_low_threshold` | EVM worker requests an exact-output NEAR Intents swap for `temp_gas_target` |
| Treasury native balance < `temp_gas_reserve × 2` | Accept preflight blocks deals until enough native gas is available |

Defaults are `temp_gas_low_threshold=0.001` and `temp_gas_target=0.005`
in the network's native currency. Set both in the OTC configuration.

When a treasury falls below the low threshold, the worker:

1. Resolves the USDT source token and wrapped-native destination token on that
   same EVM network, including their Intents asset IDs and the source token
   contract.
2. Requests an exact-output quote for `temp_gas_target` native units.
3. Signs the source-token transfer from that chain's treasury, saving the
   signed envelope before broadcast, then polls the Intents status.

This treasury auto-swap currently applies to EVM networks only and requires
enough same-network USDT to pay the quote and transaction fee. Operators must
manually replenish NEAR, Solana and TON treasury native balances. Errors and
insufficient USDT are logged. See the [runbook](otc-temp-wallet-runbook.md#71-starting-capital-requirements)
for acceptance thresholds and readiness checks.

---

## 9. Observers, API surface, and flag

### Observers

Reuse [`backend/src/otc/chain/`](../backend/src/otc/chain/) patterns for EVM,
TON, Solana, Everscale. NEAR/Aptos may remain Intents-status-driven until
dedicated observers exist; inbound user→temp on those chains still needs a
defined verification path before marking funded.

### API (illustrative)

- Accept / deal details include `temp_wallets: [{ role, chain, address }]`.
- No private keys in any response.
- Staff/incident tools may show balances and statuses, not plaintext secrets.

### Feature flag

- `OTC_TEMP_WALLETS=0` (default): keep current non-custodial Intents/direct path.
- `OTC_TEMP_WALLETS=1`: enables only the EVM USD signer paths configured with
  two RPC endpoints; it does not enable unimplemented chains or auto-top-up.
- Demo and live DBs stay separate; do not flip live until §10 checklist is green.

---

## 10. Implementation checklist (for the executor)

### Phase A — Spec locked (this doc)

- [x] Product rules: configurable `min_usdt` floor, 2/3 wallets, 3% withhold,
      dust recycle
- [x] Custody + salt encryption described
- [x] Cross-chain and same-chain paths described

### Phase B — Generator crate/module

- [x] `generate` / `derive_next` / address helpers for EVM, TRON, Solana, NEAR,
      TON, Aptos and Everscale (`otc::temp_wallet`)
- [x] Chain SDKs from §5.1.1 wired in; no hand-rolled RLP/BCS/protobuf/cell
      encoding. EVM uses `alloy`; Solana uses `solana-sdk` + `spl-token`; NEAR
      uses `near-api-types` (`ft_transfer` Borsh transaction); TRON uses
      `anychain-tron` only for general address derivation; TON uses `tonlib-core`, the
      pure-Rust cell/wallet V4R2 library of tonlib-rs (the native `tonlib` crate
      needs cmake and a tonlib build, so it is not linked); Aptos uses
      `aptos-bcs` (fungible-asset entry function and signed BCS transaction);
      `aptos-sdk` itself is not linked because it force-enables
      `serde_json/arbitrary_precision` and breaks provider parsing, so an
      SDK-generated golden vector pins the byte layout
- [ ] Non-EVM broadcasters: the SDK signers return signed bytes, but no worker
      reads nonces/seqnos from those chains yet, so only EVM sources settle
- [x] Unit tests: BIP39/BIP44 vector, sign/verify round trip, salt round trip
- [x] Zeroize + no Debug on secret types

### Phase C — DB + crypto helper

- [x] Migration `otc_temp_wallets.sql` applied at startup
- [x] Encrypt/decrypt helper with per-row salt (interim `SHA-256(SECRETS_KEY || salt)`
      KDF, as §5.2 permits, plus AES-256-GCM)
- [x] Round-trip tests; key mismatch fails closed

### Phase D — Deal wiring

- [x] Accept creates the wallet set in §4 for configured EVM, NEAR, Solana and
      TON sources when custody is enabled. Repeated Accept uses the original
      deal and wallet set.
- [x] Deal payload exposes `temp_wallets`
- [x] Chain observers verify the deposits into the booked temporary addresses
- [x] Cross-chain: exact-output Intents quote, signed deposit from the temp,
      status polling, fee withhold/recycle on success
- [x] Same-chain direct pay: the net is paid directly from the buyer's
      temporary wallet, leaving the withheld fee on that wallet, and the sweep
      sends that fee to the treasury. Accept preflights treasury native gas
      before creating an address.
- [x] Attempts link `temp_wallet_id`: a custodial payment attempt stores the
      wallet row that received the deposit (`otc_p2p_attempts.temp_wallet_id`,
      nullable for legacy and non-custodial attempts; existing rows are
      backfilled from the payment leg address)
- [x] A row that fails ten attempts moves to terminal `stalled` instead of
      freezing in a live state; manual recovery is in the runbook

### Phase E — Lifecycle

- [x] Reuse one USD slot sequentially while its token balance is below $1;
      Accept locks the slot with `FOR UPDATE SKIP LOCKED`, so simultaneous deals
      cannot share a deposit address
- [x] At $1 accumulated token balance, sweep the full remaining balance and
      derive a child address; the swept address is soft-deleted after gas recovery
- [x] The withheld 3% is sent to the configured fee recipient; without one it is
      marked `fee_retained` for ops
- [x] `usd_out` is deleted when the USD leg terminates, and `ever` is deleted
      once the EVER forward is included (§7 rule 4); the funded USD input row is
      recycled. A `stalled`/`failed` EVER forward leaves the row for ops

### Phase F — P2P amount floors + docs/API

- [x] Enforce the configurable `min_usdt` P2P product floor alongside technical
      Intents floors
- [x] Expose the product floor as `min_stablecoin_amount`; expose technical
      route floors via `swap_minimums`
- [x] Document the product floor and OTC P2P endpoints in the service guide
      and OpenAPI
- [x] Revise “never holds signing keys” wording to the custody boundary in §1

### Phase G — Rollout

- [x] Flag off by default (`OTC_TEMP_WALLETS`, default `0`)
- [ ] Demo enablement + E2E on two-wallet and three-wallet paths
- [x] Incident runbook: stuck temp, Intents refund, reserve depletion
      ([`otc-temp-wallet-runbook.md`](otc-temp-wallet-runbook.md)); there is no
      operator CLI, so recovery is by fixing the blocker and letting the worker
      resume from a safe state
- [ ] Live enablement only with dual RPC, fee recipients, and reserve balances

---

### 10.1 Implementation status as of 2026-11-21

This subsection records the first custody rollout. See the status at the top
and the [runbook](otc-temp-wallet-runbook.md) for current behavior.

The custody layer only creates temp wallets when an EVM signer can sweep them:
the payer must be on Ethereum/Polygon/Avalanche, two RPC endpoints and a fee
recipient on that network must be configured, and the flag must be on.

- Accept creates two wallets for same-network deals and three for cross-network
  deals on supported EVM chains. Cross-network `usd_in` deposits through NEAR
  Intents to `usd_out`; the output temp then pays the deal recipient. Same-
  network payouts are sent from the permanent treasury while the full payer
  deposit remains on the USD temp. The quote must deliver exactly the deal's
  `net_units`, and its required input cannot exceed the gross deposit.
- `otc::temp_settle` claims the payout, checks the source token balance and
  native gas, then either pays from treasury or submits the Intents deposit.
  The settlement row stores `deposit_address`, `deposit_memo`, `quote_id`,
  `source_units` and `minimum_units`, so a restart resumes polling
  (`intents_submitted`) instead of quoting again. Cross-network output signing
  persists the signed envelope and hash before broadcast; a restart re-broadcasts
  the same envelope until a receipt is known.
- On Intents `SUCCESS` the worker records the fee as collected. If the
  remaining token balance is below $1, it detaches the address into the reusable
  pool so later fees accumulate on the same slot. At $1 or more it sweeps the
  full remaining balance to the configured recipient and creates a child slot.
  `REFUNDED` stops the worker in `intents_refunded`
  (funds are back on the temp wallet for ops); `FAILED` stops it in `failed`.
- The EVER leg is custodial: when Accept reserved an `ever` row, the payout
  handoff points the EVER payer at `temp_ever`, and a worker forwards the
  booked amount to `ever_payee` only after the USD settlement is `settled` or
  `fee_retained` and the payer's deposit attempt is verified. It signs an
  EverWallet ABI 2.0 external message (ed25519 over the body without the
  513-bit signature prefix, StateInit attached) and publishes it through the
  Everscale GraphQL `sendMessage` mutation. State lives in
  `otc_temp_settlements.ever_state/ever_reference/ever_error/ever_attempts`;
  the trade stays `delivery_pending` until the forward is included.
- Treasury-to-deal-wallet gas funding is implemented with a persisted signed
  envelope (`otc_temp_gas`); a retry replays the same transaction. Solana
  re-signs only after both configured RPCs report an unknown signature and an
  expired blockhash. Metrics
  expose `pay3flow_otc_custody_gas_funding{state}` and
  `pay3flow_otc_custody_stalled_settlements` for alerting. The alert tick also
  raises a P1 incident per live deal that stalls (`custody:<trade>`) or whose
  gas funding fails (`custody-gas:<trade>:<role>`), so the page goes out
  through `alert_webhook` without a metrics scrape. Not implemented: automatic
  top-up of the treasury itself from collected fees and a way to abandon a
  stuck claim by hand (stale claims release on their own after two minutes).
  A funded Intents swap that remains `PENDING`
  for two hours moves to `stalled` for manual reconciliation; the quote window
  itself is not yet consumed as an exact status deadline.
- Settlement for Solana, NEAR, TON and Aptos has SDK-built signed
  transactions but still no nonce/seqno reader or broadcaster, so those sources
  keep the legacy direct/routed flow.
- A permanent treasury is generated and sealed for each configured EVM temp
  network. Accept preflights its stablecoin balance and native gas for a
  same-network deal and returns a 409 before creating an address when it cannot
  front the net. Fees are swept back to treasury.
- Phase G: demo/live enablement and end-to-end runs are not done; the incident
  runbook exists at [`otc-temp-wallet-runbook.md`](otc-temp-wallet-runbook.md).

| Piece | Location |
| --- | --- |
| Key generation, derivation, addresses | `backend/src/otc/temp_wallet.rs` |
| Solana address and SPL transfer signing | `backend/src/otc/temp_wallet/solana.rs` |
| NEAR implicit address and NEP-141 signing | `backend/src/otc/temp_wallet/near.rs` |
| TRON address derivation (general generator only; no OTC role) | `backend/src/otc/temp_wallet/tron.rs` |
| TON wallet-V4R2 address and transfer signing | `backend/src/otc/temp_wallet/ton.rs` |
| Aptos address and fungible-asset signing | `backend/src/otc/temp_wallet/aptos.rs` |
| Salted AES-256-GCM seed storage | `backend/src/otc/temp_wallet.rs` (`seal` / `open`) |
| EVM EIP-1559 signing and ERC-20 calldata | `backend/src/otc/temp_wallet.rs` |
| EVM nonce/gas/fee reads and broadcast | `backend/src/otc/chain/mod.rs` |
| Payout worker, direct/Intents payout, 3% withhold, fee sweep, recycle | `backend/src/otc/temp_settle.rs` |
| Settlement state table | `backend/migrations/otc_temp_settlements.sql` |
| Treasury gas funding | `backend/src/otc/temp_settle.rs` (`ensure_temp_gas`, `ensure_token_native_gas`) |
| Treasury wallet rows | `otc_temp_wallets` (`role = 'treasury'`, one per chain) |
| EVER temp payout | `backend/src/otc/everwallet.rs` (`transfer`), `backend/src/otc/chain/mod.rs` (`ever_temp_transfer`), `backend/src/otc/temp_settle.rs` (`ever_settlement_tick`) |
| EVER payout state | `otc_temp_settlements.ever_state/ever_reference/ever_error/ever_attempts` |
| `usd_out` retirement | `repo::temp_wallets::delete_role` on terminal USD payout states |
| Two/three wallet role planning | `backend/src/otc/temp_wallet.rs` (`plan`, gated on a supported custody source) |
| Table | `backend/migrations/otc_temp_wallets.sql` |
| Repository helpers | `backend/src/otc/repo/temp_wallets.rs` |
| Attempt-to-wallet link | `otc_p2p_attempts.temp_wallet_id` (migration `otc_temp_wallets.sql`) |
| Attempt cap / terminal state | `backend/src/otc/repo/temp_wallets.rs` (`NOTE_ERROR` → `stalled`) |
| Incident recovery | [`docs/otc-temp-wallet-runbook.md`](otc-temp-wallet-runbook.md) |
| Feature flag | `otc::config::Config::temp_wallets` (`OTC_TEMP_WALLETS`) |

`trade_id` references `otc_p2p_trades` because P2P acceptance is the flow that
would create temps here; the spec’s `otc_trades` predates that table.

## 11. Test plan (minimum)

1. **Keygen**: each chain produces a normalized address accepted by
   `validate_otc_wallet_address`.
2. **Salt encrypt**: same plaintext → different ciphertext; decrypt OK; wrong
   `SECRETS_KEY` fails.
3. **Wallet count**: two rows for same-network or direct Intents delivery.
   Three rows when Intents delivers to an output custody wallet.
4. **Min amount**: 29.999999 rejected; 30.000000 accepted subject to route
   floors; TRON is rejected from OTC regardless of configured RPCs; its generator address derivation remains available outside OTC.
5. **Withhold**: the buyer receives EVER before the seller receives the booked
   `net_units`. The remaining stablecoin is held until fee settlement.
6. **Lifecycle**: a balance of $0.50 keeps the address available for reuse. A
   balance of $5 is swept before the worker derives the next address.
7. **Idempotency**: double Accept / double settle does not create duplicate
   temps or double pay.
8. **Flag off**: no temp rows; legacy path unchanged.

---

## 12. Explicit non-goals

- Frontend visual redesign beyond showing returned temp addresses.
- HSM/KMS (DB + salt + `SECRETS_KEY` is the chosen v1).
- Chains outside the table in §2.
- Accepting or storing **customer** private keys.
- Claiming atomic cross-chain swap; Intents + observers remain best-effort with
  explicit failure states.

---

## 13. Doc ownership

When behavior ships, keep this file as the behavioral source of truth for temp
wallets. Narrower API field lists belong in OpenAPI; step-by-step incident and
secrets handling belongs in
[`otc-temp-wallet-runbook.md`](otc-temp-wallet-runbook.md) and the deployment
runbook. If product changes the 2/3 rule, configured floor, or
custody model, update this document in the same change set as the code.
