# Live P2P Search

Pay3Flow has a read-only P2P search layer. It reads public advertisements and
does not contact advertisers, create platform orders, or reserve crypto. An
optional wallet-execution layer can prepare provider actions, but funds move
only after the user confirms the transaction in their own wallet.

## Sources

- Binance, Bybit, OKX, Bitget, MEXC, HTX, and Rapira public P2P advertisement lists.
- Whitebird, Cifra Markets, SkyLabs, bncex, and Bitcoin Center public
  direct-quote APIs. Bitcoin Center is restricted to AMD bank transfers and
  USDT on Solana.
- BestChange authenticated rates API and public catalog/direction links.
- Papa Change public rates and `availableDirections`. A listed direction can
  omit `isEnabled`. An explicit `false` or zero payout reserve excludes it.
  For RUB, the bank codes `SBERRUB`, `TCSBRUB`, `OZONBRUB` and `RFBRUB` add
  the catalog names Sberbank, T-Bank, Ozon Bank and Raiffeisenbank to the
  provider's labels so the same bank filter works for deposits and payouts.
- Binance, Bybit, OKX, Bitget, MEXC, Cifra Markets, Dzengi, and Gate spot tickers for
  crypto-to-crypto paths.
- CoW Swap, NEAR Intents and Symbiosis token catalogs and amount-specific quotes;
  optional authenticated 0x and Crypto Office quote adapters. Barter is paused
  until the partnership is agreed.

Providerfile-backed sources are discovered from the generated provider catalog;
the list is not hardcoded in the route API. Their normalized advertisements are
published as FEP-0837 offers to the configured Fmatch actor. The route endpoint
reads P2P advertisements directly from each venue and uses the local composer
to build complete routes. Direct exchangers may use Fmatch. Other venues from
the research list remain outside the live path until a legitimate read-only
interface and adapter review exist.

At startup, a background poller refreshes direct exchanger and public route
coefficients. It starts at most 25 background pipelines per minute and keeps no
more than five active. It does not poll P2P advertisement lists, leaving venue
request capacity for user searches. Direct fiat quotes are cached as normalized
exchange coefficients for 35 minutes and scaled to the requested amount.

Every interactive P2P leg queries its selected venues. P2P advertisement pages,
complete route results containing P2P offers, and generic provider snapshots
are never served as P2P answers. A provider request that fails or times out is
retried once before that venue is recorded as failed. Only one search per venue
runs at a time. A user search can retry an HTTP 429 after a short delay.

For P2P advertisement lists, the adapter parses each ad separately. For
example, a Rapira USDT to RUB ad with a null `quantity` cannot establish an
available balance. The adapter skips that ad and keeps checking the remaining
ads against the requested amount, limits and payment method. Only usable rows
count toward the adapter's result limit. A nonempty list with no parseable ads
reports the first mapping error. An empty list is a successful search with
no offers. Enable debug logging for `p2p::declarative` to see skipped counts
in `p2p.offers.skipped_invalid`.

Direct exchanger searches may reuse complete provider snapshots in process
memory for up to 35 minutes, bounded to 1,024 pairs. The first 30 minutes are
considered fresh; older snapshots are marked stale. Interactive exchanger
searches apply amount, payment-method, merchant, order-count, and
completion-rate filters to those offers. More specific searches that need a
larger provider page continue to query the providers. Partial provider
responses are not cached as complete search answers. A fresh local direct
exchanger snapshot is served before contacting Fmatch, and a stale one can
satisfy an Fmatch miss before another live provider fan-out. Direct fiat route
quotes reuse the cached pair coefficient at the requested amount, instead of
keying the quote cache by that
exact amount. Direct fiat and public route coefficients are also written to
Redis for 35 minutes and loaded into process memory on demand. Background work
refreshes coefficients; it does not compose final route results.
Final routes are composed only for a user's search, which can combine fresh
provider quotes with saved coefficients and a user-triggered P2P search.

Completed, non-stale exchanger-only route responses with at least one route and
no failed leg source are also cached in Redis for 15 seconds. The key uses a
normalized search query and excludes the anonymous viewer ID, so identical
searches share the result. The cached route graph is
enriched with the current viewer's votes and fresh service links after the
cache read. Redis reads have a short timeout and cache writes run in the
background.

## Route reputation and feedback

Route results expose service counters and anonymous route feedback. Votes are
accepted at `PUT /api/services/{service_id}/vote` and
`PUT /api/routes/{route_id}/vote`; each anonymous ID has one replaceable vote
per service or route. Opening a route's instructions posts the signed service
link tokens to `POST /api/route-instructions/open`. Opening a provider link
continues to use `POST /api/service-executions/open`. Repeated instruction and
link events from the same anonymous ID for the same search, route, and provider
are counted once.

