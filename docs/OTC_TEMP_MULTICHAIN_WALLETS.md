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
The flag is off by default. Signed USD custody currently supports Ethereum,
Polygon and Avalanche C only, when two RPC endpoints are configured. Accept
creates two or three rows and serializes concurrent reuse of eligible USD
deposit slots. Same-network USD is paid from the permanent per-chain treasury;
the gross deposit remains on the temp wallet until the payout confirms and is
then swept. Cross-network EVM settlement sends the exact-output Intents quote
to a separate `usd_out` temp address, then pays the recipient after confirming
the output balance. The signed EVM payout and sweep bytes are persisted before
broadcast so recovery can resend the same transaction. The 3% fee is withheld
from the stablecoin side only; sub-$1 balances stay on the reusable slot.

The `ever` temp deposit and forward worker exist, with the network reserve
included in the incoming amount and no 3% EVER fee. The API reports treasury
native balances and reasons a custody route is paused. Deal wallets that lack
the configured native reserve are funded from the permanent treasury by a
signed transfer persisted in `otc_temp_gas` before broadcast; a retry after an
ambiguous RPC response replays the same envelope. Accept requires the treasury
to hold two reserves so it can fund the deal wallet and still pay its own
transaction. Solana, NEAR and TON settlement
workers are implemented: each pays the net from the deal wallet, sweeps the
withheld fee to the treasury and recycles the address after the sweep
confirms. Solana creates the payee's associated token account in the payout
transaction and NEAR registers the payee's NEP-141 storage first. Aptos
settlement, treasury top-up from collected fees, and alerting remain
not implemented.
Everscale payout now persists the exact signed external message before
broadcast and retries that message after an ambiguous send. Recovery still
requires operator review if the message expires without inclusion. Do not
enable production custody until the remaining gaps and operational checklist
in §10 are closed. TRON remains unsupported for OTC.
Operational recovery is in [the runbook](otc-temp-wallet-runbook.md). See §10 for
the checklist and §10.1 for the shipped code paths and deviations.

---

## 1. Why temporary intermediaries

### Problem

Small USDT/USDC deals lose money on bridge/network fees. Peer-to-peer direct
settlement and Intents-only deposits do not give the desk a place to:

- hold the **3%** service fee on-chain before sweeping;
- pay same-network USD from a **reserve** while withholding the counterparty’s
  deposit;
- recycle dust below **$1** without burning a useful address forever.

### Decision

For each accepted P2P deal the backend **creates, stores (encrypted), and
signs** temporary wallets. Users send assets to those addresses. After both
legs are funded and accepted, the backend signs outbound transfers:

- from USD temp → NEAR Intents (or same-chain peer/reserve path);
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
| Solana | `solana` | ed25519 | Solana pubkey Base58 | Not yet |
| NEAR | `near` | ed25519 | implicit account hex | Not yet |
| TON | `ton` | ed25519 | TON-friendly address encoding | Not yet |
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

- P2P policy stays **3%** USDT (`p2p-3pct-usdt-v1`), USDC basis at 1:1.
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
| `send_chain_usd != get_chain_usd` | **3** | `ever`, `usd_in`, `usd_out` |
| `send_chain_usd == get_chain_usd` | **2** | `ever`, `usd` |

Examples:

- EVER ↔ USDT on Ethereum only → 2 wallets (`everscale` + `ethereum`).
- Pay USDT on Ethereum, receive USDT on Polygon, EVER on Everscale → 3 wallets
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
- Same-chain payouts require a funded treasury on `get_chain_usd`.

---

## 6. End-to-end workflow (happy paths)

### 6.0 User-facing workflow

This section describes the deal flow from the perspective of the two
participants: the **EVER buyer** (wants to receive EVER, pays stablecoin) and
the **EVER seller** (wants to receive stablecoin, pays EVER).

**Roles:**

| Role | Sends | Receives |
| --- | --- | --- |
| EVER buyer | USDT/USDC on a stablecoin network | EVER on Everscale |
| EVER seller | EVER on Everscale | USDT/USDC on a stablecoin network |

**Step-by-step:**

1. **EVER seller creates an offer.** They specify the EVER amount, the desired
   stablecoin, and the receiving network for that stablecoin.

2. **EVER buyer agrees to the offer.** They specify the stablecoin network they
   will pay from, connect a wallet, and confirm the terms.

3. **Both parties accept.** The backend freezes the deal terms and generates
   the temporary intermediary wallets (2 or 3 depending on whether both sides
   use the same stablecoin network — see §4).

