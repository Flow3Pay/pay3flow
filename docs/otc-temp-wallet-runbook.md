# OTC temporary wallet incident runbook

Operational recovery for platform-owned temporary wallets. The behavior contract
is [`OTC_TEMP_MULTICHAIN_WALLETS.md`](OTC_TEMP_MULTICHAIN_WALLETS.md); this file
covers what an operator does when a settlement stops moving.

The treasury that funds deal-wallet gas is meant to be the platform's main
wallet, the same address that receives the service fee. `scripts/setup-treasury
"<mnemonic>"` rewrites the chain's treasury row to that wallet and seals its
seed under `SECRETS_KEY`; a treasury left at a generated address has no funds
and no owner. Compare `treasury_address` with `fee_recipient` in
`/api/otc/p2p/assets` after any wallet change.

Scope includes configured EVM networks, NEAR, Solana and TON with
`OTC_TEMP_WALLETS=1`. Accept reserves the EVER and USD deposit wallets and
reserves a `usd_out` wallet when the recipient chose cross-network custody.
For a same-network deal the USD deposit wallet pays the net directly. For a
cross-network deal it funds the Intents quote, which delivers to the booked
recipient or to `usd_out` according to the booked delivery preference.
When both sides use temporary wallets, the worker verifies the EVER deposit
and forwards the booked EVER amount before releasing the USD payout. The
treasury funds native gas and receives the stablecoin fee after customer
delivery. Configure that address as the chain's fee recipient. A deal that expires or is cancelled
before a payout was signed can move through `refund_submitted` to `refunded`
once the worker has returned the deposit to `usdt_payer`.

A settlement that stops moving pages the operator without any scrape. The
worker's alert tick raises a P1 incident for a live payout or unresolved
refund whose settlement is `stalled`, `failed` or `intents_refunded` (key
`custody:<trade-id>`). Gas funding that exhausts its retries or has remained
submitted for 30 minutes raises `custody-gas:<trade-id>:<role>`. The configured
`alert_webhook` delivers the incidents, including on P2P-only deployments.
The incident evidence carries `p2p_trade_id`.

The desk-only `GET /api/otc/desk/metrics` endpoint requires its bearer session
and exposes Prometheus text. Treat any stalled settlement or failed gas funding
row there as a backstop for a missed page; these require operator triage:

```yaml
groups:
  - name: pay3flow-otc-custody
    rules:
      - alert: OtcCustodySettlementStalled
        expr: pay3flow_otc_custody_stalled_settlements > 0
        for: 1m
        labels:
          severity: page
      - alert: OtcCustodyGasFundingFailed
        expr: pay3flow_otc_custody_gas_funding{state="failed"} > 0
        for: 1m
        labels:
          severity: page
```

Because this endpoint is authenticated, configure the Prometheus scrape target
with an authorized desk session and rotate it through the normal session
process. If the session expires, the scrape fails; alert on target
`up == 0` as well. Do not expose the desk token in scrape labels or logs.

## 1. Enablement prerequisites

Do not enable the flag until every item holds on the target deployment:

- Configure two independent HTTPS RPC endpoints per custody network
  (`p2p_ethereum_rpc` for Ethereum and `p2p_evm_rpcs.<network>` for other
  EVM networks). Keep each permanent `treasury` funded with native gas.
- `near_intents` is configured for every cross-network deal; without it Accept
  does not create a temporary wallet for that route.
- `temp_gas_reserve` (default `0.0005`) is below the native gas held by each
  treasury. The treasury must have two such reserves available: one to fund
  the deal wallet and one to submit its own transfer.
- For EVM treasury auto-replenishment, maintain a stablecoin balance and
  configure the NEAR Intents provider and USD gas thresholds (§7.2).
- `SECRETS_KEY` is stable. Rotating it breaks decryption of every active row
  (see §6).
- Demo and live databases are separate; never point a demo worker at live rows.

## 2. Where the state lives

| Source of truth | Contents |
| --- | --- |
| `otc_p2p_trades.body.temp_wallet` | Funded USD input address, chain, token and asset id shown to both parties |
| `otc_p2p_trades.body.temp_wallets` | Full planned set (`ever`, `usd`, or `usd_in` + `usd_out`) with status |
| `otc_temp_wallets` | Role, chain, address, derivation index, salt, ciphertext, status |
| `otc_temp_settlements` | USD payout state machine with signed envelopes, `deposit_reference` and quote details, payout and fee references, attempt count, and the EVER forward state and reference |
| `otc_temp_gas` | Deal-wallet gas envelope and submission time per wallet role |
| `otc_temp_wallets` (`role = 'treasury'`) | Permanent per-chain treasury address, signing key ciphertext, stablecoin and native gas reserve |
| `otc_p2p_attempts.temp_wallet_id` | Links a payment attempt to the custody row that received the deposit |

