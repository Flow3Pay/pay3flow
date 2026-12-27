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
`OTC_TEMP_WALLETS=1`. For [background orders](otc-service.md#background-p2p-orders)
each funding request reserves its own input wallet. Look up
`otc_offer_funding.id` via `otc_temp_wallets.funding_id` or
`otc_p2p_attempts.funding_id` before a trade exists. A match attaches both
deposits to the same trade. A cancelled order uses a private cancelled trade
with `body.offer_refund` set to `ever` or `usd` for the return. For legacy
advertisements Accept reserves both inputs. Cross-network custody also
reserves a `usd_out` wallet.
For a same-network deal the USD deposit wallet pays the net directly. For a
cross-network deal it funds the Intents quote, which delivers to the booked
recipient or to `usd_out` according to the booked delivery preference.
When both sides use temporary wallets, the worker verifies the EVER deposit
and forwards the booked EVER amount before releasing the USD payout. The
treasury funds native gas and receives the stablecoin fee after customer
delivery. Configure that address as the chain's fee recipient. A deal that
expires or is cancelled before a payout was signed can move through
`refund_submitted` to `refunded` once the worker returns the deposit to `usdt_payer`.

## What participants and support can see

Use the deal ID from the modal. Authenticated participants get the same
optional `settlement_phase` in `GET /api/otc/p2p/trades` (each item in
`deals`) and `GET /api/otc/p2p/trades/{id}` (inside `deal`). While present,
neither participant should send another transfer. A verified payout attempt
can mean that EVER has reached the temporary wallet. Only `completed`
indicates the deal has finished.

| Stage | What to check |
| --- | --- |
| `ever_pending`, `ever_submitted` | Both deposits are verified. Wait for the worker and the receiving credit (§7.3). |
| `ever_underfunded`, `ever_delayed`, `ever_failed` | Review the EVER balance and both transaction receipts (§7.3). |
| `intents_quote_retry`, `intents_quote_over_budget` | The worker retries an unsigned quote after two minutes (§4.7). |
| `intents_submitted`, `intents_processing` | Check the origin transaction and provider status using the original memo (§4.4). |
| `intents_review`, `intents_refunded` | Reconcile the amount and both deal legs with support (§4.4–4.5). |
| `gas_delayed`, `settlement_review` | Check the treasury transfer or the last failed step (§4.1–4.7). |
| `stablecoin_pending` | Wait for the stablecoin payout and accounting. |

The alert worker raises a P1 incident with key `custody:<trade-id>` for a
live payout or unresolved refund in `stalled`, `failed` or `intents_refunded`,
an incomplete deposit, a delayed or failed EVER send, insufficient EVER
or ten unsuccessful quotes. Direct Intents handoffs also page on incomplete
deposits, unverifiable success or processing for two hours from preparation.
Gas funding that exhausts retries or stays submitted for 30 minutes raises
`custody-gas:<trade-id>:<role>`. Configure `alert_webhook` to receive
incidents, including on P2P-only deployments. Evidence includes `p2p_trade_id`.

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
- Keep the chain-specific native gas minimum on each treasury to fund
  a deal wallet and cover the treasury's own transfer. See §7.1 for thresholds.
- For EVM treasury auto-replenishment, maintain a stablecoin balance and
  configure the NEAR Intents provider and native gas thresholds (§7.2).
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
SELECT s.trade_id, s.state, s.attempts, s.quote_attempts, s.last_error, s.reference,
       s.intents_progress, s.intents_started_at, s.last_polled_at,
       s.fee_reference, s.deposit_reference, s.quote_id, s.deposit_address, s.deposit_memo,
       w.id AS wallet_id, w.chain, w.address, w.status, w.derivation_index
FROM otc_temp_settlements s
JOIN otc_temp_wallets w ON w.id = s.wallet_id
WHERE s.trade_id = '<trade-uuid>';
```

Inspect the payment attempt and its custody row:

```sql
SELECT a.id, a.state, a.reference, a.temp_wallet_id, w.address, a.chain,
       a.intents_progress, a.last_polled_at, a.last_checked_at
FROM otc_p2p_attempts a
LEFT JOIN otc_temp_wallets w ON w.id = a.temp_wallet_id
WHERE a.trade_id = '<trade-uuid>' AND a.kind = 'payment';
```

Never log, copy or export decrypted seeds. Sponsor and sweep operations use the
worker, not an operator-held key.

## 3. State machine

The P2P observer rotates through 50 attempts per tick. Compare
`last_polled_at` (selected) and `last_checked_at` (poll completed).
An unreadable attempt logs `otc.p2p.poll_failed` with the trade and attempt
IDs. Other attempts and the settlement worker still run. Before expiry the
worker requires a completed check after the deadline. An unavailable
reader cannot establish that the transfer is absent. After 30 minutes
without a completed check on a polled leg, look for a P1
`observer_delayed` and the participant stage `settlement_review`. Check
RPC health and the transaction hash. If a wallet reply was lost, EVM
lookup uses the prepared `call.nonce` and transfer logs from the stored
checkpoint. A successful poll clears the delay. An observed Intents deposit
keeps a confirming attempt open even if the status API later goes offline.
For TON `429 Too Many Requests` errors, confirm the backend image includes
per-endpoint pacing and retries, then set `OTC_TON_API_KEY` and/or
`OTC_TONCENTER_API_KEY` if the providers still throttle. Never mark a confirmed
transfer verified by hand; wait for both readers to agree.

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
| `intents_refunded` | Deposit returned to the temporary address | Reconcile both legs before any action |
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
WHERE trade_id = '<trade-uuid>' AND state = 'awaiting_payment'
  AND reference IS NULL AND deposit_reference IS NULL AND fee_reference IS NULL
  AND payout_signed_transaction IS NULL AND output_signed_transaction IS NULL
  AND fee_signed_transaction IS NULL;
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

Poll 1Click with the stored `deposit_address` and exact `deposit_memo`,
including leading zeroes. A memo from `quote.depositMemo` is part of the
deposit instruction. Conflicting memos and unsupported EVM memos stop
signing. A missing status alone permits replay of the saved transaction
while its inclusion is unknown. Check `deposit_reference` on both RPCs.

- `DEPOSIT_CONFIRMED` records origin confirmation. The worker also notifies
  1Click when it has a transaction hash. TON's local message reference is
  unsuitable for that notification.
- `PROCESSING` and `INCOMPLETE_DEPOSIT` indicate provider observation.
  Compare `source_units` with the actual deposit. A later API outage cannot
  clear this evidence or trigger a replacement. Never ask a participant to
  top up the deposit.
- `SUCCESS` requires the booked recipient and at least `minimum_units`.
  Check actual atomic output before formatted values. A formatted whole
  number represents whole tokens. For custodial output, also verify the
  onward payment from `usd_out`. A short or unverifiable delivery requires
  review. EVER may have already been delivered.
- For `FAILED`, check origin and destination balances. For `REFUNDED`, see §4.5.
- After two hours of unresolved delivery the worker stalls the deposit for
  reconciliation. Escalate with the quote ID. The swap may still settle.

For targeted diagnosis enable `debug` for `pay3flow_backend::otc` and
correlate `otc.temp.intents_quote_failed`, `otc.temp.intents_over_budget`,
`otc.temp.intents_status_failed` and `otc.temp.deposit_notification_failed`
with the deal ID and timestamps. Keep raw provider errors private.

### 4.5 `intents_refunded`

Verify `REFUNDED` and the refund transaction on the originating chain.
Reconcile the temporary wallet balance, the booked recipient's receipts
and the EVER payout. A refund to the service wallet still leaves an
obligation to the appropriate participant. Preserve the signed envelope
and all references. Escalate to the incident owner for reconciliation
before any new transfer. Do not reset a signed settlement to
`awaiting_payment`.

### 4.6 `failed` or `fee_retained`

- `failed` requires reconciliation. Check the actual balance, signed
  transactions, delivery receipts and EVER leg. A failed transfer alone
  does not establish who is owed the balance. Preserve the evidence and
  escalate before retrying or returning funds.
- `fee_retained`: the net was delivered. Reconcile `fee_reference` and either
  sweep the remaining fee to the treasury or record a write-off. A reset to
  `awaiting_payment` can pay the net again.

### 4.7 `stalled` (ten failures or reconciliation deadline)

Before reserving a cross-network deal, Accept adds the dry exact-output
quote's cost to the payer's deposit. Check `body.fee_policy` on
`otc_p2p_trades`. The deposit in `gross_units` includes the payout in
`net_units`, the platform charge in `fee_units` and the quoted
`route_cost_units`. Earlier deals may lack that last field. Never reprice
an existing deposit. An unavailable quote returns HTTP 503 and leaves
the offer open. Verify the exact asset IDs, destination and withdrawal
availability. `python3 examples/near-intents-sol-ton.py` checks a public
dry quote for one USDT without creating a deposit.

A live quote can change. Before signing, the worker checks the actual
balance. Pair refusals, HTTP 408/429/5xx, request failures or an input
above the available balance release the unsigned claim. The worker retries
at intervals of at least two minutes without exhausting `attempts`.
At ten tries the incident reason is `intents_pair_unavailable`,
`intents_quote_unavailable` or `intents_quote_over_budget`. Check
`intents_progress`, `last_error`, `quote_attempts` and the available
reserve. Leave the automatic retry running. Signing clears the quote
counter. Already stalled rows require individual reconciliation.

The worker increments `attempts` on other failures and moves the row to `stalled`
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
  AND reference IS NULL AND deposit_reference IS NULL AND fee_reference IS NULL
  AND payout_signed_transaction IS NULL AND output_signed_transaction IS NULL
  AND fee_signed_transaction IS NULL;
```

## 5. Recycle pool and dust

With `OTC_TEMP_WALLETS=1`, the settlement worker processes one queue item
per tick across configured networks, under the settlement lock. The target is
ten wallets per network. At five available wallets it begins filling a reserve,
normally up to fifteen ready and leased wallets together. If all idle wallets
hold fees, the worker prepares one unrestricted wallet even at that limit.
This keeps other tokens and custodial payouts available. With fifteen or more
leases it pauses new wallet creation. Keep enough native funds for the whole
queue plus the acceptance minimum in §7.1.

| Network | Before reservation | Native recovery after closure |
| --- | --- | --- |
| TON | Fund to 1.05 TON. Confirm credit, deploy V4R2 with a non-bouncing 0.5 TON return, then confirm delivery, positive seqno and at least 0.5 TON remaining on both readers. | Send the remaining balance with wallet mode 128. |
| Solana | Fund to the greater of 0.003 SOL and live system account rent + ATA rent + 10,000 lamports. | Deduct the quoted message fee and close the empty token account to the treasury when present. |
| NEAR | Fund to 0.0182 NEAR and check the implicit account's full-access key on both readers. NEP-145 token registration is separate. | Delete the implicit account with the treasury as beneficiary. |
| Ethereum, Polygon, Avalanche | Generate the EOA without activation gas. | Return value above the maximum transaction cost. A small residual can remain. |

Only `ready` addresses are eligible. Funding and legacy acceptance lock
the row in the order transaction and change it to `leased`. Both return
409 when no eligible non-EVM wallet is ready. An expired request without
payment evidence can retire after a post-expiry observation. A pending
reference or provisional deposit keeps its lease.

When less than 1 USDT or USDC remains, record the exact six-decimal
remainder in `pool_dust`. Recheck the balance and native reserve before
reuse for the same input token. Earlier fees never enter a customer's refund.
At 1,000,000 units or more, sweep the entire reconciled balance. Once
confirmed, mark the row inactive (`recycled`), recover native funds and
soft-delete it (`deleted`). Preserve the sealed key for late transfers.
A replacement can derive the next index with a new salt and ciphertext.
It must complete the same preparation before use. The migration recovers
retained fees on detached wallets only when the settlement history identifies
one token and accounts for the whole remainder. Check older active USD rows
with no trade, funding or pool state manually before returning them to use.

```sql
SELECT chain, pool_state, count(*) FROM otc_temp_wallets
WHERE pool_state IS NOT NULL GROUP BY chain, pool_state;
SELECT id, chain, address, pool_state, pool_reference, pool_error, updated_at
FROM otc_temp_wallets WHERE pool_error IS NOT NULL;
```

Investigate an unexpected token balance before releasing funds. Match
`otc_p2p_attempts.temp_wallet_id`, receipt identities and actual transfers.
Never use an old payment address to create a new order manually. Pending
funding, deployment and return transactions live in `otc_temp_wallets`
before a trade exists or after settlement. The worker replays the saved
signature at most once per 30 seconds and stops rebroadcasting an ambiguous
transfer after 30 minutes. An expired TON envelope is only monitored until
the finality window and sequence-number checks rule out execution.
Both readers must agree before the worker advances. A token mismatch that
persists for 30 minutes or three conclusively failed sends isolate the key
in `blocked`. Check the saved reference, reader results, original funding
and trade history before taking any manual action.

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

The worker provisions one permanent `treasury` wallet per configured custody
network. The funded temporary wallet sends the stablecoin payout. The treasury
funds native gas and receives the fee. Its encrypted row is permanent.

```sql
SELECT chain, address, status FROM otc_temp_wallets
WHERE role = 'treasury' ORDER BY chain;
```

### 7.1 Starting capital requirements

Before enabling `OTC_TEMP_WALLETS=1`, fund each treasury with native gas.

| Network | Minimum treasury balance checked at acceptance |
| --- | --- |
| Configured EVM | Twice `temp_gas_reserve` in the chain's native currency (0.0006 by default) |
| Solana | Twice the greater of 0.003 SOL and the live account rent, ATA rent and fee buffer combined |
| NEAR | 0.0364 NEAR |
| TON | 1.55 TON |

If the native balance is below the threshold, Accept returns HTTP 409. Maintain
headroom for current fees and NEAR token storage costs. The stablecoin deposit
covers the customer payout. A separate treasury USDT balance can fund the
optional EVM gas auto-swap.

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

Check `GET /api/otc/p2p/assets`, under `custody.readiness.networks`, for each
treasury's native balance, required balance and `treasury_gas_ready` status.
Replenish gas before the balance reaches the acceptance threshold.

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

For configured EVM treasuries, `temp_gas_low_threshold` triggers the Intents
auto-swap and `temp_gas_target` sets how much native currency to buy. Both
settings use the chain's native currency.

### 7.3 EVER temporary leg

When Accept reserved an `ever` row, the payout handoff sends the EVER payer to
`temp_ever`. Once both deposit attempts are verified, the worker forwards the
booked `ever_units` to `ever_payee`. Confirmation sets `ever_state` to `paid`
and unlocks the stablecoin payout. Legacy rows may already have settled the
stablecoin leg. The settlement row records the EVER forward.

```sql
SELECT trade_id, ever_state, ever_reference, ever_signed_at, ever_attempts, ever_error
FROM otc_temp_settlements WHERE ever_state IS NOT NULL ORDER BY updated_at DESC;
```

`underfunded` means the agreed wallet balance is below `ever_units` plus
2,000,000 nanoEVER for sending. Check the original deposit, receiving costs
and fee reserve. The worker rechecks after two minutes and alerts support.

For `submitted`, inspect `transactions(in_msg: ever_reference)`. Both
configured GraphQL observers must agree. A missed acknowledgment falls
back to the other endpoint with identical signed bytes. Check the finalized
send action, the single outgoing message (source, payee, value, bounce
flag) and the finalized recipient credit. A successful compute alone can
mask a skipped transfer. A missing credit holds the USD payout.

After the ten-minute lifetime plus two minutes of margin, replacement
requires an absent transaction, an undeployed, sufficiently funded wallet
and a matching stored reference. An active account with a missing
transaction needs reconciliation. Ten missed checks page support, and
sixty failures or a failed send action lead to `failed`. Preserve the
message and check both chains before any recovery.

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
5. Once both deposits are confirmed, the worker forwards EVER from `temp_ever`
   to the buyer's main Everscale wallet. A stablecoin deposit can be refunded if
   the EVER deposit never arrives and the deal expires before a payout is signed.
6. After confirming the EVER delivery, the worker releases the stablecoin.
   On the same network, the funded USD wallet pays the seller directly. Across
   networks, NEAR Intents pays the booked recipient or the booked `usd_out`
   wallet, which then forwards the net to the seller.
7. Final customer delivery completes the deal. The worker sweeps the stablecoin
   fee and retires or recycles the temporary addresses.

The treasury provides native gas for temporary stablecoin wallets. The EVER
deposit includes the network fee reserve for its onward transfer. The backend
signs the Intents deposit from the temporary stablecoin wallet.