4. **Both sides fund their temp wallets asynchronously.** The backend watches
   both chains independently; neither party waits for the other before
   sending.

   4.1. **EVER buyer sends 100% of the stablecoin amount** to the temp USD
        wallet (`temp_usd` or `temp_usd_in`). The platform monitors the
        incoming transfer via chain observers. While the stablecoin deposit is
        unconfirmed, it is not forwarded and can still be returned to the
        sender by expiry.

   4.2. **EVER seller sends EVER** to `temp_ever`. The platform monitors the
        Everscale network independently.

   4.3. **Gate: stablecoin is not forwarded until EVER is deposited.** Until
        the observer confirms EVER on `temp_ever`, the backend withholds the
        stablecoin on `temp_usd_in`. This protects the EVER buyer: if the EVER
        seller never sends, the stablecoin expires on the temp and returns to
        the buyer when the deal times out. The platform never touches the
        stablecoin principal before both legs are funded.

   4.4. **Once both temps are funded** the backend freezes the 3% fee on the
        USD temp and begins settlement.

5. **Stablecoin conversion (if networks differ).** The backend submits an
   exact-output NEAR Intents quote from `temp_usd_in` to `temp_usd_out` on
   the EVER seller's receiving network, waits for `SUCCESS`, then forwards
   the net amount to the EVER seller's main wallet.

   5.1. **If both sides use the same stablecoin network** there is no Intents
        hop. The backend pays the net directly from the per-chain treasury to
        the EVER seller's main wallet, and withholds the EVER buyer's deposit
        on `temp_usd` until the deal is complete.

6. **EVER payout.** After the stablecoin leg is confirmed, the backend signs
   a transfer from `temp_ever` to the EVER buyer's main Everscale wallet for
   the booked EVER amount.

7. **Final delivery to main wallets.** Once both transfers are confirmed:
   - `temp_ever` is marked `deleted`.
   - USD temp balance ≥ $1 → commission is swept to the treasury, temp marked
     `deleted`.
   - USD temp balance < $1 → address enters the reusable pool for the next
     deal (§7).

**Stablecoin safety rule:** the platform never converts or forwards the EVER
buyer's stablecoin principal before the EVER seller's deposit is confirmed on
`temp_ever`. An unconfirmed or missing EVER deposit leaves the stablecoin on
the temp until deal expiry, at which point it is returned.

**Gas note:** all gas for temp-wallet transactions comes from the platform
treasury, not from users. Users only need gas to send to the temp address;
all subsequent hops are paid by the platform (see §8).

---

Pseudo-workflow (internal):

```text
[Intent: receive USDT on chain1]
Ever seller  -> p3f everscale temp wallet
Usd seller   -> p3f wallet chain2
Accept
-3% usd seller   // remain on USD temp
Send usd p3f temp -> NEAR Intents exchange -> ever seller main USD wallet
  && Send ever p3f temp -> usd seller main ever wallet

if send_chain_usd == get_chain_usd:
  send from main p3f reserve -> ever seller
  withholding_of_funds(usd seller)  // USD stays on temp

temps -> mains (as above)

if temp_usd balance < $1:
  return old_usd_temp to sequential pool, retaining its dust
else:
  sweep full balance to permanent treasury
  retain old row as recycled; create a child slot

delete(ever temp)
```

### 6.1 Cross-network USD (`send_chain_usd != get_chain_usd`) — 3 wallets

> Accept persists the full planned set (`ever`, `usd_in`, `usd_out`).
> `usd_in`, `usd_out`, and `ever` are funded: Intents pays the separate USD
> output temp, the worker forwards it to the payee, and the EVER worker
> forwards `temp_ever` after the USD net is delivered.

Step-by-step:

1. **Offer exists** with destination `(stablecoin, get_chain_usd)` and Ever terms.
2. **Taker accepts** with source `(stablecoin, send_chain_usd)` and verified
   main wallets for both parties (`usdt_payer`, `usdt_payee`, `ever_payer`,
   `ever_payee` semantics as today).
3. Backend checks `max(30$, technical floors)` and fee recipient / catalog.
4. Backend creates **three** temps: `ever`, `usd_in` on `send_chain_usd`,
   `usd_out` on `get_chain_usd` (if `usd_out` is only needed as Intents
   refund/destination control, still persist it; if Intents pays straight to
   the EVER seller’s main USD wallet, `usd_out` may be unused for custody and
   should be justified in code comments — default: create all three as in the
   product table).