Inspect one deal:

```sql
SELECT s.trade_id, s.state, s.attempts, s.last_error, s.reference,
       s.fee_reference, s.deposit_reference, s.quote_id, s.deposit_address, s.deposit_memo,
       w.id AS wallet_id, w.chain, w.address, w.status, w.derivation_index
FROM otc_temp_settlements s
JOIN otc_temp_wallets w ON w.id = s.wallet_id
WHERE s.trade_id = '<trade-uuid>';
```

Inspect the payment attempt and its custody row:

```sql
SELECT a.id, a.state, a.reference, a.temp_wallet_id, w.address, w.chain
FROM otc_p2p_attempts a
LEFT JOIN otc_temp_wallets w ON w.id = a.temp_wallet_id
WHERE a.trade_id = '<trade-uuid>' AND a.kind = 'payment';
```

Never log, copy or export decrypted seeds. Sponsor and sweep operations use the
worker, not an operator-held key.

## 3. State machine

The settlement worker (`otc::temp_settle`) only picks rows whose trade is
`delivery_pending` or `completed` and whose settlement can still advance. It
selects at most 20 payouts per tick, prioritizing those polled least recently.
Claims that stop before an envelope is stored can recover after two minutes.
`stalled` is terminal until an operator hands the row back (§4.7).

| State | Meaning | Next automatic step |
| --- | --- | --- |
| `awaiting_payment` | Waiting for the gross deposit or for native gas | Balance check, then direct or Intents payout |
| `payout_claim` | A worker is signing; stale claims self-recover | Back to `awaiting_payment` after 2 minutes |
| `payout_submitted` | Same-network payout envelope stored | Confirm or replay the stored transaction |
| `intents_submitted` | Source deposit envelope and quote stored | Poll by deposit/memo and reconcile the original envelope |
| `intents_payout_submitted` | Output-wallet payout envelope stored | Confirm or replay the stored output transaction |
| `payout_confirmed` | Final customer delivery recorded | Complete the trade and settle the fee independently |
| `fee_submitted` | Fee sweep sent; receipt polled by hash | `settled` on status 1, `fee_retained` on revert |
| `fee_retained` | Net paid, fee left on the temporary address | Manual sweep or ops write-off |
| `intents_refunded` | Deposit returned to the temporary address | Manual retry or manual return |
| `stalled` | The retry or reconciliation window ended | Operator recovery (§4.7) |
| `settled` / `failed` | Fee settled or settlement ended with a recorded failure | Review any failure before manually moving funds |

## 4. Triage

### 4.1 `awaiting_payment` with `last_error` about native gas

Check the network's permanent treasury balance and the `otc_temp_gas` row for
the wallet role. Replenish the treasury if needed. If a signed transfer is
already submitted, reconcile its reference before any manual transfer. The
worker continues checking submitted gas transfers after a settlement stalls
and clears the treasury's pending transfer when the chain confirms it.

### 4.2 `awaiting_payment` with a funded balance but repeated errors

Check that both RPC endpoints answer and report the expected network. On EVM,
the worker requires an agreed pending nonce and uses the larger of the two gas
and fee estimates. After fixing the endpoint, the worker retries on its next
tick. For a stalled row, follow §4.7. To clear recorded errors on an unsigned
row still awaiting payment:

```sql
UPDATE otc_temp_settlements
SET attempts = 0, last_error = NULL, updated_at = now()
WHERE trade_id = '<trade-uuid>' AND state = 'awaiting_payment';
```

Never reset a row in `payout_submitted`, `intents_submitted` or `fee_submitted`:
the balance gate protects `awaiting_payment`, but forcing a submitted row back
can double-send.

### 4.3 `payout_submitted` does not advance

Look up `reference` on a block explorer.

- Confirmed success, row still waiting: check that both RPCs return the receipt.
  A quorum disagreement keeps the row in place; fix the endpoint.
- Reverted: the worker moves to `failed`; the deposit is still on the temporary
  address. Treat as §4.6.