Each P2P venue needs a matching slug in the `services` seed in
`backend/migrations/schema.sql`. Without it the route still carries an offer,
but the API omits the venue's counters and signed link. HTX uses the same
service ID for buying and selling USDT.

Provider scores start at 50 and are clamped to 0–100. Likes add 10, dislikes
subtract 15, and instruction or provider-link opens add 5. The API keeps raw
vote and click counters separately from the score. Routes are first ordered by
target amount; vote quality can reorder only routes within 1% of one another,
and only when each route has at least 10 combined votes. The tie-break uses a
Wilson lower bound so vote volume and the like/dislike balance both matter.
Before the durable idempotent PostgreSQL write, each interaction stores a
hashed, private 24-hour event snapshot in Redis when Redis is available. A
Redis timeout does not block the interaction; PostgreSQL remains the durable
record.
Anonymous activity is grouped into ten-minute windows. More than 100 unique
events from one anonymous ID in a window marks that window as spam. Before an
event is applied, the service stores that window's counter snapshot in Redis;
the database also records the original vote for each service or route changed
in that window. A marked window is rolled back under a transaction lock by
removing only its instruction and provider-link events and restoring only its
vote state. Other users' totals are adjusted by those event deltas, not reset.
If Redis is unavailable, events still use the durable PostgreSQL path and the
rate-based spam rollback is unavailable for that request.
The daily maintenance task subtracts 15 points from services with no interaction
for 24 hours, stopping at zero. Shared service counters are cached in Redis for
30 seconds; the cache includes the score and counters, while viewer-specific
votes are loaded separately. Reputation does not remove providers from user
results or change their economic ranking.
Successful direct-exchanger Fmatch answers are stored in PostgreSQL. If Fmatch is unavailable,
the newest answer within `p2p_fmatch_stale_secs` is used and the response has
`source: "database_cache"` and `stale: true`. A live Fmatch answer has
`source: "fmatch"`. Empty Fmatch replies and empty cached answers are not
considered usable. If neither Fmatch nor the bounded-stale database cache can
provide offers, Pay3Flow queries its live providers and returns
`source: "provider_fallback"` with the Fmatch rejection recorded in
`sources`; streaming searches forward each provider result as soon as it
arrives instead of waiting for the complete fallback fan-out. Provider-only
local searches retain `source: "provider"`.
Route-search snapshots use the same source labels and mark `stale: true` only
when results actually came from the bounded-stale database cache.
The UI keeps source icons once matching offers are reported during the current
search. Icons can remain even when that source has no displayed route after
composition and ranking; route cards represent complete assembled routes.
An icon is not a guarantee that a route can execute.

Pay3Flow requests up to 64 candidates per direct-exchanger Fmatch page.
`methods` selects any combination of `p2p`, `exchanger`, `swap` and `spot`
(`exchange_mode` remains as a legacy single-category alias); all selected
categories are searched concurrently, then merged while preserving source
diversity.
P2P volume therefore cannot evict a direct source such as Whitebird before
local route composition. See
[`route-virtualization-pipeline.md`](route-virtualization-pipeline.md) for the
complete runtime pipeline, lazy top-K algorithm, provider snapshots, caches,
and background quote refresh.

The public website endpoints can change without notice. Keep the adapters
enabled, monitor `sources[].ok`, and do not treat a search result as a firm
quote until the platform confirms it.

## Streaming fiat searches

On `/ws/p2p/routes`, a mixed search publishes the first usable P2P or direct
exchange offers while the other market is still running. A fiat-to-fiat path
needs a compatible offer on both sides. A single-leg search can use the first
matching venue. Later snapshots can replace offers, including after a filter
retry with the same source count.

Replace the displayed window on each `routes_updated`. When several fiat
routes arrive together, the first update previews the highest-ranked one
with `routes_exhaustive: false`. The full window follows without a pacing delay.
`routes_found` still counts candidates before the display limit. Use
`search_finished` for the final ranking. Enable debug tracing for
`pay3flow_backend::p2p` to compare `p2p.route_search.first_result` with
`p2p.route_search.completed` for a search ID.

For a request with an input amount or network, a matching offer from one
direct exchanger can arrive before another venue has been checked. The
service streams that first result, then queries selected exchangers missing
from the filtered background snapshot or Fmatch page. BestChange and Papa
Change rebuild their direction links and applicable rates for the actual
input. An identical completed query can reuse its cached result. The service
combines offers under the original filters. The status of each source records whether its
result came from cache.