5. UI/API shows:
   - Ever seller pays EVER → `temp_ever.address`;
   - USD seller pays stablecoin → `temp_usd_in.address`.
6. Observers confirm exact amount credits on both temps (same evidence rules as
   current OTC: no client-reported hash alone).
7. **Accept settlement gate**: both funded → freeze fee policy; withhold **3%**
   of USD gross on `usd_in` (do not forward fee through Intents).
8. Backend requests NEAR Intents **exact-output** quote:
   - source: `usd_in` address / asset on `send_chain_usd`;
   - destination: `usd_out` on `get_chain_usd`;
   - refund address: `usd_in` (our temp);
   - amount out: `net_units` (gross − 3%).
9. Backend **decrypts**, signs, broadcasts deposit from `usd_in` to Intents
   `depositAddress` (+ memo if required).
10. Poll Intents until SUCCESS with `amountOut ≥ net_units`, or FAILED/REFUNDED.
11. Verify `usd_out` received `net_units`, then sign its stablecoin transfer to
    the EVER seller's main USD wallet. Persist the signed envelope before send.
12. In parallel or after USD principal path is safe: sign EVER transfer
    `temp_ever` → USD seller main Ever wallet for the booked EVER amount.
13. Record attempts in `otc_attempts` with `temp_wallet_id`, tx hashes, quote id.
14. **Lifecycle** (§7).

### 6.2 Same-network USD (`send_chain_usd == get_chain_usd`) — 2 wallets

> Accept persists `ever` + `usd`. The EVER payer deposits on `temp_ever`;
> after the USD net is delivered the worker forwards the booked EVER amount to
> `ever_payee` and completes the deal. The USD net is paid directly from the
> buyer's temporary wallet, leaving the withheld fee there until the sweep,
> and Accept preflights treasury native gas only.

1. Accept creates `ever` + `usd` on that single USD network.
2. Users fund `temp_ever` and `temp_usd` as above.
3. After both funded:
   - **Do not** require Intents for the USD leg.
   - Pay EVER seller’s main USD wallet from the **per-chain treasury** for `net_units`.
   - **Withhold** the USD seller’s deposit on `temp_usd` (including the 3%).
4. Sign EVER: `temp_ever` → USD seller main Ever wallet.
5. Later: sweep commission from `temp_usd` / recycle dust (§7).
6. Treasury inventory accounting must debit the treasury and credit when
   withheld funds are swept (ops metric + DB ledger row recommended).

### 6.3 Failure and refund

| Failure | Action |
| --- | --- |
| User underpays / wrong asset | Stay unfunded; expire deal per `payment_seconds` |
| Intents FAILED/REFUNDED | Refund lands on `usd_in`; incident + manual or automated return to USD seller main |
| Partial Intents out | Do not complete EVER payout until policy says otherwise; default: block EVER until USD net delivered |
| Signing/RPC failure | Attempt stays `unknown`/`failed`; idempotent retry with same idempotency key |
| Reserve insufficient (same-chain) | Do not Accept-settle; 409 with clear inventory error |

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
  based[create_based_on: next derivation index]
  markOld[status deleted on old USD temp]
  fee[sendcommission to main p3f or fee recipient]
  delUsd[status deleted on USD temp]
  delEver[status deleted on Ever temp]
  done --> bal
  bal -->|yes| based --> markOld --> delEver
  bal -->|no| fee --> delUsd --> delEver