- Dropped/unknown: the worker can replay the stored signed payload. Before
  any manual replacement, reconcile the original reference and the sender's
  current nonce, TON sequence number, or Solana blockhash validity.

### 4.4 `intents_submitted` does not advance

Poll the 1Click status with the stored `deposit_address` and `deposit_memo`.
The worker accepts `SUCCESS` only when the delivered amount is at least
`minimum_units` (the deal `net_units`).

- `SUCCESS` below the minimum: the row intentionally stays put and logs a
  shortfall. Open an incident; do not pay the EVER leg from the desk until the
  stablecoin net is delivered or refunded.
- `REFUNDED`: see §4.5.
- `FAILED`: the deposit may still sit on the temporary address or be in flight;
  verify the token balance before any manual action.
- `PENDING` for two hours: the worker moves the settlement to `stalled` and
  stops automatic retries. Confirm the deposit transaction is mined and the
  provider still knows the deposit; escalate with the quote id. The timeout is
  a manual-review cutoff, not proof that the swap can no longer settle.

### 4.5 `intents_refunded`

The refund lands back on the temporary address we control. Only retry after
confirming the provider status is `REFUNDED` and the gross token balance is back
on the address:

```sql
UPDATE otc_temp_settlements
SET state = 'awaiting_payment', attempts = 0, last_error = NULL, updated_at = now()
WHERE trade_id = '<trade-uuid>' AND state = 'intents_refunded';
```

The worker re-quotes and signs a fresh deposit. If the retry also fails, stop
retrying and return the balance to the payer's verified main wallet; that manual
return is currently outside the worker and needs an engineering-signed transfer.

### 4.6 `failed` or `fee_retained`

Funds remain on the temporary address:

- `failed`: the payee was not paid (or the payout reverted). Verify the token
  balance, then either return it to the payer or retry by moving the row back to
  `awaiting_payment` **only** when no payout transaction exists. Check
  `reference` first.
- `fee_retained`: the net was delivered. Reconcile `fee_reference` and either
  sweep the remaining fee to the treasury or record a write-off. A reset to
  `awaiting_payment` can pay the net again.

### 4.7 `stalled` (ten failures or reconciliation deadline)

The worker increments `attempts` on every failure and moves the row to `stalled`
when the count reaches ten, so it stops being selected instead of freezing in a
live state. Check `last_error`, `reference`, `deposit_reference` and
`fee_reference`, and reconcile any submitted native transfer in
`otc_temp_gas`. If a payout, Intents deposit or fee sweep has a saved reference,
follow §4.3–§4.6 and resume only the reconciled stage. After correcting the
blocker, this reset is for an unsigned settlement that still holds the gross
payment:

```sql
UPDATE otc_temp_settlements
SET state = 'awaiting_payment', attempts = 0, last_error = NULL, updated_at = now()
WHERE trade_id = '<trade-uuid>' AND state = 'stalled'
  AND reference IS NULL AND deposit_reference IS NULL AND fee_reference IS NULL;
```

## 5. Recycle pool and dust

When a settlement leaves less than $1 in the USD temp wallet, the worker
detaches that same row into the reusable pool. A later deal may reuse it, but
the accept transaction locks the row and attaches it to only one active deal.
At $1 or more, the worker sweeps the full remaining token balance, then calls
`create_based_on`: same seed, `derivation_index + 1`, fresh salt and
ciphertext, `parent_wallet_id` set, and the swept row marked `recycled`. The
child has `trade_id = NULL` and is available for the next deal. Do not
hard-delete rows; a recycled row may be needed for forensics.

## 6. `SECRETS_KEY` handling

Per-row salts make the key irreversible for active rows without the original
value. There is no re-encryption job yet, so:

- Keep the current key until every settlement row is `settled`,
  `fee_retained` or `failed` with no pending action.
- Rotate only into a maintenance window, then re-run the worker to confirm old
  rows are no longer needed.
- Losing the old key strands any funded temporary address. Escalate as a P0;
  the on-chain funds are recoverable only with the key that sealed the seed.

## 7. Treasury and gas

The worker provisions one permanent `treasury` wallet per supported EVM network
with configured temp-wallet RPCs. Same-network payouts are always sent from
that treasury rather than the funded temporary address. The treasury uses the
same per-row encryption and is never recycled or deleted:

```sql
SELECT chain, address, status FROM otc_temp_wallets
WHERE role = 'treasury' ORDER BY chain;
```