## Find one P2P leg

```text
GET /api/p2p/search?fiat=AMD&asset=USDT&side=buy&amount=100000&min_orders=20&min_completion_rate=0.9&sources=binance,okx&limit=20
```

`side` is always from the Pay3Flow user's perspective:

- `buy`: pay fiat and receive the crypto asset;
- `sell`: give the crypto asset and receive fiat.

For a purchase, `amount` is the fiat input. For a sale, `asset_amount` is the
crypto input. The optional `network` restricts offers with a known transfer
network. Single-leg routes pass the requested crypto network through to this
search. The service checks network, fiat limits and available crypto before
limiting the result list. P2P ads without a fixed network remain estimates.
Intermediate legs of multi-step routes can use other networks.

For example, selling 250 USDT over TRON for RUB through SBP selects the
TRC20 and SBP units before BestChange builds its batch of up to 12 rate
pairs. Buying USDT reverses the pair. Without a specific payment method
or network, the adapter rotates through matching units and interleaves
their rates. A zero fiat minimum allows any positive amount up to the
quoted maximum and available balance. Papa Change uses the amount sent
to select the rate tier. Both adapters use that amount in direction links.

The response contains normalized prices, fiat limits, available asset amount,
the venue's fixed transfer network when known, payment methods, public
advertiser reputation, source status, the advertiser profile URL when the
venue exposes a stable public profile, and the source advertisement URL.
`source_url_is_exact` marks whether the latter opens the
exact advertisement returned by the source. The frontend instructions focus on
the advertiser profile and nickname; when no stable profile URL is available,
they open the venue's P2P market and tell the user to find the advertiser by
nickname and verify the ad ID. Routes keep valuable offers even when a venue
only provides a generic market URL. Binance, Bybit, OKX, Bitget, MEXC, and
Rapira expose public advertiser profile URLs. Rapira currently contributes only
to the USDT/RUB market.

For exchange P2P ads only, use `methods=p2p&sources=htx,rapira` on
`/api/p2p/routes`. HTX supports USDT/RUB in both directions. Its public
market reports the advertiser’s side, so a sale of USDT searches buy ads
and a purchase searches sell ads. The adapter verifies HTX coin, currency
and side codes on each row before applying the amount and bank filters.
The HTX link opens the corresponding market (`source_url_is_exact=false`).
Funding networks and account eligibility must be checked on the exchange.

`payment_method` accepts the bank selected in the frontend. Named payment
methods are matched after punctuation/case normalization. Some venues return
only opaque numeric payment-method IDs; those offers remain visible as
unverified estimates instead of being silently discarded.

## Build the AMD -> asset -> RUB puzzle

```text
GET /api/p2p/routes?source_fiat=AMD&target_fiat=RUB&source_amount=100000&intermediary_assets=USDT,USDC,BTC,ETH,BNB,SOL,TRX,GRAM,DOGE,LTC,DAI,FDUSD,XRP,ADA,DOT,LINK,AVAX,MATIC,BCH,NEAR,APT,ATOM,UNI,SUI&min_orders=20&min_completion_rate=0.9&sources=binance,okx&limit=20
```

`intermediary_assets` accepts one or more comma-separated crypto codes. If it is
omitted, the backend searches the configured `p2p_search_assets` catalog. The older
`assets` parameter remains supported as a compatibility alias.

For every asset the backend concurrently searches:

```text
AMD -> asset  (user buys crypto)
asset -> RUB  (user sells crypto)
```

It then:

1. rejects price outliers beyond `max_price_deviation_bps` (default 1000,
   or 10% from the median for the leg);
2. checks that the AMD amount fits the entry advertisement limits;
3. calculates the acquired asset amount and checks entry liquidity;
4. calculates the RUB output and checks the exit advertisement limits and
   liquidity;
5. returns complete routes ranked by maximum estimated RUB output, then
   verified payment methods and same-venue execution. Circular searches use
   the profitability ordering described below instead.

## Search AMD cycles

An `AMD -> AMD` request automatically searches both configured cycle families:

```text
AMD -> crypto asset -> AMD
AMD -> entry crypto -> NEAR Intents / CoW Swap / Symbiosis -> exit crypto -> AMD
AMD -> configured fiat intermediary -> AMD
```

