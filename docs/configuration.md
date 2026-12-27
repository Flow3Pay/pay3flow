# Configuration

Pay3Flow reads non-secret runtime settings from the repository-root
[`config.toml`](../config.toml). The backend also searches the parent directory
when launched from `backend/`. Set `PAY3FLOW_CONFIG_FILE` only when a deployment
needs to mount the TOML at another path.

For example:

```toml
http_addr = "0.0.0.0:8080"
ap_origin = "https://pay3flow.example"
fmatch_inbox = "https://lefine.pro/inbox/actra"
fmatch_actor_id = "https://lefine.pro/actors/actra"

fx_source = "http"
fx_url = "https://api.frankfurter.app/latest"
p2p_search_enabled = true
p2p_fmatch_stale_secs = 900
route_source_fiats = ["RUB", "AMD"]
route_intent_assets = ["USDT@tron", "USDT@avalanche-c", "USDT@solana", "USDC@solana"]

near_intents_quote_recipient = "<valid destination-chain address>"
near_intents_quote_refund_to = "<valid origin-chain address>"
near_intents_quote_recipients = [
  "solana=<valid Solana address>",
  "bitcoin=<valid Bitcoin address>",
  "near=<valid NEAR account>",
  "avalanche-c=<valid EVM address>",
]
near_intents_quote_refunds = [
  "solana=<valid Solana address>",
  "bitcoin=<valid Bitcoin address>",
  "near=<valid NEAR account>",
  "ethereum=<valid EVM address>",
]

# CoW discovers tokens and bridge routes; token entries provide an offline fallback.
cow_api_urls = ["ethereum=https://api.cow.fi/mainnet"]
cow_token_list_url = "https://files.cow.fi/tokens/CowSwap.json"
cow_tokens = [
  "ethereum:USDT=0xdAC17F958D2ee523a2206206994597C13D831ec7",
]
cow_quote_address = "0x0000000000000000000000000000000000000001"

# Optional Symbiosis cross-chain quotes.
symbiosis_url = "https://api.symbiosis.finance/crosschain"
symbiosis_quote_address = "0x0000000000000000000000000000000000000001"
symbiosis_slippage_bps = 300

wallet_execution_enabled = true
# Only explicitly configured Symbiosis routers and approval gateways may execute.
symbiosis_execution_contracts = [
  "728126428=0x0863786bbf4561f4a2a8be5a9ddf152afd8ae25c,0x49e1816a2cf475515e7c80c9f0f0e16ae499198b",
]
```

`OTC_FEE_RECIPIENTS` is an optional environment-only JSON string array of
`network=address` entries, for example:

```sh
export OTC_FEE_RECIPIENTS='["tron=T...","ethereum=0x..."]'
```

The deployment renderer passes `PAY3FLOW_OTC_FEE_RECIPIENTS` through the
Kubernetes Secret to the backend as `OTC_FEE_RECIPIENTS`. The complete
operator-provided destination list is in
[`deploy/external.env.example`](../deploy/external.env.example). The backend
rejects malformed entries, duplicate networks, and address formats that do
not match the configured network. For P2P OTC, a destination is offered only
when the wallet executor, six-decimal USDT token, payment route, and fee route
are all available for that network. The fee payer signs the fee transfer from
their wallet; the backend verifies the exact USDT output before marking it
collected, and the seller's EVER payout remains blocked until then. A configured
address by itself does not enable settlement on a network.