### 7.1 Starting capital requirements

Before enabling `OTC_TEMP_WALLETS=1` on any network, fund each treasury with:

| Network | Minimum stablecoin | Minimum native gas | Recommended initial gas |
| --- | --- | --- | --- |
| Ethereum | ≥ 1× expected deal net (≥ $30) | ≥ 0.01 ETH | 0.05 ETH |
| Polygon | ≥ $30 USDC/USDT | ≥ 1 MATIC | 5 MATIC |
| Avalanche C | ≥ $30 USDC/USDT | ≥ 0.05 AVAX | 0.2 AVAX |

These are hard minimums. Accept will return 409 and block deal creation if
the stablecoin or native balance is below the preflight threshold. Add rows
for new networks as they are enabled, keeping at least five deals worth of
gas at current market rates.

### 7.2 Replenishing gas

Accept preflights treasury gas and returns a 409 when custody cannot be
funded. If a deal wallet lacks the native balance needed for its next
operation, the worker funds only the
shortfall from the permanent treasury. For EVM, NEAR, Solana and TON, the
signed transfer is stored in `otc_temp_gas` before broadcast. A missing
confirmation or ambiguous RPC response replays the same signed bytes; it does
not create a second transfer. A confirmed failed transfer is recorded and can
be signed again on a later tick. A failed or exhausted gas-funding row is
visible in `pay3flow_otc_custody_gas_funding{state}`.

For EVM treasury auto-swaps, the signed USDT transfer and the NEAR Intents
deposit/quote details are persisted together before broadcast. Active top-ups
are reconciled even if the treasury balance has since recovered above the low
threshold. Check for legacy or unresolved rows with:

```sql
SELECT id, chain, state, reference, quote_id, deposit_address, source_units,
       target_units, created_at, updated_at, last_error
FROM otc_temp_gas_topups
WHERE state NOT IN ('completed', 'failed')
ORDER BY chain, created_at;
```

An active `submitted` row without `quote_id` or `deposit_address` predates
durable quote persistence and requires operator reconciliation. Do not manually
retry its USDT transfer or mark it completed until the transaction receipt and
Intents deposit/status have been correlated.
An Intents top-up that remains pending for two hours becomes `stalled` and
continues to block another top-up on that chain; the timeout is an operator
review cutoff, not proof the swap cannot settle.

- EVM funds the greater of the configured reserve and the signed transfer's gas limit multiplied by its fee cap. The worker waits for finalized receipts.
- NEAR adds the token contract's current NEP-145 registration minimum and
  batches any required registration with the transfer. Reconcile an unknown
  transaction by its stored hash and signer.
- Solana adds live rent for the wallet and one associated token account plus a
  fee buffer, with a 0.003 SOL floor. For each of two RPCs, a replacement
  requires a finalized block height past the saved last valid height, followed
  by an unknown signature in transaction history. Older envelopes without a
  saved validity height can be replayed and confirmed by their original
  signature. Use operator reconciliation if they remain unconfirmed.
- TON uses a 0.5 TON reserve for the deal wallet. The worker reads the wallet
  contract's `seqno` and correlates the signed external message to its own
  transaction. Both indexers must show the linked native credit on the deal
  wallet before gas funding is cleared. Jetton delivery requires the linked
  recipient transaction. A replacement needs the original validity window to
  pass and both seqno reads to show that the message could not have consumed it.

The worker serializes unresolved EVM, NEAR and TON treasury sends for each
chain that shares a nonce or seqno. Reconcile an overdue envelope before
releasing that treasury for a new send. Operators maintain the native treasury
balances on NEAR, Solana and TON. EVM can replenish its treasury through
configured Intents auto-swaps.

**When to top up:** when `pay3flow_otc_treasury_native_balance_usd` drops below
$5 on any configured chain, top up before the $1 hard-block is reached.

**How to top up manually:**
1. Check the treasury address for each chain:
   ```sql
   SELECT chain, address FROM otc_temp_wallets WHERE role = 'treasury';
   ```
2. Send native gas to that address from an external wallet. The worker resumes
   automatically on the next tick once the balance is above the preflight
   threshold.
3. Record the top-up transaction in the ops log with the trade-id if it
   unblocked a specific deal.