Crypto intermediaries come from `intermediary_assets` (or the configured P2P
asset catalog). Route-provider cycles may use two different assets: this enables
same-chain swaps such as `USDT -> USDC` through CoW Swap as well as cross-chain
paths through NEAR Intents or Symbiosis. Fiat intermediaries come from
`route_source_fiats`, and each
leg must be supported by a loaded fiat route provider; the route composer does
not contain a hardcoded currency list.

Circular routes have `route_kind` equal to `crypto_cycle` or `fiat_cycle` and
include a tagged `profitability` object. `status=confirmed` is returned only
when the payment-method fees and every route/provider or transfer fee needed by
the route are known. It contains `net_profit_minor` and `profit_bps`.
Otherwise `status=unconfirmed` contains the gross values and `missing_costs`,
so a route is not presented as profitable before its costs are known. The
optional `source_payment_fee_percent` and `target_payment_fee_percent` query
parameters supply the backend-catalog payment fees; omitting either one keeps
the result unconfirmed.

Confirmed profitable cycles rank first, followed by unconfirmed candidates and
then confirmed break-even or loss-making cycles. The best available cycles are
still returned when none has confirmed positive profit.

The optional `sources` parameter limits both legs to a comma-separated list of
loaded source slugs, for example `binance,okx,whitebird,skylabs`. If omitted,
all configured sources are queried. The selected source list is part of the
search cache key.

Routes whose two selected banks are explicitly named by both advertisements
are ranked ahead of routes with opaque payment IDs. The response exposes this
as `payment_methods_verified`; unverified routes also include a warning.

Crypto-to-crypto searches start spot-market and route-provider producers
independently. Spot tickers build direct/intermediate crypto paths. CoW, NEAR
Intents, Symbiosis and configured optional providers quote the actual input
amount using token/network identities. `bridge_fiat` is ignored for this route
kind; a bank or fiat pivot is not introduced.

`allow_cross_venue=true` permits bounded two-provider paths through the exact
same intermediary asset and network. The second leg quotes the actual first
output; intermediate rounding or a synthetic 1:1 conversion cannot join legs.
Only the initial source amount may be normalized to a provider's token
precision. These sequential swaps require separate execution and are not atomic.
Their bounded search reports `routes_exhaustive=false`.

For P2P/spot compositions, the default excludes switching venues. Enabling
cross-venue search can add required transfers, whose network/fee compatibility
is not implied by a ticker. A provider's cross-chain swap is a separate provider
workflow and does not require treating every supported network as a new venue.

Crypto cycles use the same source and target asset/network. Provider cycles
quote both legs at exact amounts. Spot cycles use bid/ask estimates and a 0.1%
trading fee estimate; `max_actions=2..8` bounds trades plus venue transfers.
Neither public ticker liquidity nor native Everscale swap support follows from
listing an asset. Legacy ticker `TON` canonicalizes to `GRAM` while the network
remains `ton`; `EVER@everscale` is distinct from the Ethereum representation.

See [the algorithm reference](route-virtualization-pipeline.md) for candidate
budgets, pacing, cache exceptions, cold capability loading and count semantics.

Important: `target_amount` is a search estimate. Platform fees, account/KYC
eligibility, ad availability at execution time, sanctions/geographic rules,
and payment confirmation are not verified by this read-only layer.

## SWAP and guide modes

Every swap chapter offers `SWAP` and `SWAP guide`, preserving the live form when
switching modes. CoW embeds its official widget even without an execution
descriptor; NEAR Intents mounts the Aurora standalone React widget with its own
wallet connections; Symbiosis can embed its public app when native execution is
unavailable. Other venues retain an external link when embedding is restricted.
Header Solana wallet support is not a prerequisite for displaying a widget.
The current chapter supplies the exact amount and networks for composed routes.
See [SWAP widgets](swap-widgets.md).

## Native Pay3Flow wallet execution

When `wallet_execution_enabled = true`, eligible NEAR Intents, CoW Swap, and
Symbiosis routes include a short-lived signed `execution` descriptor. The route
instructions can use Pay3Flow's native execution panel in the exact provider
step. Provider-owned widgets use their own quote, signing and status flow; their
submissions do not automatically create Pay3Flow execution records.

The shared wallet menu supports EVM, NEAR, TRON and Everscale connections.
Native provider actions are limited to the implemented EVM/NEAR/TRON flows;
an Everscale connection does not add a native swap executor. The user chooses the recipient on every execution, either
from a connected destination wallet or by entering an address. Connecting a wallet
only establishes the session; it never creates an execution, requests approvals,
or starts a transfer. After the user presses Swap, Pay3Flow requests a fresh quote for those source and recipient addresses, checks the source
balance automatically, and asks the wallet to confirm every approval and
transfer. ERC-20 approvals use the exact input amount rather than an unlimited
allowance.

