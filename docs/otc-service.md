# EVER/USDT OTC service

The `/#/otc` terminal trades native EVER on Everscale mainnet (global ID 42,
9 decimals) for six-decimal USDT or USDC. Customers sign their own deposits.
For funded public orders the backend holds the deposits and signs transfers
from platform-owned [temporary wallets](OTC_TEMP_MULTICHAIN_WALLETS.md).
The separate desk and Safe workflows are described below.

## Setup

### Background P2P orders

Enable `public_offers_enabled`, `p2p_enabled` and `OTC_TEMP_WALLETS=1` on
the same deployment. Configure mainnet readers, wallet login, a persistent
`SECRETS_KEY`, the token catalogue, fee recipients and funded gas treasuries
as described in the [temporary wallet runbook](otc-temp-wallet-runbook.md).
Keep the worker, keys and readers available through final settlement or refund.
The service never needs a customer's private key. The temporary wallet switch
defaults to off. With P2P enabled, disabling custody blocks new orders.

The terminal reads `background_offers`, `funding_available` and
`funding_networks` from `GET /api/otc/config`. The chart spans the page above
the order book and Create Order. Buy EVER and Sell EVER fill the opposite
side, exact amounts and token. A buyer starts on the seller's receiving
network and can change the payment network. Clear the selection to edit the
amounts or make an independent order. With the required wallets connected
and verified, **Create order** opens the paying wallet directly. The form
stays visible. Check the amount and destination in the wallet before
signing. While the wallet is open the form is disabled and there is no
second confirmation panel. After the wallet request, the tracker shows
settlement progress and the deposit amount. Expand **Deposit details** to
see fees and the temporary address. Reloading never starts a transfer.

### Deposits and payouts by QR

When `qr_funding` is true, **Create order** also works without a wallet login.
The browser sends from a connected paying wallet as usual. Otherwise it shows
the exact amount including fees or reserve, the network and a QR code containing
only the single-use address. **Copy** copies the whole address. Use your own
wallet for a single transfer. Refunds return to the observed sender, which can
be a pooled address for withdrawals from custodial exchanges. Send EVER with
bounce disabled. External payments have no WalletConnect supplement.

| Connected wallets | Sell EVER | Buy EVER |
| --- | --- | --- |
| Neither | Deposit QR, then stablecoin address | Deposit QR, then EVER address |
| EVER | Wallet transfer, then stablecoin address | Stablecoin deposit QR |
| Stablecoin | EVER deposit QR | Wallet transfer, then EVER address |
| Both | Wallet transfer | Wallet transfer |

The payout prompt shows a QR code above the empty address field. Scan it
with a phone, supply a public address for the indicated network and tap
**Share address**. The original tab fills the field automatically. You can
also point the browser camera at the wallet’s address QR, paste a QR image
or type the address. The scanner starts automatically for an empty field.
Images and video stay on the device. A valid address replaces the phone link
with an address QR bearing the token and network icons. Check the full
address before confirming, especially if other people could see the link.

### Connecting a wallet by QR

Choose a network in the wallet menu, then **QR code**. Pay3Flow displays a
QR with the network logo and a live DApp request. Scan it with a compatible
wallet, check the site and network, then approve the connection in the app.
The code contains a WalletConnect URI (`wc:`), a TON Connect request
(`tc:`) or a HERE Wallet request ID in a HERE app link. Keep it private.
Going back, closing the picker or waiting 90 seconds cancels the attempt.

On the same phone choose **Mobile wallet apps** and tap an app to open the
same request. Return to the original tab after approving. The operating
system handles app links. The list indicates compatibility and cannot tell
which apps are installed.

**Open Pay3Flow in a wallet app** is a separate option that opens this
page in a wallet browser. For example, on a phone without an injected
provider, select Ethereum for MetaMask or Solana for Phantom. Search by app
name or use Tab to reach the app links. This works without a Reown project
ID. Connect from the wallet browser there.

| Network | QR provider | Required frontend configuration |
| --- | --- | --- |
| EVM and Solana | WalletConnect | `PUBLIC_REOWN_PROJECT_ID` |
| TON | TON Connect | `PUBLIC_TONCONNECT_MANIFEST_URL` |
| NEAR | HERE Wallet via NEAR Wallet Selector | Included in the selector |

The original tab uses the approved wallet session for subsequent signing
requests. OTC login and ownership verification still require their signed
challenges. Canceling the pairing leaves the account disconnected. The menu
only offers QR when a compatible connector is configured. For Everscale,
use EVER Wallet in a browser that exposes its provider.

### Sharing a payout address

When QR funding is enabled, **Share payout address only** opens a separate
phone link. On the phone, enter or scan the address and press **Share address**.
The original tab checks the address with FlowAML and prefills the next payout.
Review it before confirming the payout. Use **Remove payout address** to forget
the suggestion. A connected wallet takes precedence. The suggestion grants
no signing or account privileges. Old `/otc/receive#connect/…` links are
rejected. Generate a fresh code for the intended action.

The two devices use `POST /api/otc/wallet/qr` without an account token.
The `start` action takes a funding `network` and returns separate random
`reader` and `writer` keys. Only the writer goes into the phone link, in the URL
fragment. The phone posts `send` with `writer`, `network` and `address`. Repeating
the same address is safe. Substituting another address or network is rejected.
The original tab posts `read` with `reader` and receives a nullable `address`.
Polling stops on local entry, receipt, expiry or closing the form. Both keys
expire after five minutes. Expired rows are discarded on the next start.
No order or account ID is stored with a suggestion. Only the usual authenticated
confirmation can bind it to an order.