**Treasury auto-swap:** the worker can request a NEAR Intents quote to convert
treasury USDT into EVM native gas when the configured low threshold is reached.
This auto-swap currently applies to EVM treasuries only. Operators must
manually replenish NEAR, Solana and TON treasuries. See
`OTC_TEMP_MULTICHAIN_WALLETS.md §8.1` for the intended behavior.

Add the following alert to your Prometheus config alongside the existing
custody alerts:

```yaml
- alert: OtcTreasuryGasLow
  expr: pay3flow_otc_treasury_native_balance_usd < 5
  for: 2m
  labels:
    severity: warning
- alert: OtcTreasuryGasCritical
  expr: pay3flow_otc_treasury_native_balance_usd < 1
  for: 1m
  labels:
    severity: page
```

## 7.1 EVER temporary leg

When Accept reserved an `ever` row, the payout handoff sends the EVER payer to
`temp_ever` instead of `ever_payee`. After the USD settlement reaches `settled`
or `fee_retained` and the payer's deposit attempt is `verified`, the worker
forwards the booked `ever_units` to `ever_payee` and completes the deal. State
is on the settlement row:

```sql
SELECT trade_id, ever_state, ever_reference, ever_attempts, ever_error
FROM otc_temp_settlements WHERE ever_state IS NOT NULL ORDER BY updated_at DESC;
```

`ever_state = 'pending'` with "not funded enough" means the temp holds less than
`ever_units + p2p_ever_fee_reserve` (the buffer the payout handoff adds); top it
up and the next tick retries.
`submitted` means the signed external message was accepted; the worker polls
`transactions(in_msg: reference)` until it is included. `failed` means the
message aborted or 60 attempts elapsed; inspect the temp address and the
`ever_reference` message. The USD side is already final at this point, so treat
an EVER failure as a P1 and do not reopen the USD leg.

## 8. Evidence to collect for an incident

Trade id, wallet id, chain and address, settlement state and attempt count,
`last_error`, every tx hash (`reference`, `fee_reference`), Intents `quote_id`,
`deposit_address` and `deposit_memo`, explorer links, and the deploy/flag state.
Do not include seeds, salts or ciphertext.

## 9. Demo-to-live gate

Before flipping the flag on live:

1. Run a two-wallet deal (same network) end to end on demo: Accept → deposit to
   the temporary address → worker pays the net → fee sweep → recycle.
2. Run a three-wallet deal shape (cross-network) end to end: exact-output quote,
   signed deposit, `SUCCESS`, fee withheld and swept.
3. Replay Accept and the settlement tick to confirm no duplicate address and no
   double payout.
4. Verify `temp_wallets` and `temp_wallet_id` appear on deal details and attempts.
5. Confirm dual RPCs, fee recipients and gas balances for every enabled network.

## 10. User-facing flow reference

This section summarizes what each party does and when. It is the support-desk
view of the same flow described technically in
`OTC_TEMP_MULTICHAIN_WALLETS.md §6.0`.

**Roles in a custody deal:**

| Role | Sends to temp | Receives on main wallet |
| --- | --- | --- |
| EVER buyer | Stablecoin → `temp_usd` / `temp_usd_in` | EVER on Everscale |
| EVER seller | EVER → `temp_ever` | Stablecoin on their chosen network |

**Flow in order:**

1. EVER seller publishes an offer (EVER amount, desired stablecoin, receiving
   network).
2. EVER buyer accepts the offer (selects source stablecoin network, connects
   wallet).
3. Backend generates temp wallets and shows deposit addresses to both parties.
4. Both parties fund their respective temp wallets. The backend watches both
   chains independently; neither party has to wait for the other before sending.
5. **Gate:** stablecoin is not forwarded until `temp_ever` is confirmed funded.
   If the EVER seller never sends, the stablecoin remains on the temp and
   expires back to the buyer when the deal times out.
6. Once both temps are funded, the backend settles:
   - Same network: pays stablecoin net from treasury to the EVER seller's main
     wallet; withholds buyer's deposit on the temp.
   - Cross-network: routes stablecoin through NEAR Intents from `temp_usd_in`
     to `temp_usd_out`, then forwards to the EVER seller's main wallet.
7. After stablecoin is confirmed, backend forwards EVER from `temp_ever` to the
   EVER buyer's main Everscale wallet.
8. Both temps are recycled or swept. Deal is `completed`.

**What users never do:**
- Pay gas for temp-wallet hops. All intermediate gas comes from the platform
  treasury.
- Interact with Intents directly. The backend signs and submits on their behalf.
