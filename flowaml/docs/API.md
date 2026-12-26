# FlowAML API

All `/v1/*` endpoints require the shared API key when `FLOWAML_API_KEY` is configured.
Accepted headers:

- `x-api-key: <key>`
- `Authorization: Bearer <key>`

Responses are JSON. Errors use `{ "error": "message" }` with a 4xx/5xx status code.

## `GET /health`

Public liveness and database probe.

```json
{ "status": "ok", "service": "flowaml", "version": "flowaml-1" }
```

Returns `503` with `{ "status": "unavailable" }` when PostgreSQL cannot be reached.

## `GET /v1/check?network={network}&address={address}[&refresh=1]`

Scores one wallet. `network` accepts the canonical names below and common aliases
(`eth`, `bsc`, `avax`, `arb`, `op`, `sol`, `trx`, `ever`, etc.). `address` is
canonicalized for the network before lookup. Set `refresh=1` to bypass the cache.

Supported networks: `ethereum`, `optimism`, `bnb-smart-chain`, `gnosis`,
`polygon-pos`, `avalanche-c`, `arbitrum-one`, `base`, `sei`, `linea`, `plasma`, `ink`, `ton`, `near`,
`everscale`, `solana`, `tron`, `sui`, `aptos`.

Example response:

```json
{
  "network": "ethereum",
  "address": "0x1111111111111111111111111111111111111111",
  "score": 9,
  "rating": "safe",
  "risk_score": 10,
  "risk": 10,
  "level": "low",
  "status": "completed",
  "findings": [],
  "breakdown": {
    "sanctions": 0,
    "freezes": 0,
    "labels": 0,
    "heuristics": 0,
    "fallback": 10
  },
  "checked_at": "2026-01-01T00:00:00Z",
  "expires_at": "2026-01-01T00:05:00Z",
  "cached": false,
  "version": "flowaml-1"
}
```

`score` is always `1..=10`:

- `8..=10` — `safe`
- `4..=7` — `mistrust`
- `1..=3` — `danger`

`findings` lists matched entries and heuristics. Each finding has `kind`
(`sanction`, `freeze`, `label`, `heuristic`), `category`, `label`, `source`,
`reference`, `weight` and `description`. `breakdown` shows the maximum weight per
group and the baseline `fallback` (10 for an unknown wallet, 0 for a verified/trusted
entry). `level` is a legacy alias derived from `risk_score`: `critical` 80–100,
`high` 50–79, `medium` 20–49, `low` 0–19.

### `GET /v1/meta`

Describes the service, supported networks, scoring bands and cache TTL.

## Risk entries

Entries are stored in `aml_entries` and matched by canonical address for the requested
network or for network `any`. Writing an entry recalculates future checks; cached
checks expire after `FLOWAML_CACHE_TTL_SECS`.

### `POST /v1/entries`

```json
{
  "kind": "label",
  "network": "ethereum",
  "address": "0x1111111111111111111111111111111111111111",
  "category": "mixer",
  "label": "Known mixer",
  "source": "manual-review",
  "reference": "case-42",
  "risk_weight": 90,
  "metadata": {}
}
```

- `kind`: `sanction`, `freeze` or `label` (required; fixed on the convenience endpoints).
- `network`: canonical network or `any` (default `any`).
- `address`: required; validated and canonicalized for the network.
- `category`: lowercase letters, digits and underscores, max 32 chars. Defaults:
  `sanctioned` for sanctions, `frozen` for freezes, `high_risk` for labels.
- `label`: max 256 chars; defaults from the kind.
- `source`: max 128 chars, default `manual`.
- `reference`: optional, max 512 chars.
- `risk_weight`: optional `0..=100`; default weights depend on kind/category (sanction
  100, freeze 95, mixer/exploit 90, scam/fraud 85, high_risk 70, exchange/bridge/dex
  10, verified/trusted/vetted 0, other labels 40).
- `metadata`: optional JSON object.

Upserts on `(network, address, kind, category, label)` and returns the stored entry.

Convenience endpoints with the same payload (without `kind`):

- `GET`/`POST /v1/sanctions`
- `GET`/`POST /v1/frozen`
- `GET`/`POST /v1/labels`

Listing endpoints accept `network`, `address` (requires `network`), `active`, `limit`
(1–500, default 100) and `kind` (on `/v1/entries` only), and return a JSON array of
entries ordered newest first.

### `DELETE /v1/entries/{id}`

Deletes an entry and returns `{ "deleted": true, "id": 123 }`, or `404`.

## `GET /v1/requests`

Audit log of check requests, newest first. Accepts `network`, `address` (requires
`network`) and `limit` (1–500, default 100). Each row contains `id`, `network`,
`address`, `score`, `risk_score`, `rating`, `cached`, `findings_count` and
`requested_at`.
