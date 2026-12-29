# Swap routing

The converter requests 50 routes and labels the returned selection as top routes.
The API keeps the pre-limit candidate count in `routes_found`. The selection
reserves room for different providers. HTTP and WebSocket P2P results order
payouts from highest to lowest, with votes breaking ties. Discovery across
different currencies retains its normalized value ranking.

Each stream update contains a complete snapshot. When enrichment falls behind,
the server drains superseded snapshots before looking up feedback and links.
Fiat workflows join only assets with offers on the appropriate side. Shared
guide searches use the venues saved with the path. An expired offer can still
be unavailable and must never silently resolve to another advertiser.

## Tokenfile

Edit `swap/crates/runtime/Tokenfile` and rebuild the backend. The TOML arrays
`p2p_assets` and `intent_assets` supply route refresh defaults. Operators
can override either list in config.toml. The latter uses `SYMBOL@network`.
Keep the graph list small because graph refresh considers directed pairs.
NEAR Intents also discovers its live token IDs from 1Click.

Each `[relay]` entry maps a canonical `network:SYMBOL` to an EVM address
and decimal precision. The zero address represents native ETH. Keep network
currencies in migrations/catalogs.sql and provider currencies in the Relay
Providerfile aligned with supported tokens. Regenerate providers.sql with
the Providerfile generator after changing the declaration.

Set `RELAY_API_KEY` on the backend to enable indicative Relay v3 quotes.
The key stays server-side. The adapter uses the configured preview address.
Users review the swap or bridge on Relay. Pay3Flow never signs a Relay transaction.