The optional third address pins the `OnchainGateway` used by same-chain
Symbiosis swaps; it serves as both transaction destination and ERC-20 spender.
Cross-chain quotes still require the separate MetaRouter and MetaRouterGateway.
The gateways in `config.toml` were checked against live official `/v1/swap`
responses and public RPC runtime bytecode on 2026-10-15. All seven EVM gateways
have identical runtime bytecode (SHA-256
`92b916b0f50975261ab2f7aaa45f913ac15bd2bf438e39d506e505703e98b4f7`),
matching the [verified Ethereum OnchainGateway](https://etherscan.io/address/0xE7e68D336F90f98D22A479253eafA5f2424aCaD8#code).

The TOML schema rejects unknown keys. This intentionally prevents credentials
from being placed in the file by mistake.

## Environment-only secrets

These values are never read from `config.toml`:

| Variable | Purpose |
| --- | --- |
| `DATABASE_URL` | PostgreSQL connection, possibly containing a password |
| `REDIS_URL` | Redis connection, possibly containing a password |
| `JWT_SECRET` | Signs user tokens |
| `SECRETS_KEY` | Encrypts stored sensitive values |
| `ADMIN_TOKEN` | Protects admin exchange controls |
| `OTC_FEE_RECIPIENTS` | Optional network-to-address map for OTC fee destinations (JSON string array) |
| `BESTCHANGE_API_KEY` | Authenticated BestChange rates API |
| `ZEROX_API_KEY` | Optional server-side 0x quote credential |
| `BARTER_API_KEY` | Paused: Barter is not enabled until the partnership is agreed, so the value is ignored |
| `NEAR_INTENTS_JWT` | Optional authenticated 1-Click API credential |
| `SYMBIOSIS_PARTNER_ID` | Optional Symbiosis partner credential |
| `CRYPTO_OFFICE_PUBLIC_KEY` | Crypto Office public API key; configure together with the secret key |
| `CRYPTO_OFFICE_SECRET_KEY` | Crypto Office secret API key, used server-side to generate fresh authorization tokens |
| `CRYPTO_OFFICE_API_TOKEN` | Optional legacy pre-generated token, used only when neither API key is configured |

Development fallbacks exist for local startup; replace them in every
deployment that handles real users or funds.

### Crypto Office

The `crypto-office` catalog entry has a read-only swap adapter. Configure both
`CRYPTO_OFFICE_PUBLIC_KEY` and `CRYPTO_OFFICE_SECRET_KEY`. The backend fetches an
IP-bound phrase from `GET /api/get-phrase` before each authenticated request,
derives a 32-byte key with BLAKE2b, and encrypts `phrase|unix_timestamp` with
XSalsa20 and a fresh random 24-byte nonce, following the official PHP example.
It sends `Authorization: External public_key|base64(nonce + ciphertext)`.
Whitelist the backend's public egress IP in Crypto Office. No manual token
creation is required. A partial key pair is a startup error. Without credentials,
the provider remains catalog-only. `CRYPTO_OFFICE_API_TOKEN` is a legacy fallback
when neither key is configured; configured keys take priority.

For Kubernetes, store the keys in the existing `pay3flow-secrets` Secret and
restart the backend. Both deployment paths mount the keys as optional.
The manifest renderer accepts `PAY3FLOW_CRYPTO_OFFICE_PUBLIC_KEY` and
`PAY3FLOW_CRYPTO_OFFICE_SECRET_KEY`. Live deployment preserves the existing Secret.
Never commit keys to configuration or release records.

The adapter caches the authenticated available-pair catalog for five minutes,
keeps only known network-qualified identifiers, and quotes the actual input
amount with `GET /api/v1/swap/get-rate-info`. Pair direction and input/output
limits are checked. Payout equals `result_amount - network_fee`; `rate_up` and
catalog rates are not executable quotes, and `commission_info` is not subtracted
again. Decimal JSON values use exact fixed-point arithmetic with up to 18 decimal
places; excess precision is rejected. Quotes have a local
30-second freshness window and are indicative because the recipient address and
account funding are not supplied. Order creation and account transfers are not
part of this integration.

Documentation: [official authentication example](https://github.com/officeappbot/office_api),
[available pairs](https://developers.crypto-office.com/ru/rest-api/operations/get-swap-list-available-pairs),
[amount-specific quote](https://developers.crypto-office.com/ru/rest-api/operations/get-swap-get-rate-info).

## TOML sections

| Keys | Purpose |
| --- | --- |
| `http_addr`, `log_filter` | Backend listener and structured log filter |
| `ap_*`, `fmatch_*` | ActivityPub identity and fmatch endpoints |
| `service_fee_percent`, `fx_*`, `pairs_cache_ttl_secs` | Fees, FX source, and pair cache |
| `p2p_search_*`, `p2p_fmatch_stale_secs` | Read-only public P2P search and Fmatch cache behavior |
| `near_intents_*` | 1-Click API endpoint, public quote addresses, and refresh interval |
| `route_*` | Fiat, asset, withdrawal, and route-depth capabilities |
| `cow_*` | Optional CoW same-chain quote endpoints and token metadata |
| `symbiosis_*` | Symbiosis cross-chain quote endpoint, preview address, and slippage |
| `wallet_execution_enabled` | Attach executable descriptors to supported wallet routes; set false to disable new execution quotes |

Use TOML arrays for lists; the old comma-separated environment variables are no
longer configuration inputs.

## Frontend runtime configuration

The frontend reads public values through `$env/dynamic/public`. Set them on the
Node server process, including when using a prebuilt Docker image:

| Variable | Purpose |
| --- | --- |
| `PUBLIC_API_URL` | Backend origin; empty uses the site's same origin |
| `PUBLIC_REOWN_PROJECT_ID` | Optional Reown project ID for WalletConnect and QR pairing on EVM and Solana |
| `PUBLIC_TONCONNECT_MANIFEST_URL` | Public HTTPS URL of the site's TON Connect manifest for TON wallets and QR pairing |
| `PUBLIC_SOLANA_RPC_URL` | Browser-visible Solana mainnet RPC for SPL balances, associated token accounts and transfers. Deployment defaults to `https://solana-rpc.publicnode.com`. |
| `PUBLIC_AURORA_INTENTS_API_KEY` | Aurora standalone NEAR Intents widget integration key |

The B2B dashboard uses `B2B_API_URL` as a server-only backend origin. It falls
back to `SHARE_API_URL`, then to `http://127.0.0.1:8080` in development or
`http://pay3flow-backend:8080` on the built Node server. The dashboard holds the
merchant session in an HTTP-only cookie and forwards it only to that backend.

`b2b_project_token_environment` in `config.toml` defaults to `test`. A separate
B2B installation with a production HTTPS quote provider and its own database
can set it to `live` after the [B2B launch checks](b2b-launch-blockers.md).
The dashboard offers only the environment of its backend. An active merchant
is required to issue production keys.

Use ignored `pay3low-svelte-frontend/.env.local` during local development. Local
environment files are excluded from the frontend Docker context. The public
Aurora widget key is delivered to the browser; backend credentials such as
`NEAR_INTENTS_JWT`, `ZEROX_API_KEY` and `BARTER_API_KEY` stay server-only.
Provision the Aurora key in `pay3flow-secrets` and reference it from the frontend
Deployment when using k3s. A build-time-only value does not configure a running
adapter-node server. See [widget integration](swap-widgets.md) and
[deployment](../deploy/README.md).

## Wallet swaps

For Solana, the provider must allow the site origin, JSON POST and the
`solana-client` header. Verify that `getAccountInfo` returns a JSON-RPC result
with the browser Origin header, since HTTP 200 can still contain a 403 error.
Do not put a private API key in a public URL. The backend has its own
[Solana RPC pair](../deploy/README.md#runtime-otc-configuration).

The shared frontend menu connects injected/Reown EVM wallets, NEAR Wallet
Selector, TronLink and EVER Wallet on their supported mainnets. Connections are
shared between the header and route instructions. Networks with more than one
compatible connection open a searchable connector step with a back action:
Solana and Sui list their injected adapters, and EVM lists injected providers
next to WalletConnect. The optional frontend `PUBLIC_REOWN_PROJECT_ID` enables
WalletConnect on EVM and Solana mainnet. Without a project ID the picker
still lists injected providers and mobile wallet browser links. For Solana,
the regular WalletConnect option uses the Solana adapter. Pay3Flow's own QR
uses WalletConnect Sign Client to request mainnet message and transaction
signing in a separate session. Solflare uses the local App-Icon.svg
from https://www.solflare.com/wp-content/uploads/2024/11/App-Icon.svg.

The EVM picker remembers the selected connector across reloads. When an
injected wallet reports an unknown network, the picker asks it to add the
chain, then checks the active chain and switches if necessary. To trace
failed switches, set `localStorage.setItem("pay3flow.debug.wallet", "1")`
in the browser console. This logs the connector ID, chain ID and error code.
QR pairing also logs the selected network and connector ID with this flag.
Remove the key to disable tracing.

The OTC [QR connection method](otc-service.md#connecting-a-wallet-by-qr)
uses the configured DApp connectors independently of `qr_funding`, which
enables temporary deposits and payout address sharing. Configure the public
site origin in the Reown project and serve the TON Connect manifest at a
URL reachable by the phone. The Pay3Flow picker renders the live request
and passes it to the selected app on mobile. Keep pairing URIs out of
application logs and the payout address API.

TON offers Trust Wallet directly when its TON Connect bridge is injected.
NEAR Wallet Selector also lists an injected provider at `trustwallet.near`
or `window.near` when it implements the selector's account and signing methods.
Receiving a token alone does not establish signing support. The OTC buy-offer
recipient follows the connected wallet or verified EVM address. Selecting a
missing wallet opens connection options. The order remains visible during signing.

NEAR Intents execution supports deposits from the supported EVM networks, NEAR,
and TRON. CoW execution is limited to supported same-chain ERC20 pairs.
Symbiosis execution requires a source-chain entry in
`symbiosis_execution_contracts`, formatted as `chain-id=router,gateway[,onchain-gateway]`; NEAR
origins and destinations use NEAR Intents. The repository configuration includes
the TRON and supported EVM Symbiosis contracts. Everscale connection does not
add a native Everscale swap action.

These limits describe Pay3Flow native execution. CoW and Aurora widgets have
their own wallet flows; Symbiosis can embed its public app. A missing native
`execution` descriptor does not hide the swap chapter. `SWAP guide` and an
external provider link remain available. Provider-owned widget submissions use
provider tracking rather than automatically creating Pay3Flow execution records.

Quotes use live token precision and expire. Source and recipient addresses are
validated for their respective networks. Wallet account or network changes
invalidate prepared signing actions. After broadcast, the browser retains the
reference so tracking can resume without signing again.

## Production rules

- Keep `config.toml` free of credentials and private keys.
- Replace every development secret before production.
- Use TLS for browser, API, ActivityPub, database, and cache connections where
  the network is not fully trusted.
- Disable mock FX, mock settlement, and unreviewed external adapters before
  enabling real-money behavior.

## OTC route

`OTC_CONFIG_FILE` selects a private JSON configuration file; the route is disabled when absent. See [OTC setup](otc-service.md) and `backend/otc.example.json`. Initial booking state is paused. Record the independent RPCs, deployed wallet profile, desk/operator policies, tested alert routes and live-gate evidence before enabling it. Demo and live deployments require separate databases; the database mode and each quote are bound to their original environment.

Direct same-network OTC transfers on non-Ethereum EVM chains additionally
require `p2p_evm_rpcs` in that private JSON file. It maps a canonical network
ID to two independently operated HTTPS RPC endpoints; supported IDs are
`base`, `arbitrum-one`, `optimism`, `bnb-smart-chain`, `gnosis`, `polygon-pos`
and `avalanche-c`. A missing pair keeps that direct network unavailable; it
does not disable routed cross-network settlement. Direct same-network
settlement on NEAR and TRON is not implemented. Routed fee costs are quoted
before the principal payment is signed and quoted again when preparing fee
collection.