```

### Rules

1. Measure USD temp liquid balance in six-decimal stablecoin units.
2. If **< 1_000_000** (< $1):
   - `new = create_based_on(old)` → same seed family, `derivation_index + 1`,
     new address, new salt/ciphertext row, `parent_wallet_id = old.id`;
   - mark old `deleted` / `recycled`;
   - enqueue `new` into a **reusable pool** for future deals on that chain
     (implementer: either attach on next Accept or keep trade-scoped only —
     **default: reusable pool** so dust addresses are not thrown away empty).
3. If **≥ $1**:
   - `sendcommission()`: sign transfer of withhold/fee (and any residual
     principal owed to treasury) to configured main fee/treasury address on
     that network;
   - mark USD temp `deleted`.
4. Always mark Everscale temp `deleted` after successful EVER payout (no
   recycle pool required unless dust EVER is material — default: delete only).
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

Gas for every temp-wallet transaction comes from the platform treasury.
Users never pay gas for the intermediate hops; they only need gas to send
their asset to the initial temp address.

**Treasury gas thresholds (per EVM network):**

| Condition | Action |
| --- | --- |
| Treasury native balance ≥ `temp_gas_reserve × 2` | Normal operation |
| Treasury native balance < **$1 equivalent** | Auto-swap: convert platform USDT/USDC to native gas via NEAR Intents up to **$5 equivalent**; suspend new deal creation until top-up confirms |
| Treasury native balance = 0 | Block new deals on that network; page the operator; do not attempt a gas top-up from an empty treasury |

**Auto-swap rule (< $1 → top up to $5):**

Before creating any new temp wallet or signing any transfer, the worker checks
the treasury native balance on the relevant chain. If it is below $1 worth of
the native token at the current rate:

1. Request a NEAR Intents exact-output quote: source = platform USDT/USDC on
   the same or any cheaper network; destination = native token on the target
   chain; amount out = $5 equivalent in native gas units.
2. Sign and submit the deposit from the platform treasury stablecoin wallet.
3. Wait for `SUCCESS`; credit the native balance.
4. If Intents returns `FAILED`/`REFUNDED` or no quote is available, fall back
   to operator alert and suspend deal creation on that chain until the treasury
   is funded manually.

The $1 low-water and $5 target are product defaults; they can be overridden per
network via `gas_refill_low_usd` and `gas_refill_target_usd` in config.

> **Not yet implemented.** The persisted gas-funding envelope (`otc_temp_gas`)
> covers treasury-to-deal-wallet top-up. The auto-swap of stablecoin to native
> gas via NEAR Intents for the treasury itself is **not implemented**; the
> operator must fund the treasury gas manually. This section records the
> intended behavior for the next implementation phase. See the runbook §7 for
> current operator steps.

**Per-chain top-up minimums** (document next to `eth_gas_reserve` / chain RPCs):

| Network | `temp_gas_reserve` default | Suggested manual top-up batch |
| --- | --- | --- |
| Ethereum | 0.001 ETH | ≥ 0.01 ETH |
| Polygon | 0.01 MATIC | ≥ 1 MATIC |
| Avalanche C | 0.005 AVAX | ≥ 0.05 AVAX |

Add rows as new networks are enabled.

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

- [x] Accept creates the planned 2–3 rows (`ever` + `usd`, or `ever` +
      `usd_in` + `usd_out`) for EVM stablecoin sources (flag on, idempotent);
      the USD input row and the reserved `ever` row are funded, `usd_out` stays
      unfunded
- [x] Deal payload exposes `temp_wallets`
- [x] The existing EVM observer verifies the transfer into the temp address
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
      derive a child address; the swept address is retained as `recycled`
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
- [x] Update `otc-service.md` and `OTC_MULTI_CHAIN_REQUIREMENTS.md`; the assets
      payload reports the product floor as `min_stablecoin_amount` (OpenAPI has
      no OTC P2P paths to extend)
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

### 10.1 Implementation status (2026-11-21)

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
  envelope (`otc_temp_gas`); a retry replays the same transaction. Metrics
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
| Same-network reserve payout | `backend/src/otc/temp_settle.rs` (`temp_reserve_payout`, `ensure_reserve`) |
| Reserve wallet rows | `otc_temp_wallets` (`role = 'reserve'`, one per chain) |
| EVER temp payout | `backend/src/otc/everwallet.rs` (`transfer`), `backend/src/otc/chain/mod.rs` (`ever_temp_transfer`), `backend/src/otc/temp_settle.rs` (`ever_settlement_tick`) |
| EVER payout state | `otc_temp_settlements.ever_state/ever_reference/ever_error/ever_attempts` |
| `usd_out` retirement | `repo::temp_wallets::delete_role` on terminal USD payout states |
| Two/three wallet role planning | `backend/src/otc/temp_wallet.rs` (`plan`, gated on an EVM payer) |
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
3. **Wallet count**: same USD networks → 2 rows; different → 3 rows.
4. **Min amount**: 29.999999 rejected; 30.000000 accepted subject to route
   floors; TRON is rejected from OTC regardless of configured RPCs; its generator address derivation remains available outside OTC.
5. **Withhold**: after funding, outbound Intents/reserve amount equals
   `net_units`; 3% remains until commission/recycle.
6. **Lifecycle**: mock balance 0.5 → recycled child; mock balance 5 → commission
   attempt then `deleted`.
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