Execution state is stored in `route_executions`; only public addresses, quote
data, transaction hashes, and provider status are persisted. Private keys and
wallet signatures never reach the backend. Pending operations are restored in
the browser and their NEAR Intents deposit, CoW order, or Symbiosis transaction
status is polled until a terminal state.

CoW Swap instruction steps embed the official `@cowprotocol/widget-lib` interface
from `https://swap.cow.fi`. The selected pair, input amount, source/destination
chains, theme, and language are passed into it. Supported shared EVM wallets are
bridged through its origin-checked JSON-RPC transport; other CoW networks use
its standalone wallet flow. Quotes, approvals, signing, and order tracking in
this widget are handled by CoW itself rather than Pay3Flow's execution endpoint.
The widget supports native-asset routes even when the backend does not issue
an ERC-20 execution descriptor.

Optional integrations with their own WalletConnect wallet flows can use a
WalletConnect Cloud project id at runtime:

```text
PUBLIC_REOWN_PROJECT_ID=your-project-id
```

Pay3Flow's shared EVM wallet connection does not use this setting or WalletConnect.
On mobile, open Pay3Flow in a supported wallet app to use its injected browser
provider.

The separate Aurora widget uses frontend runtime `PUBLIC_AURORA_INTENTS_API_KEY`;
backend `NEAR_INTENTS_JWT` is a different, server-only credential.

Keep `wallet_execution_enabled = false` until the configured mainnet token
addresses, provider credentials, and end-to-end wallet flows have been smoke
tested. The flag controls native backend execution; provider widgets, guide mode and
external links remain available according to their own capabilities.
Symbiosis execution additionally requires audited
`symbiosis_execution_contracts` entries in
`chain_id=MetaRouter,MetaRouterGateway[,OnchainGateway]` form; returned calldata and approval
spenders are rejected when they do not match.

## Combining fiat legs

A direct cash quote and a composed route can stream independently within the
same provider search budget. For all three fiat directions the per-leg ad cap
applies after matching the network, available balance and fiat limits. The
exit uses the quoted crypto output. This lets a lower-ranked listing fill an
order when better advertised prices are available only for small amounts.

With both P2P and Spot enabled a venue can contribute a P2P buy followed by a
Spot trade, or a Spot trade followed by a P2P sale. The latter uses the bid
(or inverse ask) and deducts the estimated 0.1% Spot fee before matching the
exit ad. For example, selling 100 SUI at 1.9 USDT leaves 189.81 USDT for the
P2P sale. The response includes a `market_path` and an `exit_offer` in this
case. Confirm the network, actual fill, fees and bank availability on the
venue. These are indicative quotes.

## Configuration

The backend search settings are TOML keys in [`config.toml`](../config.toml):

```toml
p2p_search_enabled = true
p2p_search_timeout_ms = 4000
p2p_search_cache_ttl_ms = 5000
p2p_fmatch_stale_secs = 900
p2p_search_assets = ["USDT", "USDC", "BTC", "ETH", "BNB", "SOL", "TRX"]
wallet_execution_enabled = false
```

Sources, endpoint URLs, response mappings, and browser workflows are declared
in `backend/providers/*/Providerfile`. Regenerate the provider migration and
rebuild after changing one; see [`Providerfile.md`](Providerfile.md).

Fmatch offer publication is best-effort. P2P route discovery queries the venue
APIs for each user search. Direct-exchanger discovery can use a live Fmatch
answer, a bounded-stale PostgreSQL answer, or the configured direct providers.

Run the opt-in live smoke test:

```bash
cd backend
cargo test live_amd_to_rub_route_search -- --ignored --nocapture
```

## Converter display

Before a search, the panel previews the selected pair. Choose **Enter an amount**
to focus the sending amount. The preview respects reduced motion settings.

A short swap URL keeps compatible sending and receiving banks saved on the
device. An explicit method in the URL takes priority. Shared guides still
validate their own methods and networks. The first result appears immediately.
The converter adds the next visible cards one per animation frame and uses the
latest ranking when new snapshots arrive.

For instructions, an offer’s market and source determine the exchange scene.
P2P listings without a dedicated advertiser profile show the venue, ad ID,
advertised terms and payment checks for the selected direction. Spot and P2P
steps follow the route order. The illustrations describe what to verify and
do not confirm that an order was filled or a payment arrived.