The local wallet icons are from [Meteor](https://meteorwallet.app/logo512.png)
and [Tonkeeper](https://cdn.prod.website-files.com/614c99cf4f23700c8aa3752a/67894a5b18626943c462eaef_Tonkeeper.png).

1. If a supported login wallet is already connected, the terminal asks for
   its sign-in signature before creating an order. A temporary failure to
   restore a saved session triggers a retry. Without a session or a connected
   login wallet, `POST /api/otc/session/guest` returns a new bearer
   token scoped to an independent random actor. Keep the tab open to manage
   guest orders. The browser keeps the token in session storage. Reloading
   restores the private order without sending funds again. My orders and
   History identify the guest session. Use **Manage session** to sign out or
   sign in with a wallet. Finish a pending deposit before switching accounts.
   After losing the tab, sign in to OTC and prove the wallet that sent the
   deposit on its original network. Once the deposit is verified and the order
   published, the account linked to that wallet can list it under
   `GET /api/otc/offers/mine`, read its funding status and cancel it if still
   open. This also covers deposits made before the upgrade. The recovery view
   joins the confirmed sender to the permanent wallet binding per order.
   It grants no access to other orders in that guest session or to pending
   address entry. Refunds still go to the original sender. A payout address,
   browser identifier, or wallet connection without proof cannot recover orders.
2. Include `qr` alongside `offer` and `target_id` in the funding request.
   Use `qr.deposit=true` for an external deposit and `false` for a wallet
   payment with a missing destination. Set `qr.ever_address` and
   `offer.usdt_address` to the corresponding known addresses or empty strings
   for missing legs. A connected payer must be specified. An external transfer
   always uses `payment_walletconnect=false`.
3. For TON and NEAR, save the sender via
   `POST /api/otc/offers/funding/{id}/address` with `network` and `address`
   and submit the transaction reference to the attempt's `submit_path`.
   For TON, copy the sending wallet’s 64-digit hexadecimal transaction hash
   or incoming message hash. The observer checks the sender and transfer on
   both readers. For NEAR, use the base58 transaction hash.
   On Everscale, EVM and Solana, observers locate the transfer at the reserved
   address and bind the sender only after validating chain evidence.
4. If `destination_pending` is true, post the payout address to the same
   address endpoint. Only the owner can fill a missing address. Retrying
   the same value while pending is safe. Replacements are rejected.
   Both addresses enter the existing advisory FlowAML checks. The public
   order and its AML scores have the usual format.
5. Confirming a transfer in the UI only advances the form. Chain finality
   and a complete destination are required for publication and matching.
   A confirmed deposit without a destination stays private and is refunded
   on expiry.

### Funding with verified wallets

1. With an OTC session, send `POST /api/otc/offers/funding` with an
   `Idempotency-Key`. Put the offer fields described below in `offer` and
   supply `target_id` only for an explicitly selected order. A verified EVER
   address sends or receives EVER. For EVM payments the paying address must
   also match the verified Ethereum account. Existing amount limits apply,
   including the deployment's `min_usdt` (default 30) and network floors.
2. Review the returned `attempt.instructions.leg` and wallet call. A sale
   requires one ordinary non-bouncing EVER transfer including the forwarding
   reserve. A purchase requires the seller's net plus the service fee, any
   WalletConnect supplement and the cost of the booked exact-output route.
   Send `transfer_amount` in atomic units once. Each request reserves a fresh
   address. Repeating the key and request returns the saved instructions.
3. Post the transaction hash in `reference` to
   `/api/otc/p2p/attempts/{id}/reference` using the **attempt** ID.
   The browser saves the order ID and retries a lost reference submission
   without another wallet transfer. After an uncertain handoff, check the
   original transaction and provide its hash. The owner can poll
   `GET /api/otc/offers/funding/{id}` using the **order** ID.
4. Only a successful, final deposit matching the prepared leg can publish.
   The worker pairs opposite orders from distinct owners with identical
   integer quantities of EVER and the same stablecoin. Compatible resting
   orders are matched oldest first. An explicit target always takes
   precedence. If it disappears, the worker refunds the deposit and never
   substitutes another order. Unmatched independent orders remain open.
5. The same transaction marks both orders taken, assigns both deposits to
   one trade and accrues the fee once. The worker verifies EVER delivery
   before releasing the seller's stablecoin. Both offers settle together.
   Neither trader needs to be online after depositing. My orders shows
   progress without requesting another signature. After recovery, the order
   links to the deposit status. Chat and unrelated guest trades stay private.

My orders groups the account's open offers, quotes and active deals by the
same sides and price order as the public book. **Buy EVER** on the left
contains my sell orders. **Sell EVER** on the right contains my buy orders.
On mobile the sections stack in that order. History shows closed orders
newest first, ten at a time. The private list includes records beyond the most
recent 100, even when publication is paused.

A cross-network purchase requires a matching seller before the buyer signs.
The service binds the exact-output NEAR Intents quote to that seller and
books the source cost on the buyer's deposit. A resting bid has already
paid, so a later seller receives on the bid's network. Different networks
without a booked route do not match. Custody settings determine whether the
route pays the seller directly or through `usd_out`. A payout that cannot
deliver the agreed net stays pending for retry or operator recovery.

The private deposit window and the subsequent public listing each last 24
hours. The owner can cancel an open listing via
`POST /api/otc/offers/{id}/cancel`. Cancellation, expiry and verified late
deposits queue a return to the original payer. The status changes from
`refunding` to `refunded` after delivery. The EVER reserve covers network
costs. A matched pair cannot be cancelled by either participant.

See [the two-account walkthrough](screenshots/otc-background/) and
`tests/otc-public-offers.spec.ts` for the browser flow with simulated wallets.
The PostgreSQL tests named `background_*` in `backend/src/otc/tests.rs`
cover finality, selected and simultaneous matches, expiry and refunds.

### Advertisement mode with P2P disabled

`public_offers_enabled` enables publication from both sides of the existing
Exchange Buy/Sell ticket. `public_offer_directions` in `/config` advertises the
supported directions. The existing book shows public advertisements
alongside desk Proposals. With public offers enabled, its labels are Orderbook and
My orders. History shows the owner’s closed records. There is one terminal and one form.

In [Orderbook, My orders and History](screenshots/otc-orders/), each row
forms a single full-width block with an avatar at the left edge and an
action button at the right. The shortened address, price, EVER amount
and total are centered in adjacent cells. Hover over the address to
see it in full. Price and Total show the order’s USDT or USDC icon next
to the value. In narrow panels the identity and action move below the
three values. Select **Details** to inspect your own offer.

The author verifies their EVER wallet. Its address sends EVER for a sale and
receives EVER for a buy offer. The selected network's stablecoin address receives
USDT or USDC for a sale and pays it for a buy. The ticket uses the connected
wallet for the selected network. A reconnect request goes directly to the
previously selected connector when it is still available. When the app needs
the user to choose a connector, the searchable Ethereum picker
offers detected wallets such as MetaMask and Trust Wallet, and WalletConnect
when configured. Publication requires no token inventory, second wallet proof,
desk identity or transfer.

Both directions show EVER quantity first and total USDT second, with explicit
Buy/Sell amount and Total to pay/receive labels. Both the unit price and total USDT amount are editable. Entering a price and
EVER amount calculates the total with integer arithmetic, rounded down to six
USDT decimals with an explicit hint. With a price set, either amount can be edited: a USDT budget computes EVER
rounded down to nine decimals, and an EVER quantity computes USDT rounded down
to six. Without a manually entered price, entering both amounts derives the rate. Decimal commas and surrounding whitespace normalize before submission. The ≈ buttons beside the USD toggle and below the total fill the empty leg from the other amount at the market rate.

On a buy offer the total is compared with the wallet balance read for the
selected stablecoin network, and an amount above it shows the same non-blocking
warning as a sale's EVER leg. EVM networks use the verified Ethereum account's
row for that network; a non-EVM paying address is read on its own chain. The Max
button beside the stablecoin total fills that network's balance, while the sale
Max fills the EVER balance. Publication still requires no token inventory.
The ticket identifies the missing or invalid amounts and prompts for any
required wallet connection. **Publish offer** performs the write. The returned open
offer immediately populates the book and chart, even if the subsequent refresh
fails. Publication also schedules a non-blocking Telegram notification with the
offer id, author avatar, direction, EVER amount and stablecoin total; a failed
notification never blocks or rolls back publication. Public and private refreshes update independently.
A retry sends the original terms and address with the same publication key,
even if the connected wallet has changed. It returns the saved offer with its
original creation and expiration times and its current status. The form shows
cancelled or expired offers as closed. Another publication uses a new idempotency key.

The book displays unit price, EVER quantity, total USDT and the author’s wallet.
Sell offers sort by ascending unit price and buy offers by descending unit price,
using exact integer ratios. The public chart plots one point per publication at
its server publication time, with a visible USDT/EVER axis and exact selected
point readout. It is not a completed-trade chart. Cancelled and expired offers
leave the active book but remain in chart history. The history endpoint returns
only the publication id, time, direction and amounts, never wallet addresses.

Advertisements are public for 24 hours or until cancellation. They are local to
Pay3Flow, not accepted trades, federated desk Proposals or payment instructions.
After enabling P2P, unexpired advertisements created before the switch can
still use the legacy acceptance route. New P2P orders require funding.

`GET /api/otc/offers` reads active advertisements; `/offers/history` returns
sanitized publication history; `/offers/mine` reads the authenticated seller's
latest advertisements. `POST /offers` requires the OTC
session, a recent EVER proof and an `Idempotency-Key`. The body’s `direction` is
`buy` or `sell`; omission preserves legacy `sell` behavior. `owner_ever` is the
verified author address; `seller_ever` remains a legacy alias for older clients. Retrying the same body and
key restores the original advertisement. A different body or seller wallet
conflicts. `/offers/:id/cancel` authorizes the owner and remains available when
posting is disabled. The browser saves the exact draft and key before posting.

### Wallet AML scores

[FlowAML](../flowaml/README.md) runs as a private Rust service. In Compose,
set a random `FLOWAML_API_KEY` in the Compose environment for both services.
Run `docker compose up -d postgres flowaml backend`. FlowAML shares the
application PostgreSQL database and has no published port. When running
separately, give FlowAML the same `DATABASE_URL` as the backend and set the
backend's `FLOWAML_URL` (default `http://127.0.0.1:8787`). Both services read
`FLOWAML_API_KEY`, with `DATA_SECRET` as a fallback. Keep the key server-side.

The wallet picker sends `POST /api/otc/wallet/aml` with
`{"network":"near","address":"alice.near"}` on connection or restoration.
It works before sign-in and grants no ownership rights. The response contains
the canonical network, address and `aml_score`. Poll while the score is zero.
The backend also schedules checks on proof, backfills existing login and
verified wallets during migration and covers older offers on the first read.
Unsigned requests for new wallets wait when 1,024 checks are pending.

The primary key of `otc_wallet_aml` is the network and canonical address.
A worker claims up to four pending rows, releases the database connection,
then calls FlowAML's `GET /v1/check`. An unfinished check becomes eligible
again after a minute. A completed score survives restarts, reconnections
and expiry of the FlowAML response cache. No wallet connection, publication
or settlement waits for the HTTP check or depends on the score.

`GET /api/otc/session` returns `wallets[].aml_score`. Both `GET /api/otc/offers`
and `GET /api/otc/offers/mine` include `ever_aml_score` for the Everscale
owner and `stablecoin_aml_score` for `terms.usdt_address` on
`terms.stablecoin_network` (Ethereum on older offers). The green spinner
marks a pending check. Red D means Danger (1–3), yellow M means Mistrust
(4–7) and green S means Safe (8–10). Hover, focus or tap a circle to see
the network, wallet and score. Higher scores indicate lower estimated
risk. The tooltip warns that AML data is indicative and may be inaccurate.
FlowAML assigns 9/10 when it finds no risk or trusted labels and no stronger
heuristic. This estimate cannot guarantee the origin of funds. The wallet
picker and AML tooltip display raw TON accounts as user-friendly addresses
with a checksum. The signed account and lookup key stay unchanged.

Run [the network smoke test](../examples/otc-wallet-aml.py) with
`python3 examples/otc-wallet-aml.py` against a local stack. It submits
sample addresses on all 19 networks, waits for completion and checks each
canonical address again. Set `OTC_URL` to override `http://127.0.0.1:8080`.

### Profile avatars

The wallet menu opens an avatar studio without leaving the page. It shows the
current image in a frame, 15 solid-colour swatches plus an automatic palette,
a regenerate action and back/forward arrows over the variants generated in
this browser. Variant history is stored only in local storage under
`pay3flow.avatar.history.v1:<identity>` (at most 20 entries); it is not sent to
the server. Selecting a swatch recolours the current pattern, while regenerating
starts a new seeded variant from the grid entropy.

Closing the studio saves the selected image. When a verified OTC session is
present, the browser also calls `POST /api/otc/avatar` with
`{ "avatar": "data:image/svg+xml;base64,…" }`. The backend accepts only
self-contained SVG data URIs up to 24 KiB decoded (no scripts, foreign objects,
embedded images, `use`, event handlers or external references) and stores the
image for every wallet attached to the session actor. Public offers, P2P deals
and the session response then return the stored image, falling back to the
deterministic address identicon when a wallet has no custom avatar. Re-proving a
wallet during sign-in never overwrites its custom image. The header and deal
views prefer the server image over a stale local variant. Without a session the
selection remains local to the browser, and the studio says so instead of
claiming that counterparties can see it.

### Wallet custody preference

The OTC API stores a separate custody preference for each canonical
`(network,address)` pair. `GET /api/otc/wallet/custody?network=...&address=...`
returns `custodial: false` when no preference has been saved. `PUT` to the same
endpoint accepts `{ "network": "...", "address": "...", "custodial": true }`.
Both operations require the OTC bearer token and an address already proven and
attached to that OTC account; a request body alone never establishes ownership.
Network aliases and address encodings are normalized before lookup. The server
stores `created_at` and `updated_at` and rejects unknown networks or invalid
addresses.

`GET /api/otc/config` exposes `wallet_proof_chains` and
`wallet_custody_chains`. The frontend intersects these server-computed sets
before offering a custody preference, rather than treating every connected
wallet family as proof-capable or every proven address as an eligible receiving
network.

The wallet card shows **Use temporary payout wallet** when the connected
address matches the proof for that network. The EVM card shows the active
network's setting. Hover over, focus, or tap the information icon for the
delivery warning. The switch reflects the last successful server response.
If saving fails, the previous value stays visible and the card shows the error.

### Restoring the OTC profile

With wallet sign-in enabled, every network listed in `wallet_login_chains`
supports the same ownership proof as `wallet_proof_chains`. Use the header
wallet picker to sign in. The first signature creates or restores the account.
Each additional wallet verified in that session becomes another permanent
login identity. For example, sign in with TON, verify Everscale, then reopen
the profile with only Everscale or only TON. The same history and studio
image follow the account, including when the image predates a wallet link.
On upgrade, unambiguous verified wallets on all supported networks become
login identities, including expired transfer proofs. Existing bindings remain
intact. Conflicting account mappings are rejected. A scanned payout address or an
unsigned provider connection cannot link accounts.

`GET /api/otc/session` returns permanent identities in `login_wallets`.
A later address on the same network or expiry of a transfer proof does not
erase a login identity. The separate `wallets` list only includes current
transfer proofs. Signing in refreshes the proof for that wallet alone.

The disconnect icon on a card disconnects that provider. A wallet login
stays active while any one connected provider matches the signing wallet or
another linked wallet on the same account. Losing
the last match, including through an account switch, clears private browser
state and requests session revocation. Reloading checks both provider access
and the server session before loading private orders. Clearing tab storage
ends the session on focus or the next refresh. Guest and operator sessions
have no signing provider and support explicit sign-out.

Reconnecting the same address during a valid OTC session reuses its existing proof.
A different address requires its own proof before its setting becomes available.

For cross-network temporary-wallet deals, acceptance checks a dry 1Click
`EXACT_OUTPUT` quote before reserving the offer. The check uses the booked net,
asset IDs, actual destination and temporary source wallet for refunds. A pair
refusal returns HTTP 503 and leaves the offer open. For both Buy and Sell,
the server books the positive difference between the quoted input and the
net payout as `fee_policy.route_cost_units` in the payer's stablecoin. Both
tokens use six decimals. A cheaper quote sets this cost to zero.

The payer sends one deposit of `gross_units = net_units + fee_units +
route_cost_units`. For example, delivering 1 USDT for a quoted 1.116123 USDT
requires a deposit of 1.146123 USDT including the 0.03 USDT service fee.
A booked 0.50 USDT WalletConnect supplement brings it to 1.646123 USDT.
Only the service and connection fees accrue in `otc_p2p_fees`.

The quote determines the deposit shown before confirmation. It does not lock
the provider price. The worker requests a fresh quote for the same net payout
and checks the available balance before signing. Changes in cost affect the
remaining wallet balance. They never trigger another charge. Retries reuse
the booked terms, including for older deals without `route_cost_units`.

The preference decides how a cross-network NEAR Intents payout is delivered.
With it off or absent (the default), the Intents recipient is the payee address
itself, no output temporary wallet is created, and the worker finishes the deal
once delivery is confirmed. With it on, Intents delivers to an output temporary
wallet and the worker sends a separate verified transfer to the payee. The
choice is read when the deal is accepted and stored immutably in the deal body
as `intents_delivery` (`direct` or `custodial`); older deals without the field
keep the custodial route, and changing the preference later does not alter an
accepted deal. Direct delivery applies only when the payer and payout networks
differ; same-network payouts keep their direct transfer.

Custody preferences are limited to OTC stablecoin receiving networks. Wallet
ownership challenges are origin-, session-, address-, and network-bound,
expire after five minutes, and are consumed once. EVM externally-owned
accounts, Everscale, and non-EVM wallet signatures are verified before the
address is attached to the account:

- NEAR uses NEP-413 with a server-derived 32-byte nonce and the configured
  application host as recipient. The signing key must be a full-access key for
  the challenged account, confirmed by both configured NEAR RPC endpoints.
- TRON verifies the TRON-specific `signMessageV2` Keccak digest and recovers
  the Base58Check address from the signature.
- Solana verifies the exact challenge bytes with the Ed25519 key encoded by
  the canonical base58 account address.
- Sui verifies the Wallet Standard personal-message intent and accepts only
  the native Ed25519 signature scheme whose public key derives the challenged
  Sui address.
- Aptos verifies the exact AIP-62 full message and native Ed25519 account
  derivation. Derived-key and non-Ed25519 account variants are not accepted.
- TON verifies TON Connect `signData` text signatures, the configured domain,
  mainnet network ID, timestamp, payload, and the address derived from a
  recognized standard wallet version and public key. Custom wallet contracts
  or non-default wallet IDs are not accepted.

A successful ownership proof records the wallet and its avatar in one
transaction. Startup applies `otc_wallet_chain_checks.sql` after the P2P UI
schema to align the avatar, inventory and login challenge checks with the
custody migration. Existing rows and inventory observer requirements are preserved. Solana addresses retain their case
when binding wallets and when replaying the schema.

The frontend exposes proof-capable networks from `wallet_proof_chains` and
lets a verified connected wallet read/update its preference. Missing
preference is non-custodial. The saved setting is for subsequent accepted
deals; the route choice for an accepted deal must be frozen in that deal's
terms.

The pinned, immutable single-key Broxus EVER Wallet supports ownership proof
before deployment: the backend reconstructs its StateInit from the public key,
checks the exact derived workchain-0 address and approved code hash, and verifies
the origin-bound one-use signature. This identity check needs no RPC. It never
attests deployment, current balance or transfer receipt, and does not relax any
settlement observer checks. Nonstandard initial states still require the existing
deployed-account verification. Upstream derivation is documented in
[EverWallet.ts](https://github.com/broxus/everscale-standalone-client/blob/master/src/client/AccountsStorage/EverWallet.ts).

### Native EVER multisig workspace

The OTC page also exposes a native EVER multisig workspace backed by the bundled
`evernode-multisig` crate. It verifies public 2-of-3 agreements, prepares
owner-signed release/refund proposals and second approvals, and signs through
EVER Wallet. Durable handoffs and message-level reconciliation are separate from
desk-order settlement accounting. Startup applies `otc_ever_multisig.sql`; the
workspace remains disabled until `everscale_multisig_backend` points at a
server-owned ever-cli binary. See [setup and limits](otc-everscale-multisig.md).
The OTC terminal no longer renders that workspace; the routes and tables remain for
the EVER Wallet tooling that still uses them.

### Direct peer-to-peer settlement for legacy advertisements

`p2p_enabled` turns an open advertisement into a deal: `POST /offers/:id/accept`
reserves the offer, books both wallets from the two verified accounts and writes
`otc_p2p_trades` (startup applies `backend/migrations/otc_p2p.sql`). The offer
author and the taker then each sign one ordinary transfer in their own wallet
through `POST /p2p/trades/:id/prepare` and `POST /p2p/attempts/:id/reference`:
USDT first, EVER after that leg verifies. There is no escrow, no atomic swap and
no rollback; each payer is responsible for their own leg, and the deal records
which leg each side still owes. An accepted deal is open for 24 hours from
acceptance. Unpaid deals are expired at that deadline and their offer returns to
the book; a deal already in delivery is closed as expired too, so it stops
prompting for a transfer. Closing a deal from the UI cancels it on the server
while no stablecoin handoff exists, even when one side has already confirmed;
once a payment attempt is prepared the Close action only hides the window and
the leg stays tracked. Accepting from the book shows the offer details first:
the stablecoin wallet is labelled with the network the offer is actually
published for, the supported receiving networks are offered as a picker instead
of a raw option list, and where the verified EVM address is valid on the chosen
network it is prefilled and remains editable; other formats must be entered by
hand and are validated before the button enables. The accept request carries the
explicit `stablecoin_address` and `stablecoin_asset_id` for a Buy offer whose
receiving network is outside Ethereum. Ethereum can use the taker's verified
wallet address when `stablecoin_address` is omitted. For a Sell offer it carries the
stablecoin source network and asset ID chosen on that card (`payment_source`,
`payment_source_asset_id`), so the server can freeze a routable payer source and
the deal window opens on it after confirmation. A sell offer's taker only
receives EVER and never signs that leg, so the request may name the payout
address in `taker_ever`; that lets the taker accept when the EVER Wallet
extension cannot reach its network, while a verified EVER wallet remains the
fallback. A buy offer's taker still signs the EVER leg and keeps requiring it. When the leg the taker has to
send is larger than the balance the server reads for that wallet, a warning
appears beside the button and blocks the booking, so no deal is created that
cannot be paid. A rejected acceptance is reported on the page instead of closing
silently, and a successful one opens the deal window for the new deal even when
the trades list refresh is still in flight. The dialog shows the deal id and the recipient address
with copy buttons. While the deal window is open, both participants can open a
chat panel beside the deal details within the same modal; it is available only
to the trade's two authenticated participants and closes with that modal. Chat messages are
persisted encrypted with AES-256-GCM using the backend's configured
`SECRETS_KEY`; the backend can decrypt them when investigating a report. The
key material sent in the feature request is not used because a key disclosed
in source or configuration examples cannot protect stored messages.
`GET /ws/otc/chat` authenticates with an OTC session token and trade UUID in
its first JSON frame, sends the latest 100 messages, then accepts and streams
text messages. Messages are limited to 2,000 characters; attachments are not
supported. The additive `otc_p2p_chat.sql` migration is applied at startup.

P2P offers and private desk RFQs use the operator-configured `min_usdt` value
(default `"30"` USDT/USDC), plus any higher technical settlement floor for the
selected route. The OTC asset catalog excludes TRON, and new TRON offers or
acceptance of older TRON offers are rejected. The generator still supports TRON
addresses for wallet tooling.
`GET /api/otc/p2p/assets` returns the product floor as `min_stablecoin_amount`
and per-network technical limits in `swap_minimums`. The buy-offer receiving
picker matches the published paying asset to its `destination_asset_ids` in
the route catalog. Acceptance checks the booked source for cross-network
payouts. Same-network deals use the exact booked token.

Each P2P deal accrues a service fee exactly once from the gross USDT
leg (`otc_p2p_fees`; startup also applies `backend/migrations/otc_p2p_fees.sql`).
The stablecoin payer pays 3%, rounded up to six decimals. Only a payer
booking WalletConnect adds the operator's `OTC_CONNECTION_FEE_USDT`
supplement (default `0.50`, set `0` to disable). For a permitted 1 USDT order
the gross is 1.03 USDT with a direct wallet and 1.53 USDT with WalletConnect
at this rate, before any provider costs. USDC counts at 1:1 for the USDT fee.

The payer declares `payment_walletconnect: true` on publication of a Buy
offer or acceptance of a Sell offer. This is a client declaration of the
connection used at booking. A blockchain signature cannot prove the transport.
The server computes all amounts. The other party's connector, a Reown project
ID, missing declarations and old open offers with an unmarked blanket fee
cannot add a supplement. The maker's explicit Buy rate survives later
configuration changes. Acceptance freezes the policy (`p2p-3pct-usdt-v2`).
Reconnecting or retrying never reprices an existing deal. For an unpaid
legacy deal with a fixed supplement, check its terms and cancel and rebook
if still eligible. Never send less than a prepared instruction requires.

For deals without a temporary wallet, the stablecoin payment sends
the agreed net to the seller. The fee payer separately authorizes an exact USDT transfer to the configured
recipient. The fee is not a network cost. It is recorded as `accrued` only after
payment verification, and the EVER payout remains blocked until fee collection
is verified. The fee is plain USDT, so it is collected on the network the payer
already used (when that network has a fee recipient and direct settlement),
without a provider route: a 3% fee is normally far below the provider's minimum
swap size, and bridging it would either fail or cost more than it earns. Only a
payer who did not send USDT themselves (for example a USDC payment) still needs
the routed fee, and only that case preflights a cross-network fee source amount
and provider fee before the principal payment is signed; an executable fee quote
is requested again when the payer prepares the separate fee transfer.

The route deliberately bypasses the desk: it works with `enabled: false`, needs no
inventory, relay account, RFQ, federation or staffed-hours gate, and the worker
runs `p2p_tick` before the desk enablement check. The taker of a Buy offer verifies
the EVER wallet that sends EVER and can enter a stablecoin receiving address.
If the receiving network is Ethereum and no address is supplied, the verified
Ethereum address is the fallback. The taker of a Sell offer can enter an EVER
receiving address. An EVM source needs a verified Ethereum payer. For a NEAR,
Solana or TON source, the direct-payment handoff binds the connected source
address. The on-chain deposit must match that address.
The API refuses self-acceptance and equal payer and payee addresses.
A prepared leg stays locked until it resolves: a second
attempt for the same leg conflicts, cancellation is only possible while no
payment handoff exists, and an unreadable observer reading keeps the attempt in
`confirming` rather than `failed`, because marking a real payment failed would
invite a second send. Each handoff carries a server-computed `phase`
(`prepared`, `broadcast`, `checking`, `deposit_seen`, `verified`, `failed`) and
the deal carries the phase of the leg it is waiting on
(`payment_prepared`, `payment_broadcast`, `payment_checking`,
`payment_deposit_seen`, …). `deposit_seen` is written only when the observer has
matched the exact authorized transfer — the booked sender, token, recipient and
amount, which for a custodial deal is the temporary wallet and the gross
amount — in a block the chain has not finalized yet; the first sighting is
pinned in `otc_p2p_attempts.deposit_seen_at`, so later RPC disagreements cannot
erase it. That is what the clients render as "funds arrived, waiting for
finality": a plain `confirming`/`checking` attempt means the transfer is not
yet matched to a block, and the client never has to guess which one it is.

Public offers retain canonical Ethereum mainnet base terms while storing the
selected stablecoin network separately. `p2p_ethereum_rpc`
overrides `ethereum_rpc` for Ethereum peer transfers. Optional direct peer
settlement on EVM receiving networks is configured with `p2p_evm_rpcs`, a JSON
object mapping canonical network IDs (`base`, `arbitrum-one`, `optimism`,
`bnb-smart-chain`, `gnosis`, `polygon-pos`, `avalanche-c`) to two independently
operated HTTPS RPC URLs. Ethereum uses `p2p_ethereum_rpc`; other networks with
no configured pair remain unavailable for direct settlement. TRON, TON, NEAR
and Solana use `p2p_chain_rpcs`, a JSON object mapping `tron`, `ton`, `near` or
`solana` to two independently operated HTTPS endpoints (TronGrid-compatible
solidity API, TonAPI v2/Toncenter v3, NEAR JSON-RPC, and Solana JSON-RPC
respectively). TON requests to each endpoint are paced by
`ton_request_interval_ms` (default `1100`) and transient HTTP 429/5xx responses
are retried with `Retry-After` or exponential backoff, so an anonymous quota
does not leave a confirmed deposit unread. For higher quotas, set
`OTC_TON_API_KEY` (sent to TonAPI as a bearer token) and
`OTC_TONCENTER_API_KEY` (sent as `X-API-Key`) in `pay3flow-secrets`, or the
matching JSON fields. Lower the pacing interval only when both providers grant
the higher rate. The backend checks each EVM pair's chain ID before preparing a transfer and observes
the exact token transfer on the booked network; a NEAR handoff is credited only
when the finalized `ft_transfer` names the booked payer, token, recipient and
amount. NEAR Intents is used for supported routed cross-network payments; direct
same-network Sui and Aptos settlement is not implemented.

For Solana, follow the [runtime config upgrade](../deploy/README.md#runtime-otc-configuration)
to replace the duplicate mainnet RPC. Two URLs differing only by query string
reach the same operator. The portfolio tries the first provider for finalized
`getTokenAccountsByOwner` and falls back to the second on errors. Check indexed
access on both endpoints when provisioning redundant balance reads.

The deal stores the receiving network, exact catalog asset identity, token
contract and EVM chain ID. Direct same-network settlement is enabled only when
the exact source/destination asset IDs match and the required observer pair is
configured. A fee transfer is direct when the payer spent the exact USDT token
on a network with a configured fee recipient and observer pair, which is also
the network the fee leg is sent on; otherwise the fee requires an exact-output
route to the deal network. `validate_network` keeps the base network on canonical
Ethereum mainnet and requires a usable `p2p_ever_fee_reserve`. The EVER leg adds
that reserve to the booked amount and accepts a balance increase of at least
the booked amount, because a receiving contract may take its fee from the
transfer.

Every direct network needs two independent HTTPS observers, and the EVER leg
needs two Everscale GraphQL endpoints. Finalized heights and pending nonces are
read conservatively because public providers may be at different heads. TRON
uses solidity-node transaction info, Solana waits for `finalized` commitment,
and TON waits for a five-minute trace window before crediting. A submitted
reference is mandatory for these non-EVM observers; an attempt without one
remains prepared rather than guessing from a scan. One transfer can be named by
two hashes — the wallet reports the sending transaction, while the watcher may
have adopted the receiving one — so a differing hash is accepted when both
traces prove the same delivery. A hash whose transfer is already finalized as
bounced is not immutable: the retry after a returned deposit records its own
reference on the same attempt. Acceptance stores the source network and exact
asset ID the taker picked (`payer_network`/`payer_asset_id`), validated against
the deal stablecoin and an executor-capable network. For a booked custody
deposit, **Send directly** starts the payment on the booked network even when
the route catalog is unavailable. The deal dialog yields to wallet connection
and signing prompts, then returns to the same deal. Cancelling the wallet
connection leaves the payment available to retry. For Sell orders on NEAR,
Solana, and TON, the first direct payment binds the connected wallet as the
stablecoin payer.
Older clients that accept without naming a source keep the Ethereum default.
Retrying transfer preparation with the same idempotency key returns the saved
instructions and current attempt state.

Routed payments settle from the provider's swap status. Current 1Click responses
report the delivered amount in `swapDetails.amountOut` (atomic units) or
`swapDetails.amountOutFormatted`; the previous top-level field is still read. A
`SUCCESS` status credits the leg when the delivered amount is at least the
agreed net output, because an exact-output fill may overshoot when the market
moves in the trader's favour, while a real shortfall stays pending. `REFUNDED`
releases the attempt for an explicit retry, `FAILED` closes that attempt as
failed, and any unreadable status keeps polling instead of failing a payment
that may already be on chain.

### Desk settlement setup

1. Run the normal backend database setup. Startup applies the additive `backend/migrations/otc.sql` and `backend/migrations/otc_escrow.sql` migrations. Use separate databases for demo and live: the first enabled worker binds the database mode, and demo quotes remain unsignable after a configuration switch. OTC records use separate tables from the legacy acquiring/exchange simulation ledger. Preserve the database, JWT secret and encryption key across restarts.
2. Copy `backend/otc.example.json` outside version control. Set `OTC_CONFIG_FILE` to that absolute path in the backend environment. Without it the route is disabled. The example intentionally cannot enable live quotes.
3. Record the onboarded desk identity, canonical lowercase desk wallets, inventory and gas, two independently operated HTTPS RPC endpoints per chain, approved deployed single-key EverWallet code hashes, limits, UTC staffed hours, three deadline durations, refund/net-delivery policies, support owner, incident lead and backup, tested alert webhook, independent external heartbeat receiver, and operating/live-gate evidence. Configure stable asset-definition IRIs that identify the precise chain and deployment. The issuer address is fixed in the adapter and its precision is checked on chain.
4. Set the normal backend `SECRETS_KEY` and `JWT_SECRET` to strong persistent values (at least 32 characters for live OTC), and configure the externally served ActivityPub origin. Check the repository's normal configuration mapping for these values. Actor credentials are encrypted with the application encryption key; customer and desk login wallet signing keys are never uploaded or stored. Platform-owned temporary intermediary wallets are the only custody exception. With `OTC_TEMP_WALLETS=1` (default off), configured EVM, NEAR, Solana and TON routes can accept stablecoins into a temporary wallet. That wallet pays a same-network recipient directly. For cross-network deals it funds the exact-output NEAR Intents quote. Intents pays the booked recipient directly when the receiving wallet has custody turned off (the default), or delivers to `usd_out` when custody is enabled and the destination has a configured signer. `usd_out` then pays the booked net. The treasury funds the gas shortfall on each temporary wallet. Solana includes live ATA rent, and NEAR can register the recipient as part of the transfer at the token contract's current NEP-145 minimum. The worker persists each signed transfer before broadcasting and records final customer delivery before settling the fee. The booked refund path can return a deposit to its payer when the deal expires or is cancelled before a payout was signed. `/api/otc/p2p/assets` shows readiness for each configured custody network.

The permanent treasury is the platform's main wallet. It pays native gas to deal wallets and receives the service fee (`OTC_FEE_RECIPIENTS`), and every custody flow assumes that one wallet does both. Point it at the main wallet with `scripts/setup-treasury "<mnemonic>"`: the script derives the address, seals the seed under `SECRETS_KEY` and rewrites that chain's treasury row, so the backend signs gas transfers with the main wallet instead of a generated one nobody funds. Without that step the backend provisions a fresh treasury per chain on first use (`ensure_treasury`), which holds no funds. For an operator who wants their own mnemonic to be the treasury (so the same wallet pays gas and receives the fee), use `scripts/setup-treasury-key <chain>` (or the per-chain wrappers `scripts/setup-treasury-key-ethereum|solana|near|ton`): it accepts a mnemonic or a 32-byte hex key (a mnemonic is derived with the wallet app's own path for that chain: Ethereum `m/44'/60'/0'/0/0`, Solana `m/44'/501'/0'/0'`, NEAR `m/44'/397'/0'`, TON `m/44'/607'/0'`, so the treasury is the operator's existing wallet rather than a new one; TON is published as the V4R2 address of that key), seals it as `OTC_TREASURY_KEY_<CHAIN>`, restarts the backend and wires the resulting treasury address as that chain's fee recipient so `gas_source_matches_fee_recipient` becomes true. `/api/otc/p2p/assets` reports `treasury_address`, `fee_recipient` and `gas_source_matches_fee_recipient` for every custody chain, so a treasury that is not the fee-receiving main wallet is visible before a deal needs gas.
5. Run the coordinated fmatch changes in `/home/lion/workspaces/fmatch-pay3flow-routing` against its persistent database. Keep HTTP signatures required. The configured relay must expose its existing `/api/auth/api-key/generate` signup transport and link generated keys to its control plane. No relay credential environment variable is required: wallet sign-in creates a local account and does not contact the relay. The first federation operation generates an account-scoped delegation and encrypts it in the database. A relay outage or signup restriction cannot block wallet sign-in. First-time wallet users receive an opaque hosted actor automatically; retries reuse its persisted handle. Existing accounts keep their actor identity and trade history. New account identities reserve a stable relay handle locally; they are hosted on the relay only when federation is needed. The customer interface never asks for an actor URL or LF key. One application instance manages the onboarded desk and customer participants, with their hosted LF actors on the configured relay. Arbitrary remote desks are outside this one-desk MVP.
6. Sign in with any one supported wallet. An RFQ or booking still requires fresh Ethereum and Everscale proofs. Each login or linking challenge lasts five minutes, a wallet session lasts eight hours and transfer proofs expire after seven days. OTC JWTs are isolated from the demo email login. Onboard the existing desk actor through the LF session API, prove the desk's exact inventory wallets, test observers, then use **Resume healthy route** in the restricted console. Initial database state is paused.

The service validates configuration before enabled startup. Setting `enabled: true` is an operator release action, not proof of readiness: the independently reviewed live gate below must also pass. A route pause blocks new quotes/bookings. P0 additionally blocks new application signing handoffs. Read-only monitoring and reconciliation of existing obligations continue; external desk wallets are not frozen. Disabling new trading while retaining configuration also preserves reconciliation of outstanding trades.

For a Sell order paid from NEAR, Solana, or TON, the taker connects the wallet on the booked source network before preparing the payment. The handoff binds that source address to the deal and subsequent deposit evidence must match it. On NEAR, the payer signs the token deposit and any required NEP-145 registration for a fresh custody address in one transaction. If the wallet redirects back to the app, the saved handoff recovers its transaction hash and retries submitting that same reference if necessary.

## Marketplace and negotiation

The compatibility profile is `pay3flow-otc-fep0837-v1`, based on local peer commit `848e0c59b41d28a1e4654db5a1803c614de81a51` plus the coordinated relay fixes. The checked-in context is `backend/tests/fixtures/otc/context.json`; `/api/otc/config` reports its SHA-256. It uses ActivityStreams, Valueflows and OM2 terms. `OfferAgreement`, `AcceptAgreement`, `RejectAgreement` expand to ActivityStreams Offer/Accept/Reject. Public payloads add no fee, monitoring or proprietary namespace fields. Pin this context and the actual built peer revision together for deployment.

The desk publishes two original, structured Proposal objects. `publishes` is always desk output and `reciprocal` customer input. Public LF outbox collections expose the original identities; publishing a bare Proposal needs no Create wrapper. The desk also follows the configured matcher for marketplace registration. All private RFQs, exact `unitBased: false` Proposals, offers, decisions and participant confirmations travel through LF authenticated actor outboxes and durable fmatch delivery jobs. A transport acknowledgement means queued; participant ingestion records delivery. No quote is accepted from prose or converted through floating point.

Wallet sign-in verifies a single-use, origin-bound signature before restoring the wallet’s internal account. Newly provisioned actor delegation is checked against the private relay outbox and its advertised signature/profile requirements. Historical wallet mappings are backfilled only when unambiguous; conflicts require operator resolution and never merge accounts. Quotes require both bound participant wallets. Acceptance checks the original offer, primary/reciprocal Intent references, units, exact amounts, deadlines, finalized Agreement/Commitment IDs and desk author. A PostgreSQL transaction reserves reconciled desk inventory before accepting. Accepted terms, participants, fee policy and deadlines are immutable. Lost negotiation responses retain the original activity ID/body and block another selection while the original booking is unknown.

## Transfer and recovery contract

Payment instructions become actionable after participant ingestion of valid acceptance. Before opening a wallet prompt, the service locks the trade and sender wallet and stores an unknown outgoing attempt with its original call, chain, wallets, exact amount, EVM nonce and observer checkpoint. New handoffs from that wallet are blocked until the original resolves. The frontend never repeats a saved handoff after refresh. Track its original transaction hash instead. A declined prompt alone is not conclusive chain failure.

USDT handoffs are direct ERC20 `transfer` calls with zero ETH value; no allowance or swap contract. Receipts must match the issuer, sender, recipient, saved nonce, calldata and exact Transfer log, successful outcome, canonical block and finalized head. Both independent RPC readings must agree. EVER handoffs are direct native messages: bounceable to a deployed wallet, non-bounceable into a deal's temporary `ever` wallet, which holds no code before its first outgoing message and would otherwise return the deposit. A returned sender transaction hash is traced through its outgoing message to the receiving transaction. The recipient's actual balance increase must cover the promised net amount, with successful computation/action and no bounce; a deposit that skipped compute because the temporary wallet is not deployed yet still counts, since the credit and the balance increase are what the evidence proves. Finalized receiving evidence is credited once.

`ever_receiving_cost` is an exact decimal, separate internal quote field. The wallet sends net EVER plus this receiving allowance; the observer verifies the actual net balance increase. Sender gas is additional and separately disclosed. Receiving costs depend on wallet execution/storage: an estimate that produces a different net increase enters owned review, never completion. Before live use, demonstrate the chosen net/gas policy on both approved receiving wallets. Refunds use the original proved customer wallet and the same explicit allowance policy; a mismatch remains review.

Unknown results remain blocked. Ethereum unknown references can be located by saved nonce, exact Transfer event and checkpoint; EVER searches for a unique matching receiving message after the persisted handoff. Ambiguous, same-second lost EVER results and replacements require the original wallet/message reference; the service does not guess or abandon them. Confirmed failed Ethereum calls or finalized failed/bounced EVER receiving traces preserve failure evidence and require an explicit evidence-backed retry authorization. Unresolved payout attempts block both another payout and a refund. A verified payout is terminal: the API refuses a second handoff for that leg and the UI does not offer one.

A payout routed through the deal's temporary `ever` wallet is finalized in order: verify the payout transaction, forward EVER to the buyer, record `ever_state='paid'`, retire the EVER wallet, release the withheld USDT to the seller, and complete the trade. The USD worker refuses to release the seller's stablecoin until `ever_state='paid'`, so both deposits must be verified and the buyer must receive EVER before the seller is paid. A submitted payout therefore stays recoverable if a later step fails or a provider throttles a read. Public RPC and GraphQL reads retry `429` and `5xx` responses with a short backoff instead of recording a throttled read as a chain outcome.

Timely receiving-chain inclusion preserves the quote while finality is pending. Late qualifying payments enter review, retain obligations, and accrue no fee. The desk may refund only after verified receipt and conclusive resolution of any outgoing payout. Short payments or a different native net receipt are verified separately for review. They cannot fund a partial fill or enable a payout; a refund uses only the verified actual received amount, the original proved customer wallet and separate receiving allowance. Wrong assets, networks or senders require manual owned review. Invalidated credited evidence moves the trade to review, preserves audit history and triggers P0. Monitoring is deliberately conservative when independent observers disagree.

## Internal application routes

All mutations use the isolated OTC bearer session; private reads are participant-restricted. Desk checks are server-side. These are application routes, not new public federation APIs:

| Surface | Purpose |
| --- | --- |
| `GET /api/otc/config`, `/listings` | Safe route metadata and public Proposals |
| `POST /api/otc/session/challenge`, `/session/proof` | Wallet sign-in; provision or restore the internal account, then issue an eight-hour session |
| `GET /api/otc/session` | Authoritative session, expiry, signing wallet and current verified wallets |
| `POST /api/otc/avatar` | Validate and store the studio SVG for every wallet on the session actor |
| `POST /api/otc/session` | Existing LF owner session for operator onboarding and compatibility |
| `POST /api/otc/session/revoke` | Revoke the application session |
| `GET /api/otc/balances` | EVM reads share the verified Ethereum wallet. Solana, TON and TRON reads require their own verified wallet. A missing or expired proof yields `unverified` and a null amount without sending an RPC request. |
| `POST /api/otc/wallet/challenge`, `/wallet/proof` | Single-use wallet ownership proof |
| `POST /api/otc/rfqs` | Exact customer input; requires `Idempotency-Key` |
| `GET /api/otc/trades`, `/trades/:id` | Participant history, fixed terms, attempts, evidence and customer updates |
| `POST /api/otc/trades/:id/apply` | Persist original customer OfferAgreement |
| `POST /api/otc/trades/:id/prepare` | Persist one wallet handoff; `kind` payment/payout/refund and `Idempotency-Key` |
| `POST /api/otc/p2p/trades/:id/prepare` | Prepare a marketplace deal leg with `Idempotency-Key`. Send the connected wallet as `source_address` when binding a direct Sell payment from NEAR, Solana, or TON. |
| `POST /api/otc/attempts/:id/reference`, `/retry` | Track original result / authorize reviewed conclusive failure retry |
| `POST /api/otc/desk/listings`, `/quotes`, `/trades/:id/decision` | Desk publication, fixed quote, reservation/decision |
| `POST /api/otc/desk/control`, `/accounting`, `/incidents/:key` | Pause/resume, evidence-backed accounting and incident actions |
| `GET /api/otc/desk/dashboard`, `/metrics` | Restricted durable dashboard and Prometheus exposition |

Connecting a provider whose OTC verification is unavailable does not authenticate it for trading. **Sign out of OTC** in the wallet dialog requests application-session revocation and disconnects the providers used by the account. Private browser state and their saved connections are cleared even if server revocation fails. Server-side relay delegation remains available for outstanding-trade delivery and reconciliation. An operator may revoke compromised delegation separately. Public wallet sign-in cannot restore revoked delegation or grant desk privileges. Access expiry never releases a reservation or declares an outgoing transfer failed.

## Fees, operations and alerts

One booking-linked fee accrues only after verified payment and payout. `max(USDT leg / 400, 5 USDT)` rounds upward once to 6 decimals. The fee uses Buy customer input or Sell promised net output and excludes network costs. Customer input/output are never changed. The ledger separates accrual, collection, compensation, fee returns, support/monitoring/exception costs and operator minutes. Desk accounting requires evidence and an idempotency key. Collections cannot exceed owed fees; only verified completed trades are collectible. Original entries are retained.

The dashboard derives totals from durable deduplicated events, trade/evidence state and ledger entries. RFQ coverage uses closed 120-second response windows, seven-day conversion uses linked RFQs, and on-time payout retains pending/refunded misses. Zero eligible traffic is N/A. The authenticated metrics endpoint uses bounded environment, desk, direction, chain and state labels; IDs, addresses and hashes are absent. The external heartbeat receiver must independently alert on missing heartbeats; never interpret an old healthy scan as current health.

Stable incidents own alert retries and backup escalation. Webhook messages contain opaque incident keys, severity, owner and runbook/dashboard links; transaction/customer evidence remains in the restricted console. P0 pauses booking/signing; P1 covers overdue funded obligations and unknown outgoing results; P2 covers unfinanced federation/observer degradation and fee mismatch. Aggregate quote alerts require 20 eligible observations. Every open funded case remains visible. Quote response p95, waiting/payment/booking ages, obligations by asset, agreed-USDT-leg notional, payment-to-payout intervals and incident acknowledgement/restoration/financial-resolution timings are available in the dashboard evidence. Reconciled receipts do not increment business-stage totals a second time. Overdue customer updates alert after 30 minutes. P2 acknowledgement counts staffed UTC hours. Technical restoration and financial resolution are separate, and P0/P1 closure requires a root cause, preventive test and follow-up owner/date.

The browser runbook is `/otc-runbook`. Review/closure evidence may be JSON; P0/P1 closure requires `root_cause`, `preventive_test`, `follow_up_owner`, `follow_up_date` and financial disposition. Use read-only transaction evidence to reconcile; never delete ledger records or manually mark success.

## Verification and live gate

See [recorded evidence](otc-evidence.md) and the commands there. Fixtures are explicitly simulations and use isolated schemas. No test sends funds or calls real alert recipients. Real wallet signing/receipt traces, independently hosted peer compatibility, live RPC availability, receiving gas/net accounting, funded desk inventory, operating requirements, alert recipients/backup and operator coverage for outstanding funds remain release-gate evidence. A simulation does not authorize live deposits.

Primary implementation references: [FEP-0837](https://fediverse.codeberg.page/fep/fep/0837/), [USDT supported protocols](https://tether.to/en/supported-protocols/), [Ethereum JSON-RPC](https://ethereum.org/en/developers/docs/apis/json-rpc/), [EVER Wallet RPC](https://docs.broxus.com/pages/raw/provider-api.html), [Everscale receipt rules](https://docs.everscale.network/arch/transactions/), [Everscale pagination](https://docs.everscale.network/develop/graphql-pagination/), [TVM chain identity](https://namespaces.chainagnostic.org/tvm/caip2), [Prometheus instrumentation](https://prometheus.io/docs/practices/instrumentation/).

The main OTC terminal uses `/api/otc` directly for original desk Proposals, private exact RFQs/quotes, immutable trade details, verified transfer evidence and the restricted desk console. `GET /api/otc/history?range=` draws Gate.io EVER/USDT candles at one of the `30s`, `1m`, `3m`, `5m`, `30m`, `1h`, `4h`, `8h`, `16h` or `1d` timeframes: every candle on the chart spans the selected timeframe, and the timeframes the provider does not publish (`30s`, `3m`, `16h`) are folded from the next finer series (`10s`, `1m`, `8h`). Each timeframe keeps the provider's deepest paged history — about 9 000 source candles, capped by Gate's 10 000-point page window — so the daily window reaches the pair's 2022 listing and the hourly window covers roughly a year. The provider answers every interval with the last traded price even when a bucket is quiet; those carried-forward rows are kept so a thinly traded pair still draws its whole window as one continuous price line instead of only the few buckets that happened to trade. Closed candles are cached in memory per `asset:interval` for the life of the process; only the forming candle is requested again, and it is replaced by the provider's final copy once its bucket closes. A warm chart answers in milliseconds instead of re-paging Gate. Desk prints and advertisements stay on a 300-bucket tail so the deep market window does not inflate their arrays. The Exchange card is the settlement entry point; there is no separate settlement section or test-market feed. The existing chart shows the participant’s server-recorded quote observations for desk trades, or current public asking prices when creating a sale or when no private observations exist. Public points use their publication timestamps and are explicitly labelled as asking prices rather than completed trades. The original terminal and panel collapse controls serve both types of offers. Sale amounts remain exact decimal strings, and the form distinguishes total USDT proceeds from the calculated USDT-per-EVER rate. Charts remain empty without data. Public sharing includes only the pair and direction, never private quote amounts, rates or trade identities. Saved booking/handoff markers block duplicate selection or sends after a lost response; reconciliation uses the original booking/attempt. Live settlement remains paused until configuration and the live gate are complete.

The OTC connection bar has been removed. The Exchange card opens wallet sign-in or wallet management. Wallet prompts require a user action; application restoration verifies the saved token and wallet status with the server. Removing the status bar does not resume a paused route or relax trading availability checks.

`GET /api/otc/config` reports `wallet_login_chains` and `wallet_login_available` separately from trading availability. Configured wallet sign-in remains usable when new trading is disabled, so existing participants can reopen their history and monitor outstanding obligations. Login does not resume the route. Pending actor provisioning is excluded from relay reconciliation until ownership/profile checks finish.


## Production Safe wallet

The OTC page also offers a standard 2-of-3 Ethereum Safe 1.4.1 wallet, independently of desk quote availability. Enter buyer, seller and arbitrator owner addresses, review the predicted wallet, and create it through one owner wallet. The browser checks the canonical factory, singleton and fallback handler runtime hashes published by [Safe deployments](https://github.com/safe-global/safe-deployments/tree/main/src/assets/v1.4.1). It calls the existing official factory with atomic owner setup, threshold 2, zero setup delegatecall, and zero payment. No custom factory, guard or vault is deployed in this production flow. Owners pay creation gas; no tokens move during creation.

The wallet stores the original reviewed creation across reloads. A submitted or unknown provider outcome blocks another creation; on-chain inspection verifies the predicted address, owners, threshold and singleton. An explicit wallet rejection or confirmed reverted creation can be reviewed again. Open the resulting or existing wallet in the official Safe application to fund it, propose transfers, collect approvals and execute. Participants supply their own owner addresses; the backend does not choose an arbitrator or hold keys. Ordinary Safe transfers and refunds require the configured owner threshold. There is **no automatic four-hour expiry or unilateral timeout refund** in this standard Safe flow. Native EVER delivery remains separate.

## Optional four-hour Safe escrow

Set `escrow` in the private OTC configuration to the deployed factory policy. The example keeps it `null`; this implementation does not deploy contracts or enable live trading. Quotes snapshot the policy into immutable terms. Existing direct trades keep their original settlement path.

```json
{
  "escrow": {
    "factory": "LOWERCASE_FACTORY_ADDRESS",
    "factory_code_hash": "0x_RUNTIME_KECCAK256",
    "arbitrator": "LOWERCASE_INDEPENDENT_EOA",
    "singleton": "LOWERCASE_SAFE_1_4_1_SINGLETON",
    "singleton_code_hash": "0x_RUNTIME_KECCAK256"
  }
}
```

Each accepted trade creates one official Safe 1.4.1 proxy and one USDT vault. Owners are the EVER buyer, EVER seller, and the configured independent arbitrator; any two can settle. All three must be distinct EOAs. Both traders sign EIP-712 consent binding the chain, factory, trade ID, accepted terms hash, owners, USDT deposit, native EVER size, and deployment validity. Factory-scoped CREATE2 prevents third parties from predeploying the trade's Safe. Setup atomically fixes the owners, 2-of-3 threshold and guard. The guard permits only zero-value CALLs to the vault's `release()` and `refundEarly()` with zero Safe gas reimbursement; ownership/threshold changes, guard removal, modules, fallback changes and delegatecalls are blocked.

The exact USDT deposit is held in the separate vault, not in the Safe. The cap is 100,000 native EVER (9 decimals), excluding receiving allowance. The vault deadline is its creation block timestamp plus 14,400 seconds. Consent's `validUntil` is the booked deployment deadline, not the escrow lifetime. Both Buy and Sell fund USDT first: the customer deposits on Buy; the desk deposits on Sell. Only after finalized funding can the EVER seller prepare the separate native EVER transfer. New EVER signing closes 1,800 seconds before expiry, with checks at preparation and immediately before the browser opens the send prompt.

Normal release proposals require finalized EVER delivery; normal early refunds require no delivered or unresolved EVER transfer. Dispute proposals require a reason and structured evidence. Any pair of owners can approve the fixed-recipient settlement, and an explicit executing wallet pays gas. USDT release without qualifying EVER evidence, or refund after EVER delivery/an unresolved EVER send, enters owned review and earns no completion fee. The existing fee and participant confirmation are recorded once only after both qualifying legs complete. A USDT refund cannot reverse EVER delivery; this is not atomic settlement across Ethereum and Everscale.

At or after expiry, anyone can call `refundExpired()` without Safe signatures, sending the agreed USDT to its original depositor. Release and early refund are then disabled. An unfunded vault expires without transferring tokens. Extra donated tokens cannot count as funding and can be recovered to the depositor only after a terminal state. Real USDT issuer restrictions still apply to token transfers. The UI displays the creation/deadline and exports the vault address, refund ABI and a direct recovery command. Timeout recovery does not depend on the new-trading/signing pause or the factory being available; calling the vault directly also works without this application.

The arbitrator signs into the existing wallet interface with the configured Ethereum EOA. The account sees assigned accepted escrow trades and their evidence/proposals, but receives no desk inventory, pause, incident or administrative permissions. EIP-712 approvals never themselves move funds. All wallet prompts follow explicit review. Durable handoffs serialize each sender wallet across escrow and direct transfers. Reload shows the original unknown/submitted call and blocks another send; tracking accepts only its original reference. Observers can recover a lost reference from the saved nonce, exact calldata and checkpoint. Only a canonical finalized reverted call enables an explicit fresh retry review; elapsed time or a cancelled prompt is insufficient.

For each newly accepted escrow trade, the service saves the Ethereum observer checkpoint in `otc_escrows.scan_from`. If the checkpoint has no block yet, scanning starts at `0x0`. Reopening the deal preserves its original starting block.

While the escrow is `awaiting_consent`, the Safe address, vault address and expiry are all empty. Once both traders have consented, the deployment call can be prepared in this state. Wait for the observer to record the deployment and its expiry before preparing payment or settlement. If the wallet response was lost, reuse the original `Idempotency-Key` to retrieve the saved call and track its receipt.

Both independently operated Ethereum RPCs must agree on chain 1, pinned runtime hashes, original deployment consent, Safe owners/threshold, canonical finalized receipts, vault events and exact USDT Transfer logs. On-chain events are authoritative even if participants execute outside this UI. Credited receipts are revalidated; invalidation preserves audit evidence, moves the trade to review and raises P0. Existing Everscale reconciliation continues independently.

### Escrow application routes

All routes remain under OTC bearer authentication; mutations require `Idempotency-Key`.

| Route | Purpose |
| --- | --- |
| `GET /api/otc/trades/:id/escrow` | Accepted policy, owners, typed consent, creation/deadline, proposals, calls and evidence |
| `POST .../escrow/consent` | Immutable trader deployment consent |
| `POST .../escrow/proposals` | Normal or documented dispute settlement |
| `POST .../escrow/approvals` | Verify and save an owner's EIP-712 approval |
| `POST .../escrow/prepare` | Persist reviewed deploy/allowance/fund/execute/timeout call |
| `POST .../escrow/reference` | Track the immutable original transaction reference |

### Build and verification

Contracts and locked dependencies are in `contracts/otc`; exported ABIs are tracked in `contracts/otc/abi`.

```sh
cd contracts/otc
npm ci
npm run build
npm test
npm run export
ETHEREUM_FORK_RPC=https://YOUR_READ_ONLY_MAINNET_RPC npm run test:fork
OTC_TEST_DATABASE_URL=postgres://USER@localhost/DISPOSABLE_DB npm run test:integration
```

The fork test uses real Ethereum USDT runtime and local storage only. The integration harness starts local Anvil, deploys actual Safe/vault/guard contracts with mock USDT, and drives the Rust service against a disposable PostgreSQL database; EVER evidence is simulated. These do not sign or send mainnet transactions.

`script/Deploy.s.sol` supports a separately reviewed mainnet deployment using `OTC_ARBITRATOR`, `SAFE_SINGLETON`, an Ethereum RPC and a local Foundry keystore. It checks chain 1 and Safe version 1.4.1 and emits the factory/singleton runtime hashes. First run `node scripts/foundry.mjs forge script script/Deploy.s.sol:Deploy --rpc-url "$ETHEREUM_RPC_URL" --account YOUR_LOCAL_KEYSTORE` without broadcasting. Live enablement still requires the existing operating gate, independent contract review, approved/pinned deployments, two independent RPCs, and real native EVER delivery/recovery evidence. No escrow live gate is claimed by the local tests.
