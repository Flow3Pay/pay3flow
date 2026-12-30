use axum::Json;
use serde_json::{json, Map, Value};

/// Return the OpenAPI document used by the Scalar API reference.
pub async fn document(
    axum::extract::State(b2b_enabled): axum::extract::State<bool>,
) -> Json<Value> {
    Json(api_document(b2b_enabled))
}

fn api_document(b2b_enabled: bool) -> Value {
    let mut paths = Map::new();
    for operation in OPERATIONS {
        add_operation(&mut paths, *operation);
    }

    if !b2b_enabled {
        paths.retain(|path, _| !pay3flow_runtime::http::is_b2b_path(path));
    }
    json!({
        "openapi": "3.0.3",
        "info": {
            "title": "Pay3Flow API",
            "version": env!("CARGO_PKG_VERSION"),
            "description": "Pay3Flow routes payments and cross-border exchanges between fiat and digital-asset rails.\n\n## Quick start\n\n1. Register or log in with an email and one-time code.\n2. Copy the returned `token` into the **Authorize** dialog as a bearer token.\n3. Create a payment or exchange order.\n\nAmounts in exchange endpoints use the smallest currency unit (for example, cents). Amounts in the payment endpoint are decimal currency units. `Idempotency-Key` is recommended for every request that creates or confirms a transaction.\n\nWebSocket endpoints are listed for discovery; use a WebSocket client to interact with them."
        },
        "servers": [{ "url": "/", "description": "Current Pay3Flow gateway for SWAP, OTC, B2B and users" }],
        "tags": [
            { "name": "System", "description": "Health and metrics endpoints." },
            { "name": "Authentication", "description": "Create a user session and inspect the current user. The returned JWT is used by protected endpoints." },
            { "name": "Referrals", "description": "Direct referral attribution and commission balances." },
            { "name": "Payments", "description": "Create and monitor one-step payments." },
            { "name": "Exchange", "description": "Create an exchange order, discover solvers, select a quote and track settlement." },
            { "name": "Solver", "description": "Solver-facing order and quote endpoints." },
            { "name": "Catalogs", "description": "Public banks, networks, providers and exchange-pair catalogs." },
            { "name": "HEX", "description": "Read-only GNK/USDT market, account and simulation data. Wallets publish trading intents directly." },
            { "name": "Routing", "description": "P2P search, route execution and route reputation." },
            { "name": "OTC", "description": "Wallet sessions, profile avatars, public advertisements and peer-to-peer settlements." },
            { "name": "B2B", "description": "Crypto routing for businesses. Merchant sessions manage projects and issue scoped keys in the instance's payment environment." },
            { "name": "Administration", "description": "Protected operational controls. These endpoints require the configured admin bearer token." },
            { "name": "WebSockets", "description": "Real-time rates, payment events and route updates." },
            { "name": "ActivityPub", "description": "Federation and marketplace discovery endpoints." },
            { "name": "Debug", "description": "Development and diagnostics endpoints; do not expose them publicly without access controls." }
        ],
        "paths": paths,
        "components": components()
    })
}

fn components() -> Value {
    let mut components = json!({
        "securitySchemes": {
            "bearerAuth": {
                "type": "http",
                "scheme": "bearer",
                "bearerFormat": "JWT",
                "description": "JWT returned by `/api/auth/register`, `/api/auth/login`, or an OTC wallet session proof."
            },
            "b2bProjectToken": {
                "type": "http", "scheme": "bearer", "bearerFormat": "sk_test_… or sk_live_…",
                "description": "A scoped project key valid in the environment in which it was issued. Its secret is available only in the creation response."
            },
            "adminBearerAuth": {
                "type": "http",
                "scheme": "bearer",
                "description": "Admin token configured by the backend operator."
            }
        },
        "schemas": {
            "AuthCodeRequest": {
                "type": "object",
                "required": ["email", "code"],
                "properties": {
                    "email": { "type": "string", "format": "email", "example": "user@example.com" },
                    "code": { "type": "string", "description": "One-time code delivered to the email address.", "example": "123456" },
                    "referral_code": { "type": "string", "description": "Optional inviter code, accepted only when a new account is registered.", "example": "A1B2C3D4E5F60718" }
                }
            },
            "AuthToken": {
                "type": "object",
                "required": ["token"],
                "properties": { "token": { "type": "string", "description": "JWT bearer token." } }
            },
            "AnonymousRegisterRequest": {
                "type": "object",
                "required": ["anonymous_id"],
                "additionalProperties": false,
                "properties": {
                    "anonymous_id": { "type": "string", "format": "uuid", "description": "Random browser-generated pseudonymous ID kept in localStorage." },
                    "region": { "type": "string", "description": "Optional coarse region resolved by the browser (e.g. \"Berlin, Germany\"). The server never performs its own IP geo lookup; when omitted the operator notification reports an unknown region.", "example": "Berlin, Germany" }
                }
            },
            "AnonymousUser": {
                "type": "object",
                "required": ["anonymous_id"],
                "properties": {
                    "anonymous_id": { "type": "string", "format": "uuid" }
                }
            },
            "MarketValuesRequest": {
                "type": "object",
                "required": ["items"],
                "properties": { "items": { "type": "array", "minItems": 1, "maxItems": 4, "items": { "type": "object", "required": ["asset", "amount"], "properties": {
                    "asset": { "type": "string", "example": "BTC" },
                    "amount": { "type": "string", "example": "0.5" }
                } } } }
            },
            "MarketValuesResponse": {
                "type": "object",
                "required": ["source", "stale", "values"],
                "properties": {
                    "source": { "type": "string", "example": "Gate.io" },
                    "stale": { "type": "boolean" },
                    "values": { "type": "array", "items": { "type": "object", "required": ["asset", "amount", "price_usd", "value_usd", "price_timestamp"], "properties": {
                        "asset": { "type": "string" }, "amount": { "type": "string" },
                        "price_usd": { "type": "number", "nullable": true }, "value_usd": { "type": "number", "nullable": true },
                        "price_timestamp": { "type": "integer", "format": "int64", "nullable": true }
                    } } }
                }
            },
            "ReferenceRateSource": {"type": "object", "required": ["name", "url", "published_at", "fetched_at"], "properties": {"name": {"type": "string"}, "url": {"type": "string"}, "published_at": {"type": "string"}, "fetched_at": {"type": "string"}}},
            "ReferenceRate": {"type": "object", "required": ["from", "to", "rate", "sources", "method", "sample_count", "stale"], "properties": {"from": {"type": "string"}, "to": {"type": "string"}, "rate": {"type": "number", "exclusiveMinimum": true, "minimum": 0}, "sources": {"type": "array", "items": {"$ref": "#/components/schemas/ReferenceRateSource"}}, "method": {"type": "string", "enum": ["identity", "official", "median_bank_midpoint", "cross_via_usd"]}, "sample_count": {"type": "integer", "minimum": 1}, "stale": {"type": "boolean"}}},
            "ReferenceRatesResponse": {"type": "object", "required": ["from", "to", "market", "rates", "unavailable_sources"], "properties": {"from": {"type": "string"}, "to": {"type": "string"}, "market": {"type": "string", "enum": ["cash", "noncash"]}, "rates": {"type": "array", "items": {"$ref": "#/components/schemas/ReferenceRate"}}, "unavailable_sources": {"type": "array", "items": {"type": "object", "required": ["name", "url"], "properties": {"name": {"type": "string"}, "url": {"type": "string", "format": "uri"}}}}}},
            "MarketPricesResponse": {
                "type": "object",
                "required": ["source", "stale", "updated_at", "prices", "fiat"],
                "properties": {
                    "source": { "type": "string", "example": "Gate.io" },
                    "stale": { "type": "boolean" },
                    "updated_at": { "type": "integer", "format": "int64", "nullable": true, "description": "Unix time of the last successful server refresh." },
                    "prices": { "type": "object", "additionalProperties": { "type": "number", "format": "double" }, "description": "USD price per one unit of each supported asset." },
                    "fiat": { "type": "object", "additionalProperties": { "type": "number", "format": "double", "exclusiveMinimum": true, "minimum": 0 }, "description": "Fresh informational USD benchmark per one unit of each supported fiat currency." }
                }
            },
            "User": {
                "type": "object",
                "required": ["id", "email", "referral_code"],
                "properties": {
                    "id": { "type": "string", "format": "uuid" },
                    "email": { "type": "string", "format": "email" },
                    "referral_code": { "type": "string" }
                }
            },
            "NewPayment": {
                "type": "object",
                "required": ["amount", "currency", "from", "to"],
                "properties": {
                    "amount": { "type": "number", "format": "double", "minimum": 0, "exclusiveMinimum": true, "example": 100.5 },
                    "currency": { "type": "string", "description": "Source currency, for example EUR.", "example": "EUR" },
                    "from": { "type": "string", "description": "Source account or payment address.", "example": "sender@example.com" },
                    "to": { "type": "string", "description": "Destination account or payment address.", "example": "recipient@example.com" },
                    "to_geo": { "type": "string", "description": "Optional destination country or region.", "example": "DE" },
                    "method": { "type": "string", "description": "Optional payment method.", "example": "bank_transfer" },
                    "to_currency": { "type": "string", "description": "Optional destination currency for conversion.", "example": "USD" }
                }
            },
            "PaymentView": {
                "type": "object",
                "required": ["transaction"],
                "properties": {
                    "transaction": { "$ref": "#/components/schemas/Transaction" },
                    "route": { "$ref": "#/components/schemas/Route" },
                    "quote": { "$ref": "#/components/schemas/Quote" }
                }
            },
            "Transaction": {
                "type": "object",
                "description": "Persisted payment. Amount fields are in minor currency units.",
                "properties": {
                    "id": { "type": "string", "format": "uuid" },
                    "status": { "type": "string", "enum": ["pending", "matched", "executing", "done", "failed"] },
                    "from_amount": { "type": "integer", "format": "int64" },
                    "from_currency": { "type": "string" },
                    "to_amount": { "type": "integer", "format": "int64", "nullable": true },
                    "to_currency": { "type": "string", "nullable": true },
                    "from_account": { "type": "string" },
                    "to_account": { "type": "string" },
                    "method": { "type": "string", "nullable": true },
                    "fees": { "type": "integer", "format": "int64" },
                    "provider": { "type": "string", "nullable": true },
                    "external_id": { "type": "string", "nullable": true },
                    "created_at": { "type": "string", "format": "date-time" },
                    "updated_at": { "type": "string", "format": "date-time" }
                }
            },
            "Route": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "format": "uuid" },
                    "acquirer_slug": { "type": "string" },
                    "fee_percent": { "type": "number", "format": "double" },
                    "exchange_rate": { "type": "number", "format": "double", "nullable": true },
                    "status": { "type": "string" },
                    "source": { "type": "string" }
                }
            },
            "Quote": {
                "type": "object",
                "properties": {
                    "request": { "$ref": "#/components/schemas/PaymentRequest" },
                    "source": { "type": "string" },
                    "candidates": { "type": "array", "items": { "$ref": "#/components/schemas/JsonObject" } },
                    "best": { "$ref": "#/components/schemas/JsonObject", "nullable": true },
                    "quoted_at": { "type": "string", "format": "date-time" }
                }
            },
            "PaymentRequest": {
                "allOf": [{ "$ref": "#/components/schemas/NewPayment" }]
            },
            "CreateExchangeOrder": {
                "type": "object",
                "required": ["source_country", "source_currency", "source_amount_minor", "source_method_type", "target_country", "target_currency", "target_method_type"],
                "properties": {
                    "source_country": { "type": "string", "example": "RU" },
                    "source_currency": { "type": "string", "example": "RUB" },
                    "source_amount_minor": { "type": "integer", "format": "int64", "description": "Amount in the smallest source-currency unit.", "example": 100000 },
                    "source_method_type": { "type": "string", "example": "bank_card" },
                    "source_method_ref": { "type": "string", "nullable": true },
                    "target_country": { "type": "string", "example": "DE" },
                    "target_currency": { "type": "string", "example": "EUR" },
                    "target_amount_min_minor": { "type": "integer", "format": "int64", "nullable": true },
                    "target_method_type": { "type": "string", "example": "bank_transfer" },
                    "target_method_ref": { "type": "string", "nullable": true },
                    "deadline_at": { "type": "string", "format": "date-time", "nullable": true }
                }
            },
            "ExchangeOrder": {
                "type": "object",
                "description": "Exchange order and its current lifecycle state.",
                "properties": {
                    "id": { "type": "string", "format": "uuid" },
                    "status": { "type": "string", "enum": ["created", "discovering", "quoting", "quoted", "locked", "token_settling", "money_settling", "proof_pending", "done", "failed", "expired", "cancelled", "disputed"] },
                    "funding_status": { "type": "string" },
                    "source_currency": { "type": "string" },
                    "source_amount_minor": { "type": "integer", "format": "int64" },
                    "pay3flow_fee_minor": { "type": "integer", "format": "int64", "description": "Pay3Flow service fee in the source currency." },
                    "pay3flow_fee_currency": { "type": "string" },
                    "target_currency": { "type": "string" },
                    "target_amount_min_minor": { "type": "integer", "format": "int64", "nullable": true },
                    "selected_quote_id": { "type": "string", "format": "uuid", "nullable": true },
                    "failure_code": { "type": "string", "nullable": true },
                    "failure_message": { "type": "string", "nullable": true },
                    "created_at": { "type": "string", "format": "date-time" },
                    "updated_at": { "type": "string", "format": "date-time" }
                }
            },
            "ConfirmOrderRequest": {
                "type": "object",
                "properties": { "quote_id": { "type": "string", "format": "uuid", "nullable": true } }
            },
            "FundingConfirmRequest": {
                "type": "object",
                "required": ["accepts_terms", "terms_version"],
                "properties": {
                    "accepts_terms": { "type": "boolean", "example": true },
                    "terms_version": { "type": "string", "example": "2026-01" }
                }
            },
            "SubmitProofRequest": {
                "type": "object",
                "required": ["proof_type", "proof_payload"],
                "properties": {
                    "proof_type": { "type": "string", "example": "bank_transfer_receipt" },
                    "proof_payload": { "type": "object", "additionalProperties": true }
                }
            },
            "ReferralProfile": {
                "type": "object",
                "required": ["referral_code", "commission_bps", "direct_referrals", "network_size", "balances", "recent_commissions"],
                "properties": {
                    "referral_code": { "type": "string" },
                    "commission_bps": { "type": "integer", "example": 1000, "description": "Direct-referral share of Pay3Flow's service fee in basis points." },
                    "direct_referrals": { "type": "integer", "format": "int64" },
                    "network_size": { "type": "integer", "format": "int64", "description": "All descendants in the referral tree; commission is paid only for direct referrals." },
                    "balances": { "type": "array", "items": { "$ref": "#/components/schemas/JsonObject" } },
                    "recent_commissions": { "type": "array", "items": { "$ref": "#/components/schemas/JsonObject" } }
                }
            },
            "JsonObject": { "type": "object", "additionalProperties": true },
            "JsonResponse": { "type": "object", "additionalProperties": true },
            "OtcAmlScore": {
                "type":"integer", "minimum":0, "maximum":10, "default":0,
                "description":"0 awaiting assessment, 1–3 Danger, 4–7 Mistrust, 8–10 Safe. Higher scores indicate lower estimated risk. AML data is indicative and may be inaccurate."
            },
            "OtcWalletCustodyPreference": {
                "type": "object",
                "required": ["network", "address", "custodial", "created_at", "updated_at"],
                "properties": {
                    "network": { "type": "string", "description": "Canonical OTC wallet network id." },
                    "address": { "type": "string", "description": "Canonical wallet address whose ownership was proven for this OTC account." },
                    "custodial": { "type": "boolean", "description": "Legacy payout preference. New funded orders always withdraw from the Intents vault to the recorded destination." },
                    "created_at": { "type": "string", "format": "date-time", "nullable": true },
                    "updated_at": { "type": "string", "format": "date-time", "nullable": true }
                }
            },
            "OtcWalletChallengeRequest": {
                "type": "object",
                "additionalProperties": false,
                "required": ["chain", "address"],
                "properties": {
                    "chain": { "type": "string", "description": "Canonical OTC wallet network id. EVM chains require two configured independent RPC endpoints for proof verification." },
                    "address": { "type": "string", "minLength": 1, "maxLength": 256 }
                }
            },
            "OtcWalletProof": {
                "type": "object",
                "required": ["chain", "address", "verified"],
                "properties": {
                    "chain": { "type": "string" },
                    "address": { "type": "string" },
                    "verified": { "type": "boolean" }
                }
            },
            "Error": {
                "type": "object",
                "properties": {
                    "error": { "type": "string", "example": "unauthorized" },
                    "message": { "type": "string", "example": "invalid or expired token" }
                },
                "additionalProperties": true
            }
        }
    });
    components["securitySchemes"]["b2bWalletSession"] = json!({
        "type": "http", "scheme": "bearer",
        "description": "One-hour wallet session for managing B2B projects."
    });
    let schemas = components["schemas"]
        .as_object_mut()
        .expect("OpenAPI schemas must be an object");
    for (name, schema) in otc_wallet_proof_schemas() {
        schemas.insert(name, schema);
    }
    schemas.insert(
        "OtcP2pDeal".into(),
        json!({
            "type": "object", "additionalProperties": true,
            "properties": {
                "id": {"type":"string","format":"uuid"},
                "state": {"type":"string"},
                "phase": {"type":"string","description":"Current transfer stage. Final deposit, EVER delivery, stablecoin withdrawal and fee settlement are distinct stages."},
                "fee_policy": {
                    "type":"object", "additionalProperties":true,
                    "description":"Amounts are integer strings in six-decimal units. The stablecoin payer reviews the booked gross amount before confirming.",
                    "properties":{
                        "net_units":{"type":"string","description":"Agreed stablecoin payout."},
                        "fee_units":{"type":"string","description":"Service fee plus any booked WalletConnect supplement in USDT."},
                        "route_cost_units":{"type":"string","description":"Quoted deposit and withdrawal costs in the payer's token, separate from the platform fee."},
                        "gross_units":{"type":"string","description":"Single deposit including seller net, platform fee and quoted route costs."}
                    }
                },
                "ever_delivered": { "type": "boolean", "description": "Confirmed delivery from the temporary EVER wallet to the buyer." },
                "settlement_phase": {
                    "type":"string",
                    "description":"Optional service or provider stage. No additional participant transfer is required. Review a delayed, failed, underfunded or refunded leg with support using the deal ID.",
                    "enum":["ever_pending","ever_submitted","ever_delayed","ever_underfunded","ever_failed",
                        "intents_quote_retry","intents_quote_over_budget","intents_submitted","intents_processing",
                        "intents_review","intents_refunded","gas_delayed","stablecoin_pending","settlement_review"]
                }
            }
        }),
    );
    schemas.insert(
        "OtcOfferFunding".into(),
        json!({
            "type":"object", "required":["id","terms","attempt","state","expires_at"],
            "properties":{
                "id":{"type":"string","format":"uuid","description":"Private deposit ID, also the offer ID once confirmed."},
                "terms":{"type":"object","description":"Fixed amounts, network and booked fee policy."},
                "destination_pending":{"type":"boolean","description":"A payout address is required before publication or matching. The client opens the scanner for an empty address or previews the saved address as a QR code. Submit only the confirmed address."},
                "target_id":{"type":"string","format":"uuid","nullable":true},
                "trade_id":{"type":"string","format":"uuid","nullable":true},
                "expires_at":{"type":"string","format":"date-time"},
                "state":{"type":"string","enum":["prepared","submitted","confirming","failed","expired","open","taken","settled","refunding","refunded"]},
                "attempt":{"type":"object","properties":{
                    "id":{"type":"string","format":"uuid"},
                    "kind":{"type":"string","enum":["payment","payout"]},
                    "state":{"type":"string"},
                    "reference":{"type":"string","nullable":true},
                    "instructions":{"type":"object","description":"Send the exact leg.transfer_amount in atomic units to leg.recipient. For a connected wallet use call and post the reference to submit_path relative to /api/otc.",
                        "properties":{"qr_deposit":{"type":"boolean","description":"External transfer. Encode only leg.recipient. NEAR also requires the sender address and transaction hash."},
                        "leg":{"type":"object","properties":{"chain":{"type":"string"},"sender":{"type":"string"},"recipient":{"type":"string"},"transfer_amount":{"type":"string"}}}}
                    }
                }}
            }
        }),
    );
    schemas.insert(
        "OtcConfig".into(),
        json!({
            "type": "object",
            "additionalProperties": true,
            "properties": {
                "background_offers": {"type":"boolean","description":"Public P2P orders require a finalized Intents credit or EVER deposit."},
                "qr_funding": {"type":"boolean","description":"Single-use order deposits and address entry are available without a wallet login."},
                "funding_available": {"type":"boolean","description":"P2P funding has distinct direct and swap contracts, a NEAR fee recipient, a command-only relay and chain readers. Stablecoin deposits still need a quote."},
                "funding_networks": {"type":"array","items":{"type":"string","enum":["ethereum","solana","near"]}},
                "wallet_login_available": {"type":"boolean"},
                "wallet_login_chains": {
                    "type":"array","items":{"type":"string"},
                    "description":"When sign-in is available, a fresh proof from any one linked wallet on these networks restores the account."
                },
                "wallet_proof_chains": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Networks where the OTC service currently accepts protocol-specific wallet ownership proofs. NEAR requires two configured RPC endpoints; TON accepts only recognized standard wallet versions."
                },
                "wallet_custody_chains": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "OTC receiving networks supported by wallet custody preferences."
                },
                "p2p_fee": {
                    "type": "object",
                    "description": "The vault deployment sets the rate for all connectors (example 3% of net in the deposited token). The rate is null if the vault cannot accept deposits. Route costs are separate. The optional WalletConnect supplement applies only to legacy routes. Accepted amounts are frozen.",
                    "properties": {
                        "rate": { "type": "string", "nullable": true, "example": "0.03" },
                        "payer": { "type": "string", "example": "stablecoin_sender" },
                        "currency": { "type": "string", "example": "USDT" },
                        "connection_fee_units": { "type": "string", "description": "WalletConnect payer supplement in six-decimal USDT; \"0\" disables it." },
                        "connection_fee": { "type": "string", "description": "Operator-configured WalletConnect supplement as a decimal USDT string." }
                    }
                }
            }
        }),
    );
    schemas.insert(
        "CreateRouteExecution".into(),
        create_route_execution_schema(),
    );
    schemas.insert(
        "SubmitRouteExecution".into(),
        submit_route_execution_schema(),
    );
    schemas.insert("RouteExecution".into(), route_execution_schema());
    let project_schemas = json!({
        "B2BWalletChallengeRequest": {
            "type": "object", "additionalProperties": false, "required": ["address"],
            "properties": {
                "address": { "type": "string", "description": "Address on the selected wallet network." },
                "chain": { "type": "string", "default": "ethereum", "description": "Select a network returned by GET /api/b2b/session/chains." },
                "origin": { "type": "string", "format": "uri", "description": "Origin of the dashboard the merchant is signing on, sent by its server-side proxy. Honoured only when it is as local as this instance; a deployment always signs for its configured origin." }
            }
        },
        "B2BWalletChallenge": {
            "type": "object", "required": ["id", "chain", "message", "origin", "expires_at"],
            "properties": {
                "id": { "type": "string", "format": "uuid" },
                "chain": { "type": "string" },
                "message": { "type": "string", "description": "Sign this exact text with the selected wallet's message-signing protocol." },
                "origin": { "type": "string", "format": "uri" },
                "expires_at": { "type": "string", "format": "date-time" },
                "everscale_data": { "type": "string", "format": "byte" },
                "near_nonce": { "type": "string", "format": "byte" },
                "near_recipient": { "type": "string" },
                "ton_network": { "type": "string" }
            }
        },
        "B2BWalletProof": {
            "$ref": "#/components/schemas/OtcWalletProofRequest"
        },
        "B2BWalletSession": {
            "type": "object", "required": ["token"],
            "properties": { "token": { "type": "string", "description": "B2B Projects bearer session" } }
        },
        "B2BProject": {
                "type": "object", "required": ["id", "name"],
                "properties": { "id": { "type": "string", "format": "uuid" }, "name": { "type": "string" } }
            },
            "B2BProjectRequest": {
                "type": "object", "additionalProperties": false, "required": ["name"],
                "properties": { "name": { "type": "string", "minLength": 2, "maxLength": 64 } }
            },
            "B2BTokenRequest": {
                "type": "object", "additionalProperties": false, "required": ["name", "scopes"],
                "properties": {
                    "name": { "type": "string", "minLength": 2, "maxLength": 64 },
                    "env": { "type": "string", "enum": ["test", "live"], "default": "test", "description": "Must match the instance environment. Live keys require an active merchant." },
                    "scopes": { "type": "array", "minItems": 1, "uniqueItems": true,
                        "items": { "type": "string", "enum": ["orders:write", "orders:read"] } },
                    "daily_request_limit": { "type": "integer", "format": "int64", "minimum": 0, "maximum": 10000000,
                        "description": "Requests per UTC day. 0 means no limit and is the default." }
                }
            },
            "B2BTokenEnvironment": {
                "type": "object", "required": ["env", "can_issue"],
                "properties": {
                    "env": { "type": "string", "enum": ["test", "live"] },
                    "can_issue": { "type": "boolean" }
                }
            },
            "B2BToken": {
                "type": "object", "required": ["id", "name", "prefix", "env", "status", "scopes", "daily_request_limit", "requests_today", "last_used_at", "created_at", "revoked_at"],
                "properties": {
                    "id": { "type": "string", "format": "uuid" }, "name": { "type": "string" },
                    "prefix": { "type": "string" }, "env": { "type": "string" },
                    "status": { "type": "string", "enum": ["active", "revoked"] },
                    "scopes": { "type": "array", "items": { "type": "string" } },
                    "daily_request_limit": { "type": "integer", "format": "int32", "minimum": 0, "description": "Requests per UTC day; 0 means no limit." },
                    "requests_today": { "type": "integer", "format": "int64", "minimum": 0, "description": "Requests already charged to the key in the current UTC day." },
                    "last_used_at": { "type": "string", "format": "date-time", "nullable": true },
                    "created_at": { "type": "string", "format": "date-time" },
                    "revoked_at": { "type": "string", "format": "date-time", "nullable": true }
                }
            },
            "B2BTokenCreated": {
                "type": "object", "required": ["token", "secret"],
                "properties": { "token": { "$ref": "#/components/schemas/B2BToken" }, "secret": { "type": "string" } }
            },
            "B2BActivityPoint": {
                "type": "object",
                "required": ["bucket_start", "requests", "ok", "errors_4xx", "errors_5xx", "latency_avg_ms", "latency_p50_ms", "latency_p95_ms", "partial"],
                "properties": {
                    "bucket_start": { "type": "string", "format": "date-time" },
                    "requests": { "type": "integer", "format": "int64", "minimum": 0 },
                    "ok": { "type": "integer", "format": "int64", "minimum": 0, "description": "2xx/3xx remainder of the bucket." },
                    "errors_4xx": { "type": "integer", "format": "int64", "minimum": 0 },
                    "errors_5xx": { "type": "integer", "format": "int64", "minimum": 0 },
                    "latency_avg_ms": { "type": "integer", "format": "int64", "nullable": true, "description": "Exact mean; null when the bucket carried no requests." },
                    "latency_p50_ms": { "type": "integer", "format": "int64", "nullable": true, "description": "Request-weighted median of the hourly buckets; null until the rollup writes percentiles." },
                    "latency_p95_ms": { "type": "integer", "format": "int64", "nullable": true, "description": "Worst hourly p95 inside the bucket." },
                    "partial": { "type": "boolean", "description": "The bucket is still being written to." }
                }
            },
            "B2BActivityTotals": {
                "type": "object",
                "required": ["requests", "ok", "errors_4xx", "errors_5xx", "latency_avg_ms", "latency_p95_ms"],
                "properties": {
                    "requests": { "type": "integer", "format": "int64", "minimum": 0 },
                    "ok": { "type": "integer", "format": "int64", "minimum": 0 },
                    "errors_4xx": { "type": "integer", "format": "int64", "minimum": 0 },
                    "errors_5xx": { "type": "integer", "format": "int64", "minimum": 0 },
                    "latency_avg_ms": { "type": "integer", "format": "int64", "nullable": true },
                    "latency_p95_ms": { "type": "integer", "format": "int64", "nullable": true }
                }
            },
            "B2BKeyUsage": {
                "type": "object",
                "required": ["id", "name", "prefix", "env", "status", "scopes", "project_id", "project_name", "daily_request_limit", "requests_today", "requests", "errors", "last_used_at"],
                "properties": {
                    "id": { "type": "string", "format": "uuid" }, "name": { "type": "string" },
                    "prefix": { "type": "string" }, "env": { "type": "string" },
                    "status": { "type": "string", "enum": ["active", "revoked"] },
                    "scopes": { "type": "array", "items": { "type": "string" } },
                    "project_id": { "type": "string", "format": "uuid" },
                    "project_name": { "type": "string" },
                    "daily_request_limit": { "type": "integer", "format": "int32", "minimum": 0 },
                    "requests_today": { "type": "integer", "format": "int64", "minimum": 0 },
                    "requests": { "type": "integer", "format": "int64", "minimum": 0, "description": "Requests inside the selected period." },
                    "errors": { "type": "integer", "format": "int64", "minimum": 0 },
                    "last_used_at": { "type": "string", "format": "date-time", "nullable": true }
                }
            },
            "B2BActivity": {
                "type": "object",
                "required": ["period", "bucket", "timezone", "env", "project_id", "from", "to", "generated_at", "latest_bucket", "percentiles_pending", "totals", "series", "keys"],
                "properties": {
                    "period": { "type": "string", "enum": ["24h", "7d", "30d", "90d", "all"] },
                    "bucket": { "type": "string", "enum": ["hour", "day"] },
                    "timezone": { "type": "string", "description": "Bucket and daily-limit reset timezone. Always UTC in this phase." },
                    "env": { "type": "string", "nullable": true },
                    "project_id": { "type": "string", "format": "uuid", "nullable": true },
                    "from": { "type": "string", "format": "date-time" },
                    "to": { "type": "string", "format": "date-time" },
                    "generated_at": { "type": "string", "format": "date-time" },
                    "latest_bucket": { "type": "string", "format": "date-time", "nullable": true, "description": "Newest written usage bucket, for the freshness marker." },
                    "percentiles_pending": { "type": "boolean", "description": "Traffic exists but no bucket carries latency percentiles yet." },
                    "totals": { "$ref": "#/components/schemas/B2BActivityTotals" },
                    "series": { "type": "array", "items": { "$ref": "#/components/schemas/B2BActivityPoint" } },
                    "keys": { "type": "array", "items": { "$ref": "#/components/schemas/B2BKeyUsage" } }
                }
            },
    });
    schemas.extend(
        project_schemas
            .as_object()
            .expect("B2B project schemas are an object")
            .clone(),
    );
    schemas.insert("B2BQuoteRequest".into(), b2b_quote_request_schema());
    schemas.insert("B2BTransferRequest".into(), b2b_transfer_request_schema());
    schemas.insert("B2BCheckoutRequest".into(), b2b_checkout_request_schema());
    schemas.insert(
        "B2BTestCheckoutRequest".into(),
        json!({
            "type":"object", "additionalProperties":false,
            "required":["source","amount","recipient","refund_address"],
            "properties":{
                "source":{"type":"string","enum":["base","ethereum"]},
                "amount":{"type":"string","example":"2"},
                "recipient":{"type":"string"}, "refund_address":{"type":"string"}
            }
        }),
    );
    schemas.insert("B2BWebhookRequest".into(), b2b_webhook_request_schema());
    schemas.insert("B2BQuote".into(), b2b_quote_schema());
    schemas.insert("B2BReceivingAsset".into(), json!({
        "type":"object", "required":["asset_id","network","symbol","decimals"],
        "properties":{
            "asset_id":{"type":"string"}, "network":{"type":"string"}, "symbol":{"type":"string"},
            "decimals":{"type":"integer","minimum":0,"maximum":255},
            "contract_address":{"type":"string","nullable":true}
        }
    }));
    schemas.insert("B2BTransfer".into(), b2b_transfer_schema());
    schemas.insert("B2BCheckout".into(), b2b_checkout_schema());
    schemas.insert("B2BRoutePreview".into(), json!({
        "type": "object",
        "required": ["pending", "routes"],
        "properties": {
            "pending": {"type":"boolean"},
            "routes": {"type":"array","items":{
                "type":"object","required":["providers","input_amount","output_amount","can_checkout","missing_costs"],
                "properties":{
                    "providers":{"type":"array","items":{"type":"string","enum":["near-intents","relay"]}},
                    "input_amount":{"type":"string","example":"154.125"},
                    "output_amount":{"type":"string","example":"75"},
                    "can_checkout":{"type":"boolean"},
                    "intermediate_asset":{"type":"string","nullable":true,"example":"USDC@base"},
                    "missing_costs":{"type":"array","items":{"type":"string"}},
                    "expires_at":{"type":"string","format":"date-time","nullable":true}
                }
            }}
        }
    }));
    schemas.insert("B2BCheckoutStatus".into(), b2b_checkout_status_schema());
    schemas.insert("B2BWebhookEndpoint".into(), b2b_webhook_endpoint_schema());
    schemas.insert("B2BAnalytics".into(), b2b_analytics_schema());
    components
}

fn otc_wallet_proof_schemas() -> Vec<(String, Value)> {
    vec![
        (
            "OtcWalletChallenge".into(),
            json!({
                "type": "object",
                "required": ["id", "message", "expires_at"],
                "properties": {
                    "id": { "type": "string", "format": "uuid" },
                    "message": { "type": "string", "description": "One-use challenge bound to the origin, chain and wallet. A linking challenge also names the account. Signing authorizes no transfer." },
                    "expires_at": { "type": "string", "format": "date-time" },
                    "everscale_data": { "type": "string", "description": "Base64-encoded challenge for the EVER Wallet signing method." },
                    "withSignatureId": { "type": "boolean" },
                    "near_nonce": { "type": "string", "description": "Base64-encoded 32-byte NEP-413 nonce derived from this challenge." },
                    "near_recipient": { "type": "string", "description": "Configured application host for the NEP-413 recipient field." },
                    "ton_network": { "type": "string", "example": "-239", "description": "TON mainnet global ID used by signData." }
                }
            }),
        ),
        (
            "OtcWalletProofRequest".into(),
            json!({
                "type": "object",
                "additionalProperties": false,
                "required": ["challenge_id", "signature"],
                "properties": {
                    "challenge_id": { "type": "string", "format": "uuid" },
                    "signature": { "type": "string", "description": "Family-specific wallet signature: hex recovery signature for EVM/TRON, base64 for Everscale/NEAR/TON/Sui, and hex Ed25519 for Solana/Aptos." },
                    "public_key": { "type": "string", "description": "Protocol-encoded signing public key when required; TON and NEAR keys are checked against the canonical address or account." },
                    "proof": { "$ref": "#/components/schemas/OtcWalletProtocolProof" }
                }
            }),
        ),
        (
            "OtcWalletProtocolProof".into(),
            json!({
                "oneOf": [
                    { "$ref": "#/components/schemas/OtcNearProof" },
                    { "$ref": "#/components/schemas/OtcSolanaProof" },
                    { "$ref": "#/components/schemas/OtcSuiProof" },
                    { "$ref": "#/components/schemas/OtcAptosProof" },
                    { "$ref": "#/components/schemas/OtcTonProof" }
                ],
                "description": "Family-specific data required by NEAR, Solana, Sui, Aptos, or TON. TRON uses a recoverable signMessageV2 signature."
            }),
        ),
        (
            "OtcNearProof".into(),
            json!({
                "type": "object",
                "additionalProperties": false,
                "required": ["kind", "account_id", "recipient", "nonce"],
                "properties": {
                    "kind": { "type": "string", "enum": ["near"] },
                    "account_id": { "type": "string" },
                    "recipient": { "type": "string" },
                    "nonce": { "type": "string", "description": "Base64-encoded 32-byte NEP-413 nonce." }
                }
            }),
        ),
        (
            "OtcSolanaProof".into(),
            json!({
                "type": "object",
                "additionalProperties": false,
                "required": ["kind", "signed_message"],
                "properties": {
                    "kind": { "type": "string", "enum": ["solana"] },
                    "signed_message": { "type": "string", "description": "Base64-encoded exact UTF-8 challenge bytes." }
                }
            }),
        ),
        (
            "OtcSuiProof".into(),
            json!({
                "type": "object",
                "additionalProperties": false,
                "required": ["kind", "bytes"],
                "properties": {
                    "kind": { "type": "string", "enum": ["sui"] },
                    "bytes": { "type": "string", "description": "Base64-encoded exact message bytes returned by sui:signPersonalMessage." }
                }
            }),
        ),
        (
            "OtcAptosProof".into(),
            json!({
                "type": "object",
                "additionalProperties": false,
                "required": ["kind", "full_message", "message", "nonce", "address", "chain_id", "prefix"],
                "properties": {
                    "kind": { "type": "string", "enum": ["aptos"] },
                    "full_message": { "type": "string", "description": "Exact AIP-62 full message signed by the wallet." },
                    "message": { "type": "string", "description": "Must equal the stored challenge." },
                    "nonce": { "type": "string", "description": "Challenge UUID included in the signed message." },
                    "address": { "type": "string", "description": "AIP-62 account address returned by the wallet." },
                    "chain_id": { "type": "integer", "example": 1, "description": "Aptos mainnet chain ID." },
                    "prefix": { "type": "string", "enum": ["APTOS"] }
                }
            }),
        ),
        (
            "OtcTonProof".into(),
            json!({
                "type": "object",
                "additionalProperties": false,
                "required": ["kind", "address", "network", "timestamp", "domain", "payload"],
                "properties": {
                    "kind": { "type": "string", "enum": ["ton"] },
                    "address": { "type": "string", "description": "Raw address returned by TON Connect signData." },
                    "network": { "type": "string", "example": "-239" },
                    "timestamp": { "type": "integer", "format": "int64" },
                    "domain": { "type": "string" },
                    "payload": { "type": "string", "description": "Exact text returned by signData; must equal the stored challenge." }
                }
            }),
        ),
    ]
}

fn b2b_quote_side_schema(with_amount: bool) -> Value {
    let mut properties = json!({
        "asset": { "type": "string", "example": "USDT" },
        "network": { "type": "string", "example": "ethereum" }
    });
    if with_amount {
        properties["amount"] = json!({
            "type": "string",
            "description": "Exact decimal string. Provide an amount on exactly one side of the quote.",
            "example": "1000.00"
        });
    }
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["asset", "network"],
        "properties": properties
    })
}

fn b2b_quote_request_schema() -> Value {
    let mut output = b2b_quote_side_schema(true);
    output["properties"]["asset_id"] = json!({
        "type":"string", "description":"Exact receiving token ID from the Pay3Flow catalogue."
    });
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["input", "output", "recipient", "refund_address"],
        "properties": {
            "input": b2b_quote_side_schema(true),
            "output": output,
            "recipient": { "type": "string", "description": "Destination chain address for the delivered amount." },
            "refund_address": { "type": "string", "description": "Address that receives an unfilled deposit." },
            "env": { "type": "string", "enum": ["test", "live"], "default": "live" },
            "external_id": { "type": "string", "description": "Merchant-side identifier echoed on the order." },
            "metadata": { "type": "object", "additionalProperties": true }
        },
        "example": {
            "input": { "asset": "USDT", "network": "ethereum", "amount": "1000.00" },
            "output": { "asset": "USDT", "network": "tron" },
            "recipient": "T9yD14Nj9j7xAB4dbGeiX9h8unkKHxuWwb",
            "refund_address": "0x8ba1f109551bD432803012645Ac136ddd64DBA72"
        }
    })
}

fn b2b_transfer_request_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["quote_id"],
        "properties": {
            "quote_id": { "type": "string", "format": "uuid" },
            "external_id": { "type": "string" },
            "env": { "type": "string", "enum": ["test", "live"] }
        }
    })
}

fn b2b_checkout_request_schema() -> Value {
    let mut schema = b2b_quote_request_schema();
    schema["properties"]["success_url"] = json!({
        "type": "string",
        "format": "uri",
        "description": "Optional merchant URL shown after delivery."
    });
    schema
}

fn b2b_webhook_request_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["url"],
        "properties": {
            "url": { "type": "string", "format": "uri" },
            "events": {
                "type": "array",
                "items": { "type": "string", "enum": ["order.quoted", "order.awaiting_deposit", "order.processing", "order.paid", "order.underpaid", "order.overpaid", "order.expired", "order.failed", "order.refunded", "order.cancelled"] }
            }
        }
    })
}

fn b2b_quote_schema() -> Value {
    json!({
        "type": "object",
        "required": ["quote_id", "order_id", "provider", "status", "exact", "input_asset", "input_network", "output_asset", "output_network", "input_amount", "output_amount", "best_output", "captured_bps", "app_fee_bps", "recipient", "refund_address", "deposit_address", "expires_at"],
        "properties": {
            "quote_id": { "type": "string", "format": "uuid" },
            "order_id": { "type": "string", "format": "uuid" },
            "provider": { "type": "string", "example": "near-intents" },
            "status": { "type": "string" },
            "exact": { "type": "string", "enum": ["input", "output"] },
            "input_asset": { "type": "string" },
            "input_network": { "type": "string" },
            "output_asset": { "type": "string" },
            "output_network": { "type": "string" },
            "output_asset_id": { "type": "string", "description": "Exact token ID when selected in the request." },
            "input_amount": { "type": "string", "example": "1000.00" },
            "output_amount": { "type": "string", "example": "994.50" },
            "best_output": { "type": "string", "example": "995.00" },
            "captured_bps": { "type": "integer", "example": 50 },
            "app_fee_bps": { "type": "integer", "example": 50 },
            "recipient": { "type": "string" },
            "refund_address": { "type": "string" },
            "deposit_address": { "type": "string" },
            "deposit_memo": { "type": "string", "nullable": true },
            "expires_at": { "type": "string", "format": "date-time" },
            "created_at": { "type": "string", "format": "date-time" }
        }
    })
}

fn b2b_transfer_schema() -> Value {
    json!({
        "type": "object",
        "required": ["id", "merchant_id", "env", "kind", "status", "input_asset", "input_network", "output_asset", "output_network", "recipient", "events", "created_at", "updated_at"],
        "properties": {
            "id": { "type": "string", "format": "uuid" },
            "merchant_id": { "type": "string", "format": "uuid" },
            "env": { "type": "string", "enum": ["test", "live"] },
            "kind": { "type": "string", "enum": ["transfer", "checkout"] },
            "external_id": { "type": "string", "nullable": true },
            "status": { "type": "string", "enum": ["quoted", "awaiting_deposit", "processing", "paid", "underpaid", "overpaid", "expired", "failed", "cancelled", "refunded"] },
            "input_asset": { "type": "string" },
            "input_network": { "type": "string" },
            "output_asset": { "type": "string" },
            "output_network": { "type": "string" },
            "recipient": { "type": "string" },
            "refund_address": { "type": "string", "nullable": true },
            "quote": { "$ref": "#/components/schemas/B2BQuote" },
            "confirmed_platform_fee": {
                "type":"object", "description":"Fee credited for a routed pilot checkout when independently attributable.",
                "required":["asset","amount"], "properties":{"asset":{"type":"string"},"amount":{"type":"string"}}
            },
            "events": { "type": "array", "items": { "$ref": "#/components/schemas/JsonObject" } },
            "created_at": { "type": "string", "format": "date-time" },
            "updated_at": { "type": "string", "format": "date-time" }
        },
        "example": {
            "id": "3f3a4b5c-6d7e-4f80-9102-334455667788",
            "status": "awaiting_deposit",
            "input_asset": "USDT",
            "input_network": "ethereum",
            "output_asset": "USDT",
            "output_network": "tron"
        }
    })
}

fn b2b_checkout_schema() -> Value {
    json!({
        "type": "object",
        "required": ["order_id", "token", "url", "status", "quote"],
        "properties": {
            "order_id": { "type": "string", "format": "uuid" },
            "token": { "type": "string" },
            "url": { "type": "string", "format": "uri", "example": "https://pay3flow.example/pay/abc123" },
            "status": { "type": "string" },
            "success_url": { "type": "string", "nullable": true },
            "quote": { "$ref": "#/components/schemas/B2BQuote" }
        }
    })
}

fn b2b_checkout_status_schema() -> Value {
    json!({
        "type": "object",
        "required": ["order_id", "status", "quote"],
        "properties": {
            "order_id": { "type": "string", "format": "uuid" },
            "status": { "type": "string" },
            "success_url": { "type": "string", "nullable": true },
            "quote": { "$ref": "#/components/schemas/B2BQuote" }
        }
    })
}

fn b2b_webhook_endpoint_schema() -> Value {
    json!({
        "type": "object",
        "required": ["id", "url", "events", "secret", "active"],
        "properties": {
            "id": { "type": "string", "format": "uuid" },
            "url": { "type": "string", "format": "uri" },
            "events": { "type": "array", "items": { "type": "string" } },
            "secret": { "type": "string", "description": "Returned once. Verify `Pay3Flow-Signature: t=...,v1=HMAC-SHA256(\"t.body\")` with it." },
            "active": { "type": "boolean" }
        }
    })
}

fn b2b_analytics_schema() -> Value {
    json!({
        "type": "object",
        "required": ["orders", "paid_orders", "conversion", "average_ticket", "volume", "captured", "margin_bps", "failure_reasons"],
        "properties": {
            "orders": { "type": "integer", "format": "int64" },
            "paid_orders": { "type": "integer", "format": "int64" },
            "conversion": { "type": "number", "format": "double" },
            "average_ticket": { "type": "array", "items": { "$ref": "#/components/schemas/JsonObject" } },
            "volume": { "type": "array", "items": { "$ref": "#/components/schemas/JsonObject" } },
            "captured": { "type": "array", "items": { "$ref": "#/components/schemas/JsonObject" } },
            "margin_bps": { "type": "integer" },
            "failure_reasons": { "type": "array", "items": { "$ref": "#/components/schemas/JsonObject" } }
        }
    })
}

fn create_route_execution_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["anonymous_id", "route_token", "source_address", "recipient"],
        "properties": {
            "anonymous_id": { "type": "string", "format": "uuid" },
            "route_token": { "type": "string", "description": "Short-lived signed token returned on an executable route." },
            "source_address": { "type": "string" },
            "recipient": { "type": "string" },
            "refund_to": { "type": "string", "nullable": true },
            "amount": { "type": "string", "description": "Must equal the amount in the signed route descriptor." },
            "slippage_bps": { "type": "integer", "minimum": 0, "maximum": 10000, "default": 100 }
        }
    })
}

fn submit_route_execution_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["anonymous_id", "reference", "kind"],
        "properties": {
            "anonymous_id": { "type": "string", "format": "uuid" },
            "reference": { "type": "string", "description": "Wallet transaction hash or CoW order UID." },
            "kind": { "type": "string", "enum": ["transaction_hash", "order_uid"] }
        }
    })
}

fn route_execution_schema() -> Value {
    json!({
        "type": "object",
        "required": ["id", "route_id", "provider", "status", "from_asset", "to_asset", "input_amount", "source_address", "recipient", "action", "quote_expires_at", "updated_at"],
        "properties": {
            "id": { "type": "string", "format": "uuid" },
            "route_id": { "type": "string" },
            "provider": { "type": "string", "enum": ["near-intents", "cow-swap", "symbiosis"] },
            "status": { "type": "string", "enum": ["awaiting_signature", "submitted", "completed", "failed", "cancelled", "expired", "refunded", "stuck"] },
            "from_asset": { "type": "string" },
            "to_asset": { "type": "string" },
            "input_amount": { "type": "string" },
            "source_address": { "type": "string" },
            "recipient": { "type": "string" },
            "action": { "$ref": "#/components/schemas/JsonObject" },
            "provider_reference": { "type": "string", "nullable": true },
            "submitted_reference": { "type": "string", "nullable": true },
            "provider_status": { "$ref": "#/components/schemas/JsonObject" },
            "quote_expires_at": { "type": "string", "format": "date-time" },
            "updated_at": { "type": "string", "format": "date-time" }
        }
    })
}

type Operation = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    bool,
    bool,
);

const OPERATIONS: &[Operation] = &[
    ("/api/hex/config", "get", "HEX market configuration", "Fixed GNK/USDT token identities, precision and execution availability.", "HEX", false, false),
    ("/api/hex/snapshot", "get", "HEX order book", "Mainnet GNK/USDT bids, asks, protocol fees and observation time. Cached for two seconds.", "HEX", false, false),
    ("/api/hex/account", "get", "HEX account balances and orders", "Public chain balances, claimable balances and owned resting orders. Integer quantities and large timestamps are strings.", "HEX", false, false),
    ("/api/hex/history", "get", "HEX confirmed history", "Indexed events for the GNK/USDT pair, optionally filtered by Omni account. Upstream outages return 503.", "HEX", false, false),
    ("/api/hex/quote", "post", "Simulate a HEX order", "Read-only contract simulation. Amount is an atomic input-token string (USDT for buy, GNK for sell); limit price is the scaled contract price. Never signs or publishes an order.", "HEX", true, false),
    (
        "/health",
        "get",
        "Health check",
        "Returns `ok` when the API is reachable.",
        "System",
        false,
        false,
    ),
    (
        "/metrics",
        "get",
        "Metrics",
        "Return backend Prometheus metrics.",
        "System",
        false,
        false,
    ),
    (
        "/api/auth/register",
        "post",
        "Register",
        "Create an account with an email and one-time code.",
        "Authentication",
        true,
        false,
    ),
    (
        "/api/anonymous/register",
        "post",
        "Register anonymous browser",
        "Store a random pseudonymous browser ID for usage metrics. No contact, device, or network identity is collected.",
        "System",
        true,
        false,
    ),
    (
        "/api/auth/login",
        "post",
        "Log in",
        "Exchange an email and one-time code for a bearer token.",
        "Authentication",
        true,
        false,
    ),
    (
        "/api/auth/me",
        "get",
        "Current user",
        "Return the authenticated user.",
        "Authentication",
        false,
        true,
    ),
    (
        "/api/referrals/me",
        "get",
        "Referral network",
        "Return the caller's invite code, network counts, per-currency balances, and recent direct-referral commissions.",
        "Referrals",
        false,
        true,
    ),
    (
        "/api/auth/oauth/{provider}",
        "post",
        "OAuth login",
        "Authenticate through a configured OAuth provider.",
        "Authentication",
        true,
        false,
    ),
    (
        "/api/payments",
        "post",
        "Create payment",
        "Create and route a payment.",
        "Payments",
        true,
        true,
    ),
    (
        "/api/payments",
        "get",
        "List payments",
        "List the authenticated user's payments.",
        "Payments",
        false,
        true,
    ),
    (
        "/api/payments/{id}",
        "get",
        "Get payment",
        "Return one payment owned by the authenticated user.",
        "Payments",
        false,
        true,
    ),
    (
        "/api/providers/{provider}/webhooks",
        "post",
        "Provider webhook",
        "Record an asynchronous provider event.",
        "Payments",
        true,
        false,
    ),
    (
        "/api/exchange/orders",
        "post",
        "Create exchange order",
        "Create an idempotent exchange order.",
        "Exchange",
        true,
        true,
    ),
    (
        "/api/exchange/orders",
        "get",
        "List exchange orders",
        "List exchange orders for the authenticated user.",
        "Exchange",
        false,
        true,
    ),
    (
        "/api/exchange/corridors",
        "get",
        "List corridors",
        "List enabled exchange corridors and the active terms version.",
        "Exchange",
        false,
        false,
    ),
    (
        "/api/exchange/orders/{id}",
        "get",
        "Get exchange order",
        "Return one exchange order owned by the authenticated user.",
        "Exchange",
        false,
        true,
    ),
    (
        "/api/exchange/orders/{id}/quotes",
        "get",
        "List order quotes",
        "List quotes collected for an exchange order.",
        "Exchange",
        false,
        true,
    ),
    (
        "/api/exchange/orders/{id}/live",
        "get",
        "Live routes",
        "Open a WebSocket stream of live routes for an exchange order.",
        "Exchange",
        false,
        true,
    ),
    (
        "/api/exchange/orders/{id}/discover",
        "post",
        "Discover solvers",
        "Ask the marketplace for solver candidates.",
        "Exchange",
        false,
        true,
    ),
    (
        "/api/exchange/orders/{id}/auction",
        "post",
        "Run auction",
        "Run quote selection for an exchange order.",
        "Exchange",
        false,
        true,
    ),
    (
        "/api/exchange/orders/{id}/confirm",
        "post",
        "Confirm exchange order",
        "Confirm the selected quote and prepare settlement.",
        "Exchange",
        true,
        true,
    ),
    (
        "/api/exchange/orders/{id}/funding/confirm",
        "post",
        "Confirm funding",
        "Confirm the funding terms for an exchange order.",
        "Exchange",
        true,
        true,
    ),
    (
        "/api/exchange/orders/{id}/manual-review",
        "get",
        "Get manual review",
        "Return the manual-review state for an exchange order.",
        "Exchange",
        false,
        true,
    ),
    (
        "/api/exchange/orders/{id}/settlement",
        "get",
        "Get settlement",
        "Return settlement details for an exchange order.",
        "Exchange",
        false,
        true,
    ),
    (
        "/api/exchange/orders/{id}/ledger",
        "get",
        "Get ledger",
        "Return ledger operations for an exchange order.",
        "Exchange",
        false,
        true,
    ),
    (
        "/api/exchange/orders/{id}/proofs",
        "get",
        "List proofs",
        "List submitted proofs for an exchange order.",
        "Exchange",
        false,
        true,
    ),
    (
        "/api/exchange/orders/{id}/proof",
        "post",
        "Submit proof",
        "Submit a settlement proof for an exchange order.",
        "Exchange",
        true,
        true,
    ),
    (
        "/api/exchange/orders/{id}/cancel",
        "post",
        "Cancel exchange order",
        "Cancel an exchange order owned by the authenticated user.",
        "Exchange",
        false,
        true,
    ),
    (
        "/api/debug/exchange/orders/{id}/audit",
        "get",
        "Get audit events",
        "Return audit events for an exchange order.",
        "Debug",
        false,
        true,
    ),
    (
        "/api/solver/orders/open",
        "get",
        "Open solver orders",
        "List open orders available to solvers.",
        "Solver",
        false,
        false,
    ),
    (
        "/api/solver/orders/{id}/quotes",
        "post",
        "Submit solver quote",
        "Submit a quote for an open exchange order.",
        "Solver",
        true,
        false,
    ),
    (
        "/api/exchange-pairs",
        "get",
        "List exchange pairs",
        "List enabled bank and asset exchange pairs.",
        "Catalogs",
        false,
        false,
    ),
    (
        "/api/banks",
        "get",
        "List banks",
        "List enabled payment methods and banks.",
        "Catalogs",
        false,
        false,
    ),
    (
        "/api/networks",
        "get",
        "List networks",
        "List supported crypto networks.",
        "Catalogs",
        false,
        false,
    ),
    (
        "/api/crypto-tokens",
        "get",
        "List crypto token addresses",
        "List cached token symbols with decimals and contract addresses per canonical network id. A null contract address marks the network's native coin. Clients use this to read wallet balances of the exact asset; empty until the first catalog refresh.",
        "Catalogs",
        false,
        false,
    ),
    (
        "/api/reference-rates",
        "get",
        "Get informational fiat reference rates",
        "Rates per one source currency unit. Local sources cover AMD, RUB, USD, BYN, UAH and KZT. RUB/AMD returns separate CBR and Rate.am benchmarks; other crosses use USD. Partial failures are explicit. Rates do not price executable quotes.",
        "Catalogs",
        false,
        false,
    ),
    (
        "/api/market-prices",
        "get",
        "List cached crypto prices in USD",
        "Return the server's latest crypto price coefficients. The server refreshes them at startup and once per hour.",
        "Catalogs",
        false,
        false,
    ),
    (
        "/api/market-values",
        "post",
        "Calculate crypto market values in USD",
        "Return indicative USD market values for up to four supported crypto amounts using server-cached prices. Unknown or unavailable assets have null values.",
        "Catalogs",
        true,
        false,
    ),
    (
        "/api/reviews/providers/{slug}",
        "get",
        "Provider customer reviews",
        "Return cached written reviews from the provider's configured public review sources.",
        "Catalogs",
        false,
        false,
    ),
    (
        "/api/reviews/profile",
        "get",
        "Advertiser customer reviews",
        "Return written reviews for a supported public advertiser profile. The url query parameter identifies the profile.",
        "Catalogs",
        false,
        false,
    ),
    (
        "/api/providers/{slug}/statistics",
        "get",
        "Provider statistics",
        "Return final displayed rankings, daily buckets and popular currency directions for completed user searches. period accepts 7d, 30d (default), or 90d; calendar days use UTC. Top-10 is counted once per participating venue per search. Website opens are not completed exchanges.",
        "Catalogs",
        false,
        false,
    ),
    (
        "/api/providers",
        "get",
        "List providers",
        "List configured provider definitions.",
        "Catalogs",
        false,
        false,
    ),
    (
        "/api/otc/p2p/assets",
        "get",
        "List candidate OTC stablecoin routes",
        "For funded orders, list USDT and USDC candidates on Ethereum, Solana and NEAR. destination_asset_ids lists compatible representations of the same token. min_stablecoin_amount and effective_minimum reflect the operator minimum. The legacy swap_minimums map is empty for vault orders. The live quote checks route limits during funding. custody.contract identifies the direct NEAR contract and custody.swap_contract identifies the exact-fill contract. custody.readiness describes reader configuration.",
        "Catalogs",
        false,
        false,
    ),
    (
        "/api/otc/offers/funding",
        "post",
        "Prepare a background order",
        "Return one 1Click deposit address for the NEAR Intents escrow or one temporary EverWallet. Send the exact gross amount including the fee at terms.fee_policy.rate and separate quoted infrastructure costs, or the EVER amount plus reserve. target_id selects a mirror. Final deposits match or enter the book. Loss of a selected target triggers a refund. terms.vault_contract identifies the NEP-141 escrow. Buyers must supply the sending wallet in offer.usdt_address before obtaining a QR. 1Click returns incomplete stablecoin deposits there subject to network fees and minimums. An independent bid reserves the highest quoted delivery cost. The swap contract checks signed 1Click routes before OTC delivers EVER. OTC checks final EVER and external delivery receipts. Register destination_key when the payout address will be supplied later. Unpaid orders require no NEAR transaction. New instructions pause at the emergency gas threshold. After seller delivery the escrow reserves earned fees for automatic Intents refills of both contracts and pays the excess to Pay3Flow.",
        "OTC",
        true,
        true,
    ),
    (
        "/api/otc/offers/funding/{id}",
        "get",
        "Check an order deposit",
        "The funding owner can read deposit, settlement and refund status. For a verified guest deposit the account linked to its sending wallet can also read this order.",
        "OTC",
        false,
        true,
    ),
    (
        "/api/otc/offers/funding/{id}/address",
        "post",
        "Set a missing order address",
        "Bind a missing payout address once. Specify stablecoin senders at creation. Sign a payout address with the pre-registered browser key. Repeating the same address is safe. The address goes to FlowAML and does not prove wallet ownership.",
        "OTC",
        true,
        true,
    ),
    (
        "/api/otc/p2p/attempts/{id}/reference",
        "post",
        "Track a wallet transfer",
        "Submit the transaction reference for an order deposit or trade leg. Retrying the reference does not send funds.",
        "OTC",
        true,
        true,
    ),
    (
        "/api/otc/p2p/attempts/{id}/solana-expiry",
        "post",
        "Check whether an interrupted Solana transaction expired",
        "The attempt payer can check a signed transaction against two finalized Solana RPCs. This check does not submit a reference or change the attempt.",
        "OTC",
        true,
        true,
    ),
    (
        "/api/otc/p2p/attempts/{id}/solana-broadcast",
        "post",
        "Reserve a signed Solana transaction for wallet broadcast",
        "Only the attempt payer may reserve a signature. A different signature is accepted only when two finalized readers confirm the previous transaction expired.",
        "OTC",
        true,
        true,
    ),
    (
        "/api/otc/offers/{id}/cancel",
        "post",
        "Cancel an open order",
        "The owner or the account linked to a verified guest deposit sender can cancel that open order once. Refunds always go to the original payer.",
        "OTC",
        true,
        true,
    ),
    (
        "/api/otc/offers",
        "get",
        "List open OTC offers",
        "Each offer includes the owner's Everscale and stablecoin wallet scores. Missing stablecoin_network means Ethereum.",
        "OTC",
        false,
        false,
    ),
    (
        "/api/otc/offers/mine",
        "get",
        "List the current account's offers",
        "Lists open and historical offers owned by this account, including individual guest orders recovered by the verified deposit sender on the same network. Payout addresses confer no access.",
        "OTC",
        false,
        true,
    ),
    (
        "/api/otc/offers",
        "post",
        "Publish an OTC offer",
        "Only available in advertisement mode. Background orders require /offers/funding. A retry with the same Idempotency-Key and terms returns the saved offer with its original creation and expiration times and current state.",
        "OTC",
        true,
        true,
    ),
    (
        "/api/otc/offers/{id}/accept",
        "post",
        "Accept an OTC offer",
        "Reserve a legacy unfunded offer and create a deal. Funded offers can only match through /offers/funding. A Buy offer requires a verified EVER wallet to send EVER. An explicit stablecoin_address is sufficient to receive stablecoin; non-Ethereum destinations also require stablecoin_asset_id. With no Ethereum receiving address, the taker's verified Ethereum address is the fallback. A Sell offer uses the offer's stablecoin receiving terms and accepts taker_ever as an EVER receiving address. The taker needs a verified Ethereum wallet when the booked payment source is EVM. For a non-EVM source, terms.usdt_payer may be null before transfer preparation. Cross-network temporary-wallet payments require a dry exact-output quote for the booked recipient and amount before the offer is reserved. The payer covers any quoted route cost in fee_policy.gross_units.",
        "OTC",
        true,
        true,
    ),
    (
        "/api/otc/p2p/trades",
        "get",
        "List OTC deals",
        "Return the authenticated participant's deals with transfer and settlement progress.",
        "OTC",
        true,
        false,
    ),
    (
        "/api/otc/p2p/trades/{id}",
        "get",
        "Get an OTC deal",
        "Return the participant's deal, including the current settlement stage when available.",
        "OTC",
        true,
        false,
    ),
    (
        "/api/otc/p2p/trades/{id}/prepare",
        "post",
        "Prepare an OTC deal transfer",
        "Prepare the requested deal leg. A retry with the same Idempotency-Key returns the saved instructions and the attempt's current state. Send source_address from the connected NEAR, Solana, or TON wallet when preparing a Sell deal's direct payment for the first time. The deal binds that payer address and verifies the subsequent on-chain transfer against it. Requires an OTC bearer token and Idempotency-Key.",
        "OTC",
        true,
        true,
    ),
    (
        "/api/otc/trades/{id}/escrow/prepare",
        "post",
        "Prepare an OTC escrow transaction",
        "After both traders consent, prepare deployment before the vault has an expiry. Funding and settlement require an observed deployment. Timeout refunds require the on-chain deadline to have passed. Reuse the same Idempotency-Key to recover a saved call without preparing another transaction.",
        "OTC",
        true,
        true,
    ),
    (
        "/api/otc/config",
        "get",
        "Get OTC configuration",
        "Return public OTC capabilities. wallet_proof_chains lists configured networks where wallet ownership proofs are supported; wallet_custody_chains lists supported receiving networks.",
        "OTC",
        false,
        false,
    ),
    (
        "/api/otc/avatar",
        "post",
        "Save OTC avatar",
        "Store the browser-rendered SVG identicon for every wallet attached to the OTC session. Requires the OTC bearer token. The image is size-limited, validated as self-contained SVG, and then returned with public offers, deals and the session so counterparties see the same avatar.",
        "OTC",
        true,
        true,
    ),
    (
        "/api/otc/balances",
        "get",
        "Read verified OTC wallet balances",
        "Returns balances with state ok, unverified or unavailable. EVM reads use the verified Ethereum wallet. Solana, TON and TRON require their own verified wallet. An unverified wallet triggers no balance RPC and has a null amount.",
        "OTC",
        false,
        true,
    ),
    (
        "/api/otc/wallet/challenge",
        "post",
        "Create an OTC wallet ownership challenge",
        "Issue an origin-bound one-use challenge for a wallet attached to the authenticated OTC account. Choose a network from wallet_proof_chains in /api/otc/config, including Solana.",
        "OTC",
        true,
        true,
    ),
    (
        "/api/otc/wallet/proof",
        "post",
        "Prove an OTC wallet",
        "Verify the signature for the challenge and attach its exact canonical network/address to the authenticated OTC account. The wallet and its avatar are recorded atomically for every advertised proof network, including Solana.",
        "OTC",
        true,
        true,
    ),
    (
        "/api/otc/session/challenge",
        "post",
        "Request an OTC wallet sign-in challenge",
        "Choose a network from wallet_login_chains. This one-use challenge expires in five minutes.",
        "OTC",
        true,
        false,
    ),
    (
        "/api/otc/session/proof",
        "post",
        "Sign in to OTC with one wallet",
        "A valid proof restores the account linked to this network and address or creates one for a new wallet. Use /wallet/proof within that session to link additional wallets.",
        "OTC",
        true,
        false,
    ),
    (
        "/api/otc/session/guest",
        "post",
        "Create a guest order session",
        "Returns a private bearer token for managing background orders without a login wallet. Cannot verify wallets or change custody preferences.",
        "OTC",
        false,
        false,
    ),
    (
        "/api/otc/session/revoke",
        "post",
        "Sign out of OTC",
        "Revoke the current bearer token, including a guest token. Existing orders and verified wallet bindings are retained.",
        "OTC",
        false,
        true,
    ),
    (
        "/api/otc/session",
        "get",
        "Read the OTC session",
        "Each verified wallet includes its advisory aml_score. The login proof returns this same session.",
        "OTC",
        false,
        true,
    ),
    (
        "/api/otc/wallet/qr",
        "post",
        "Suggest a public payout address from a phone",
        "Start returns separate reader and writer keys for five minutes. Send accepts one address on the original network. Read returns null until submitted. This does not set the payout address or prove ownership.",
        "OTC",
        true,
        false,
    ),
    (
        "/api/otc/wallet/aml",
        "post",
        "Request or read a wallet assessment",
        "May be used before login. Queues the first check for a canonical network and address. Poll while aml_score is 0. This neither proves ownership nor changes trading eligibility.",
        "OTC",
        true,
        false,
    ),
    (
        "/api/otc/wallet/custody",
        "get",
        "Read wallet custody preference",
        "Return the preference for a network/address that has been proven and attached to the authenticated OTC account. An unconfigured preference returns custodial=false. Requires the OTC bearer token.",
        "OTC",
        false,
        true,
    ),
    (
        "/api/otc/wallet/custody",
        "put",
        "Set wallet custody preference",
        "Update the preference only for a network/address that has been proven and attached to the authenticated OTC account. Requires the OTC bearer token; client-supplied ownership is not accepted as proof.",
        "OTC",
        true,
        true,
    ),
    (
        "/api/p2p/search",
        "get",
        "Search P2P offers",
        "Search public offers for a payment route. Use amount for fiat input, asset_amount for crypto input and network to filter known transfer networks. For a network or input amount, selected exchangers missing from the filtered snapshot are queried directly. BestChange and Papa Change rebuild amount-specific quotes from the sending amount. Papa Change accepts listed directions without isEnabled and excludes disabled or depleted directions. RUB bank filters also match Papa Change bank codes for Sberbank, T-Bank, Ozon Bank and Raiffeisenbank. HTX and Rapira provide USDT/RUB P2P ads in both directions. HTX links open the corresponding market, with source_url_is_exact=false. Malformed P2P ads are skipped. A nonempty list with no parseable ads reports a source error.",
        "Routing",
        false,
        false,
    ),
    (
        "/api/p2p/futures",
        "get",
        "Search perpetual spreads",
        "Compare public USDT-settled perpetual best bid/ask quotes across configured venues. Gross spread estimates exclude fees, funding, slippage and margin requirements.",
        "Routing",
        false,
        false,
    ),
    (
        "/api/p2p/routes",
        "get",
        "List routes",
        "Return payment routes by descending output, using votes only for equal amounts. P2P routes include service counters and signed service links for registered venues, including HTX. Fiat routes may include P2P followed by Spot or Spot followed by P2P on the same venue. Single-leg fiat/crypto searches check the requested network, balances and limits before selecting offers. A malformed P2P ad does not exclude other valid ads from the same venue. routes_found counts candidates before the requested limit. Relay quotes require RELAY_API_KEY and are indicative only.",
        "Routing",
        false,
        false,
    ),
    (
        "/api/p2p/discovery", "get", "Discover exchange and arbitrage routes",
        "Bounded live search with ANY currencies, catalog method ids, USD comparison values, exact settlement closure for arbitrage, coverage and a 15-minute continuation cursor. source_amount is a decimal string used separately in each starting currency. Missing costs keep profit unconfirmed.",
        "Routing", false, false,
    ),
    (
        "/ws/p2p/discovery", "get", "Stream route discovery",
        "Send one discovery query as JSON. Receives routes_updated and search_finished events containing a response envelope, or search_failed with an error. Closing the socket cancels discovery.",
        "Routing", false, false,
    ),
    (
        "/api/p2p/route-activity",
        "get",
        "Route search activity",
        "Return completed user-initiated search counts for a currency direction over the selected period. Automatic route refreshes are excluded. Counts begin with this metric's corrected release.",
        "Routing",
        false,
        false,
    ),
    (
        "/api/p2p/route-executions",
        "post",
        "Prepare wallet execution",
        "Validate a signed route descriptor and create a fresh provider action for the supplied source and recipient addresses. No private key or signature is sent to Pay3Flow.",
        "Routing",
        true,
        false,
    ),
    (
        "/api/p2p/route-executions/{id}",
        "get",
        "Get wallet execution",
        "Return persisted state and poll the provider when the operation has been submitted.",
        "Routing",
        false,
        false,
    ),
    (
        "/api/p2p/route-executions/{id}/submissions",
        "post",
        "Record wallet submission",
        "Record the public transaction hash or CoW order UID after the user confirms it in their wallet.",
        "Routing",
        true,
        false,
    ),
    (
        "/api/service-executions/open",
        "post",
        "Open service execution",
        "Open a service execution for a selected route.",
        "Routing",
        true,
        false,
    ),
    (
        "/api/route-instructions/open",
        "post",
        "Open route instructions",
        "Record an anonymous instruction open using signed service links from one route.",
        "Routing",
        true,
        false,
    ),
    (
        "/api/services/{id}/vote",
        "put",
        "Vote on service",
        "Record a vote for a service execution.",
        "Routing",
        true,
        false,
    ),
    (
        "/api/routes/{route_id}/vote",
        "put",
        "Vote on route",
        "Record a vote for a route.",
        "Routing",
        true,
        false,
    ),
    (
        "/api/debug/quote",
        "post",
        "Debug quote",
        "Compute a quote through the HTTP debug surface.",
        "Routing",
        true,
        false,
    ),
    (
        "/routing/fallback",
        "post",
        "Fallback routing",
        "Resolve a fallback routing request.",
        "Routing",
        true,
        false,
    ),
    (
        "/api/admin/exchange-pairs",
        "post",
        "Create exchange pair",
        "Create or update an exchange pair. Requires the admin bearer token.",
        "Administration",
        true,
        true,
    ),
    (
        "/api/admin/exchange-pairs/{id}",
        "post",
        "Update exchange pair",
        "Update an exchange pair. Requires the admin bearer token.",
        "Administration",
        true,
        true,
    ),
    (
        "/api/admin/exchange/controls",
        "get",
        "Get exchange controls",
        "Read exchange controls. Requires the admin bearer token.",
        "Administration",
        false,
        true,
    ),
    (
        "/api/admin/exchange/controls",
        "post",
        "Update exchange controls",
        "Update exchange controls. Requires the admin bearer token.",
        "Administration",
        true,
        true,
    ),
    (
        "/api/admin/exchange/corridors/{id}",
        "post",
        "Toggle corridor",
        "Enable or disable an exchange corridor. Requires the admin bearer token.",
        "Administration",
        true,
        true,
    ),
    (
        "/api/admin/exchange/solvers/{id}",
        "post",
        "Set solver status",
        "Change a solver status. Requires the admin bearer token.",
        "Administration",
        true,
        true,
    ),
    (
        "/api/admin/exchange/orders/{id}/manual-review",
        "post",
        "Resolve manual review",
        "Resolve a manual review. Requires the admin bearer token.",
        "Administration",
        true,
        true,
    ),
    (
        "/api/admin/exchange/orders/{id}/dispute",
        "post",
        "Resolve dispute",
        "Resolve an exchange dispute. Requires the admin bearer token.",
        "Administration",
        true,
        true,
    ),
    (
        "/api/admin/banks",
        "post",
        "Create bank",
        "Create or update a bank. Requires the admin bearer token.",
        "Administration",
        true,
        true,
    ),
    (
        "/api/admin/banks/{name}/status",
        "post",
        "Set bank status",
        "Enable or disable a bank. Requires the admin bearer token.",
        "Administration",
        true,
        true,
    ),
    (
        "/ws",
        "get",
        "Echo WebSocket",
        "WebSocket echo endpoint.",
        "WebSockets",
        false,
        false,
    ),
    (
        "/ws/otc",
        "get",
        "Test OTC WebSocket",
        "Test OTC snapshots, charts, session orders, create and cancel commands. See docs/otc-websocket.md. No settlement or real trading.",
        "WebSockets",
        false,
        false,
    ),
    (
        "/ws/otc/chat",
        "get",
        "OTC P2P chat WebSocket",
        "Authenticated chat for the participants of one P2P deal. Authenticate with the OTC session token and deal UUID in the first JSON frame. Message bodies are AES-256-GCM encrypted at rest.",
        "WebSockets",
        false,
        false,
    ),
    (
        "/ws/rates",
        "get",
        "Live rates WebSocket",
        "WebSocket for live quote requests and responses.",
        "WebSockets",
        false,
        false,
    ),
    (
        "/ws/payments",
        "get",
        "Payment events WebSocket",
        "WebSocket stream of payment status events.",
        "WebSockets",
        false,
        false,
    ),
    (
        "/ws/p2p/routes",
        "get",
        "P2P routes WebSocket",
        "Send a route query. Cumulative routes_updated snapshots include available P2P or direct exchange results while other markets are pending. A multi-route fiat window starts with a one-route preview. Replace the window on each update and use search_finished for the final ranking. routes_found counts candidates before the display limit.",
        "WebSockets",
        false,
        false,
    ),
    (
        "/.well-known/webfinger",
        "get",
        "WebFinger",
        "ActivityPub WebFinger discovery endpoint.",
        "ActivityPub",
        false,
        false,
    ),
    (
        "/actor",
        "get",
        "Actor collection",
        "Return the ActivityPub actor collection.",
        "ActivityPub",
        false,
        false,
    ),
    (
        "/actor/{handle}",
        "get",
        "Actor document",
        "Return an ActivityPub actor document by handle.",
        "ActivityPub",
        false,
        false,
    ),
    (
        "/marketplace/resources/exchange",
        "get",
        "Exchange resource",
        "Return the exchange marketplace resource.",
        "ActivityPub",
        false,
        false,
    ),
    (
        "/marketplace/proposals/exchange",
        "get",
        "Exchange proposal",
        "Return the exchange marketplace proposal.",
        "ActivityPub",
        false,
        false,
    ),
    (
        "/marketplace/interfaces/exchange",
        "get",
        "Exchange interface",
        "Return the exchange marketplace interface.",
        "ActivityPub",
        false,
        false,
    ),
    (
        "/marketplace/shapes/exchange-input",
        "get",
        "Exchange input shape",
        "Return the exchange input shape.",
        "ActivityPub",
        false,
        false,
    ),
    (
        "/marketplace/shapes/exchange-output",
        "get",
        "Exchange output shape",
        "Return the exchange output shape.",
        "ActivityPub",
        false,
        false,
    ),
    (
        "/marketplace/preview",
        "post",
        "Preview exchange",
        "Preview an exchange request.",
        "ActivityPub",
        true,
        false,
    ),
    (
        "/candidates",
        "get",
        "List candidates",
        "Return marketplace candidates.",
        "ActivityPub",
        false,
        false,
    ),
    (
        "/api/debug/task",
        "post",
        "Debug task",
        "Run a debug marketplace task.",
        "Debug",
        true,
        false,
    ),
    (
        "/inbox",
        "post",
        "Shared inbox",
        "Receive an ActivityPub activity in the shared inbox.",
        "ActivityPub",
        true,
        false,
    ),
    (
        "/inbox/{handle}",
        "post",
        "Actor inbox",
        "Receive an ActivityPub activity in a named inbox.",
        "ActivityPub",
        true,
        false,
    ),
    (
        "/api/v1/quotes",
        "post",
        "Quote a crypto transfer",
        "Lock a deposit quote for the requested transfer. The enabled B2B TRON-to-TON pilot selects the best executable direct quote in its configured merchant and environment. Other routes use NEAR Intents. Provide an exact amount on one side only. Pass `Idempotency-Key` to safely retry.",
        "B2B",
        true,
        true,
    ),
    (
        "/api/v1/transfers",
        "post",
        "Create a transfer",
        "Accept a quote and move the order to `awaiting_deposit`. The `Idempotency-Key` header is required.",
        "B2B",
        true,
        true,
    ),
    (
        "/api/v1/transfers",
        "get",
        "List transfers",
        "Return the caller's transfers, newest first. A test token with `orders:read` lists its project's test checkouts.",
        "B2B",
        false,
        true,
    ),
    (
        "/api/v1/transfers/{id}",
        "get",
        "Get a transfer",
        "Return one transfer with its quote and event timeline. A test token with `orders:read` can read only its project's test checkouts.",
        "B2B",
        false,
        true,
    ),
    (
        "/api/v1/transfers/{id}/cancel",
        "post",
        "Cancel a transfer",
        "Cancel an order that is still `quoted` or `awaiting_deposit`.",
        "B2B",
        false,
        true,
    ),
    (
        "/api/v1/payments",
        "post",
        "Create a hosted checkout",
        "Quote and accept an order in one step, returning a public `/pay/{token}` URL. Project tokens require `orders:write` and pin the order to their project and environment.",
        "B2B",
        true,
        true,
    ),
    (
        "/api/b2b/testnet", "get", "Read Tidepool testnet availability",
        "Returns availability of the signed-in dashboard test checkout.", "B2B", false, true,
    ),
    (
        "/api/b2b/projects/{project_id}/tokens/{token_id}/test-checkout", "post", "Create a Tidepool testnet payment link",
        "Use a merchant session and an active test token ID from its project. Requires orders:write and Idempotency-Key. Creates a USDC to USDT checkout between Base Sepolia and Ethereum Sepolia.", "B2B", true, true,
    ),
    (
        "/api/b2b/routes",
        "get",
        "Read payment routing availability",
        "Returns the configured environment for the signed-in pilot merchant.",
        "B2B", false, true,
    ),
    (
        "/api/b2b/routes/preview",
        "post",
        "Compare TRON to TON routes",
        "Compare indicative prices in the merchant's pilot environment. Test project tokens with `orders:write` can preview the test pilot. HTTP 202 means the price snapshot is refreshing. A route with an intermediate asset is an estimate.",
        "B2B", true, true,
    ),
    (
        "/api/b2b/routes/checkout",
        "post",
        "Create a routed payment link",
        "Locks the best available direct quote for the permitted pilot merchant. Requires an Idempotency-Key.",
        "B2B", true, true,
    ),
    (
        "/api/v1/receiving-assets",
        "get",
        "List receiving assets",
        "List exact receiving token IDs and their network and precision. Requires a project token with orders:read.",
        "B2B",
        false,
        true,
    ),
    (
        "/api/v1/receiving-assets/validate",
        "post",
        "Validate a receiving address",
        "Validate an address for the selected token and return the token metadata. Requires a project token with orders:read.",
        "B2B",
        true,
        true,
    ),
    (
        "/pay/{token}",
        "get",
        "Hosted payment page",
        "Public mobile-first page with deposit address, QR code, countdown and live status. No wallet connection or signature.",
        "B2B",
        false,
        false,
    ),
    (
        "/pay/{token}/status",
        "get",
        "Checkout status",
        "Poll the order state shown on the hosted page. `paid` means delivery to the recipient, not the payer's deposit hash.",
        "B2B",
        false,
        false,
    ),
    (
        "/pay/{token}/quote",
        "post",
        "Re-quote a checkout",
        "Replace an expired quote with a new deposit address and a fresh payment window.",
        "B2B",
        false,
        false,
    ),
    (
        "/api/b2b/webhooks",
        "post",
        "Create a webhook endpoint",
        "Register a signed merchant webhook endpoint. The signing secret is returned once; deliveries are at-least-once with exponential backoff.",
        "B2B",
        true,
        true,
    ),
    (
        "/api/b2b/orders",
        "get",
        "Dashboard orders",
        "Return the merchant's orders for the dashboard, newest first.",
        "B2B",
        false,
        true,
    ),
    (
        "/api/b2b/analytics",
        "get",
        "Dashboard analytics",
        "Volume, conversion, average ticket, captured margin and failure reasons for the merchant.",
        "B2B",
        false,
        true,
    ),
    ("/api/b2b/session/chains", "get", "List wallet sign-in networks", "List the networks this B2B instance can verify for wallet sign-in. Clients choose a compatible wallet and connector for the selected network.", "B2B", false, false),
    ("/api/b2b/session/challenge", "post", "Request a wallet sign-in challenge", "Get a five-minute, single-use sign-in challenge bound to a wallet address, network and dashboard origin.", "B2B", true, false),
    ("/api/b2b/session/proof", "post", "Sign in with a wallet", "Exchange a signed challenge for a one-hour B2B Projects session.", "B2B", true, false),
    ("/api/b2b/session", "delete", "Sign out of a wallet session", "Revoke the current B2B wallet session.", "B2B", false, true),
    ("/api/b2b/project-token-environment", "get", "Read the project token environment", "Read the instance environment and whether the merchant can issue its keys.", "B2B", false, true),
    ("/api/b2b/projects", "get", "List projects", "List active projects for the signed-in merchant.", "B2B", false, true),
    ("/api/b2b/projects", "post", "Create a project", "Create a named project for the signed-in merchant.", "B2B", true, true),
    ("/api/b2b/projects/{project_id}/tokens", "get", "List project tokens", "List metadata for this merchant's project tokens.", "B2B", false, true),
    ("/api/b2b/projects/{project_id}/tokens", "post", "Create a project token", "Create a scoped project token in the configured environment. The full secret appears only in this response.", "B2B", true, true),
    ("/api/b2b/projects/{project_id}/tokens/{token_id}", "delete", "Revoke a token", "Revoke a token in the merchant's project. Requests with the token will fail after revocation.", "B2B", false, true),
    ("/api/b2b/activity", "get", "API usage activity", "Requests, error classes, latency and per-key daily limit meters across the merchant's projects, aggregated from hourly usage buckets.", "B2B", false, true),
    ("/api/b2b/projects/{project_id}/activity", "get", "Project API usage activity", "The same usage series and limit meters scoped to one project.", "B2B", false, true),
];

fn add_operation(paths: &mut Map<String, Value>, operation: Operation) {
    let (path, method, summary, description, tag, request_body, requires_auth) = operation;
    let success_status = match (path, method) {
        ("/api/b2b/projects" | "/api/b2b/projects/{project_id}/tokens", "post") => "201",
        ("/api/b2b/projects/{project_id}/tokens/{token_id}" | "/api/b2b/session", "delete") => {
            "204"
        }
        _ => "200",
    };
    let mut operation = json!({
        "summary": summary,
        "description": description,
        "tags": [tag],
        "responses": {
            (success_status): success_response(path, method),
            "400": { "description": "Invalid request", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } } },
            "401": { "description": "Authentication required" },
            "404": { "description": "Resource not found" }
        }
    });

    if path == "/api/otc/trades/{id}/escrow/prepare" && method == "post" {
        operation["responses"]["409"] = json!({
            "description": "Escrow action unavailable, unresolved wallet call or conflicting idempotency key"
        });
    }
    if path == "/api/otc/offers/funding" && method == "post" {
        operation["responses"]["409"] = json!({"description":"Selected offer unavailable, mismatched terms or conflicting idempotency key"});
    }
    if matches!(
        path,
        "/api/otc/offers/{id}/accept" | "/api/otc/offers/funding"
    ) && method == "post"
    {
        operation["responses"]["503"] = json!({
            "description": "Payment route unavailable. The offer remains open if the dry quote is unavailable.",
            "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } }
        });
    }
    if request_body {
        operation["requestBody"] = json!({
            "required": path != "/api/otc/offers/{id}/accept",
            "content": { "application/json": { "schema": request_schema(path, method) } }
        });
    }
    if requires_auth {
        operation["security"] = if path.starts_with("/api/v1/receiving-assets") {
            json!([{ "b2bProjectToken": [] }])
        } else if matches!(
            (path, method),
            ("/api/v1/payments" | "/api/b2b/routes/preview", "post")
                | ("/api/v1/transfers" | "/api/v1/transfers/{id}", "get")
        ) {
            operation["responses"]["403"] = json!({"description": "The project token has the wrong environment or lacks the required scope"});
            operation["responses"]["429"] = json!({
                "description": "The project token is over its daily request limit. `Retry-After` and the `X-RateLimit-*` headers carry the meter; the counter resets at 00:00 UTC."
            });
            if path == "/api/b2b/routes/preview" {
                json!([{ "bearerAuth": [] }, { "b2bWalletSession": [] }, { "b2bProjectToken": [] }])
            } else {
                json!([{ "bearerAuth": [] }, { "b2bProjectToken": [] }])
            }
        } else if path.starts_with("/api/b2b/projects")
            || path == "/api/b2b/project-token-environment"
            || path == "/api/b2b/activity"
            || path == "/api/b2b/testnet"
            || path.starts_with("/api/b2b/routes")
        {
            json!([{ "bearerAuth": [] }, { "b2bWalletSession": [] }])
        } else if path == "/api/b2b/session" {
            json!([{ "b2bWalletSession": [] }])
        } else if path.starts_with("/api/admin/") {
            json!([{ "adminBearerAuth": [] }])
        } else {
            json!([{ "bearerAuth": [] }])
        };
    }
    if path == "/api/b2b/routes/preview" {
        operation["responses"]["202"] = json!({
            "description": "A quote snapshot is being refreshed",
            "content":{"application/json":{"schema":schema_ref("B2BRoutePreview")}}
        });
    }
    if path.ends_with("/test-checkout") {
        operation["responses"]["403"] =
            json!({"description":"The selected test token lacks orders:write"});
        operation["responses"]["429"] =
            json!({"description":"The selected test token reached its daily request limit"});
    }

    let parameters: Vec<Value> = path
        .split('{')
        .skip(1)
        .filter_map(|part| part.split('}').next())
        .map(|name| json!({ "name": name, "in": "path", "required": true, "schema": { "type": "string" } }))
        .collect();
    if !parameters.is_empty() {
        operation["parameters"] = json!(parameters);
    }

    let extra_parameters = extra_parameters(path, method);
    if !extra_parameters.is_empty() {
        operation["parameters"] = match operation.get("parameters").cloned() {
            Some(Value::Array(mut parameters)) => {
                parameters.extend(extra_parameters);
                Value::Array(parameters)
            }
            _ => Value::Array(extra_parameters),
        };
    }

    paths
        .entry(path.to_owned())
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .expect("OpenAPI path item must be an object")
        .insert(method.to_owned(), operation);
}

fn schema_ref(name: &str) -> Value {
    json!({ "$ref": format!("#/components/schemas/{name}") })
}

fn array_schema(name: &str) -> Value {
    json!({ "type": "array", "items": schema_ref(name) })
}

fn request_schema(path: &str, method: &str) -> Value {
    if path == "/api/otc/offers/funding/{id}/address" && method == "post" {
        return json!({"type":"object","additionalProperties":false,"required":["network","address"],"properties":{
            "network":{"type":"string","description":"everscale or the order's stablecoin network."},
            "address":{"type":"string","description":"A single raw wallet address."},
            "signature":{"type":"string","format":"byte","description":"Required for a pending payout. Base64 Ed25519 signature over four UTF-8 lines joined by LF without a final LF. In order, pay3flow/otc/v3, funding UUID, deposit leg recipient and canonical payout address (preserve Solana case, lowercase otherwise)."}
        }});
    }
    if path == "/api/otc/offers/funding" && method == "post" {
        return json!({"type":"object","required":["offer"],"properties":{
            "target_id":{"type":"string","format":"uuid","nullable":true,"description":"Match only this order, without substitution."},
            "destination_key":{"type":"string","format":"byte","description":"Base64 raw Ed25519 public key, required when the payout address is empty. Retain the private key in the originating browser."},
            "qr":{"type":"object","required":["deposit"],"additionalProperties":false,
                "description":"Order-only addresses. Buyers must set offer.usdt_address to the paying wallet for refunds. The EVER sender can be discovered on chain. A missing payout needs destination_key. Omit qr to require the existing verified wallet flow.",
                "properties":{"deposit":{"type":"boolean","description":"External deposit without WalletConnect. False means the connected wallet pays."},"ever_address":{"type":"string"}}},
            "offer":request_schema("/api/otc/offers", method)
        }});
    }
    if path == "/api/otc/p2p/attempts/{id}/reference" && method == "post" {
        return json!({"type":"object","required":["reference"],"properties":{"reference":{"type":"string"}}});
    }
    if matches!(
        path,
        "/api/otc/p2p/attempts/{id}/solana-expiry" | "/api/otc/p2p/attempts/{id}/solana-broadcast"
    ) && method == "post"
    {
        return json!({"type":"object","additionalProperties":false,"required":["reference","last_valid_block_height"],"properties":{
            "reference":{"type":"string"}, "last_valid_block_height":{"type":"integer","minimum":1}
        }});
    }
    if path == "/api/otc/offers" && method == "post" {
        return json!({"type":"object", "additionalProperties":false, "required":["ever_amount","usdt_amount","usdt_address"], "properties":{
            "direction":{"type":"string","enum":["buy","sell"],"default":"sell"},
            "stablecoin":{"type":"string","enum":["USDT","USDC"],"default":"USDT"},
            "ever_amount":{"type":"string"},
            "usdt_amount":{"type":"string"},
            "usdt_address":{"type":"string","description":"Stablecoin paying address for a Buy offer or receiving address for a Sell offer, on stablecoin_network. The web ticket uses the connected wallet and reuses the saved address for an idempotent retry."},
            "stablecoin_network":{"type":"string","default":"ethereum"},
            "payment_walletconnect":{"type":"boolean","default":false,"description":"Buy offer only. The stablecoin payer selected WalletConnect at publication and accepts its configured supplement."},
            "stablecoin_asset_id":{"type":"string","nullable":true}
        }});
    }
    if path == "/api/otc/offers/{id}/accept" && method == "post" {
        return json!({"type":"object", "additionalProperties":false, "properties":{
            "stablecoin_network":{"type":"string","default":"ethereum"},
            "stablecoin_asset_id":{"type":"string","description":"Required when accepting a Buy offer on a non-Ethereum receiving network."},
            "stablecoin_address":{"type":"string","description":"The taker's receiving address. Required when accepting a Buy offer on a non-Ethereum receiving network."},
            "payment_walletconnect":{"type":"boolean","default":false,"description":"Sell offer only. The stablecoin payer selected WalletConnect at acceptance and accepts its configured supplement."},
            "payment_source":{"type":"string","description":"Source asset for the taker of a Sell offer, written as SYMBOL@network."},
            "payment_source_asset_id":{"type":"string"},
            "taker_ever":{"type":"string","description":"EVER receiving address for the taker of a Sell offer."}
        }});
    }
    if path == "/api/otc/trades/{id}/escrow/prepare" && method == "post" {
        return json!({"type":"object","additionalProperties":false,"required":["action"],"properties":{
            "action":{"type":"string","enum":["deploy","approve","approve_reset","fund","execute","refund_expired"]},
            "proposal_id":{"type":"string","format":"uuid","nullable":true,"description":"Required for execute."}
        }});
    }
    if path == "/api/otc/p2p/trades/{id}/prepare" && method == "post" {
        return json!({"type":"object", "additionalProperties":false, "required":["kind"], "properties":{
            "kind":{"type":"string","enum":["payment","payout","fee","near-intents","near-intents-fee"]},
            "source_address":{"type":"string","description":"Connected payer address. Required for near-intents and the first direct payment from an unbound NEAR, Solana, or TON wallet."},
            "source_asset":{"type":"string"},
            "source_asset_id":{"type":"string"},
            "source_amount":{"type":"string"},
            "slippage_bps":{"type":"integer","minimum":0}
        }});
    }
    if path == "/api/v1/receiving-assets/validate" && method == "post" {
        return json!({"type":"object","additionalProperties":false,"required":["asset_id","address"],
            "properties":{"asset_id":{"type":"string"},"address":{"type":"string","maxLength":256}}});
    }
    if matches!(
        path,
        "/api/otc/wallet/challenge" | "/api/otc/session/challenge"
    ) && method == "post"
    {
        return schema_ref("OtcWalletChallengeRequest");
    }
    if matches!(path, "/api/otc/wallet/proof" | "/api/otc/session/proof") && method == "post" {
        return schema_ref("OtcWalletProofRequest");
    }
    if path == "/api/otc/wallet/qr" && method == "post" {
        return json!({"oneOf":[
            {"type":"object","additionalProperties":false,"required":["action","network"],
                "properties":{"action":{"type":"string","enum":["start"]},"network":{"type":"string"}}},
            {"type":"object","additionalProperties":false,"required":["action","writer","network","address"],
                "properties":{"action":{"type":"string","enum":["send"]},"writer":{"type":"string","format":"uuid"},"network":{"type":"string"},"address":{"type":"string"}}},
            {"type":"object","additionalProperties":false,"required":["action","reader"],
                "properties":{"action":{"type":"string","enum":["read"]},"reader":{"type":"string","format":"uuid"}}}
        ]});
    }
    if path == "/api/otc/wallet/aml" && method == "post" {
        return json!({
            "type":"object","additionalProperties":false,"required":["network","address"],
            "properties":{"network":{"type":"string","maxLength":64},"address":{"type":"string","maxLength":128}}
        });
    }
    if path == "/api/otc/wallet/custody" && method == "put" {
        return json!({"type":"object", "additionalProperties":false, "required":["network","address","custodial"], "properties":{
            "network":{"type":"string","minLength":1,"maxLength":64,"description":"Supported OTC network id; aliases are canonicalized."},
            "address":{"type":"string","minLength":1,"maxLength":256,"description":"Wallet address already proven and attached to the authenticated OTC account."},
            "custodial":{"type":"boolean","description":"Legacy temporary payout preference. Funded Intents orders pay the booked recipient directly."}
        }});
    }
    if path == "/api/otc/avatar" && method == "post" {
        return json!({"type":"object", "additionalProperties":false, "required":["avatar"], "properties":{
            "avatar":{"type":"string", "maxLength":32800, "description":"Self-contained SVG data URI. The decoded image may not exceed 24 KiB and must not contain scripts, foreign objects, embedded images, use elements, event handlers or external references.", "example":"data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciPjwvc3ZnPg=="}
        }});
    }
    if path == "/api/hex/quote" && method == "post" {
        return json!({"type":"object", "additionalProperties":false, "required":["side","order_type","amount"], "properties":{
            "side":{"type":"string","enum":["buy","sell"]},
            "order_type":{"type":"string","enum":["market","limit"]},
            "amount":{"type":"string","pattern":"^[0-9]+$","maxLength":39,"example":"1000000"},
            "price":{"type":"string","description":"Required for limit orders. Human USDT/GNK price multiplied by 10^-3, up to 24 decimal places.","example":"0.000205"}
        }});
    }
    let name = match (path, method) {
        ("/api/auth/register", "post") | ("/api/auth/login", "post") => "AuthCodeRequest",
        ("/api/anonymous/register", "post") => "AnonymousRegisterRequest",
        ("/api/market-values", "post") => "MarketValuesRequest",
        ("/api/payments", "post") => "NewPayment",
        ("/api/exchange/orders", "post") => "CreateExchangeOrder",
        ("/api/exchange/orders/{id}/confirm", "post") => "ConfirmOrderRequest",
        ("/api/exchange/orders/{id}/funding/confirm", "post") => "FundingConfirmRequest",
        ("/api/exchange/orders/{id}/proof", "post") => "SubmitProofRequest",
        ("/api/p2p/route-executions", "post") => "CreateRouteExecution",
        ("/api/p2p/route-executions/{id}/submissions", "post") => "SubmitRouteExecution",
        ("/api/v1/quotes", "post") => "B2BQuoteRequest",
        ("/api/v1/transfers", "post") => "B2BTransferRequest",
        ("/api/v1/payments" | "/api/b2b/routes/checkout", "post") => "B2BCheckoutRequest",
        ("/api/b2b/projects/{project_id}/tokens/{token_id}/test-checkout", "post") => {
            "B2BTestCheckoutRequest"
        }
        ("/api/b2b/routes/preview", "post") => "B2BQuoteRequest",
        ("/api/b2b/webhooks", "post") => "B2BWebhookRequest",
        ("/api/b2b/session/challenge", "post") => "B2BWalletChallengeRequest",
        ("/api/b2b/session/proof", "post") => "B2BWalletProof",
        ("/api/b2b/projects", "post") => "B2BProjectRequest",
        ("/api/b2b/projects/{project_id}/tokens", "post") => "B2BTokenRequest",
        _ => "JsonObject",
    };
    schema_ref(name)
}

fn response_schema(path: &str, method: &str) -> Value {
    if path == "/api/otc/p2p/attempts/{id}/solana-expiry" && method == "post" {
        return json!({"type":"object","required":["expired"],"properties":{"expired":{"type":"boolean"}}});
    }
    if path == "/api/otc/p2p/attempts/{id}/solana-broadcast" && method == "post" {
        return json!({"type":"object","required":["reserved"],"properties":{"reserved":{"type":"boolean"}}});
    }
    match (path, method) {
        ("/api/b2b/session/chains", "get") => json!({"type": "array", "items": {"type": "string"}}),
        ("/api/b2b/session/challenge", "post") => schema_ref("B2BWalletChallenge"),
        ("/api/b2b/session/proof", "post") => schema_ref("B2BWalletSession"),
        ("/api/b2b/project-token-environment", "get") => schema_ref("B2BTokenEnvironment"),
        ("/api/b2b/projects", "get") => array_schema("B2BProject"),
        ("/api/b2b/projects", "post") => schema_ref("B2BProject"),
        ("/api/b2b/projects/{project_id}/tokens", "get") => array_schema("B2BToken"),
        ("/api/b2b/projects/{project_id}/tokens", "post") => schema_ref("B2BTokenCreated"),
        ("/api/otc/offers/funding", "post")
        | ("/api/otc/offers/funding/{id}", "get")
        | ("/api/otc/offers/funding/{id}/address", "post") => schema_ref("OtcOfferFunding"),
        ("/api/otc/offers/{id}/accept", "post") => schema_ref("OtcP2pDeal"),
        ("/api/otc/p2p/trades", "get") => {
            json!({"type":"object","properties":{"deals":array_schema("OtcP2pDeal")}})
        }
        ("/api/otc/p2p/trades/{id}", "get") => {
            json!({"type":"object","properties":{"deal":schema_ref("OtcP2pDeal"),"attempts":{"type":"array","items":{"type":"object"}}}})
        }
        ("/api/otc/trades/{id}/escrow/prepare", "post") => json!({
            "type":"object","properties":{
                "id":{"type":"string","format":"uuid"},"action":{"type":"string"},
                "proposal_id":{"type":"string","format":"uuid","nullable":true},
                "actor":{"type":"string"},"instructions":{"type":"object"},
                "state":{"type":"string"},"reference":{"type":"string","nullable":true}
            }
        }),
        ("/api/otc/config", "get") => schema_ref("OtcConfig"),
        ("/api/otc/wallet/challenge" | "/api/otc/session/challenge", "post") => {
            schema_ref("OtcWalletChallenge")
        }
        ("/api/otc/wallet/proof", "post") => schema_ref("OtcWalletProof"),
        ("/api/otc/wallet/qr", "post") => json!({"oneOf":[
            {"type":"object","required":["reader","writer"],"properties":{"reader":{"type":"string","format":"uuid"},"writer":{"type":"string","format":"uuid"}}},
            {"type":"object","required":["sent"],"properties":{"sent":{"type":"boolean"}}},
            {"type":"object","required":["address"],"properties":{"address":{"type":"string","nullable":true}}}
        ]}),
        ("/api/otc/wallet/aml", "post") => json!({
            "type":"object", "required":["network","address","aml_score"],
            "properties":{"network":{"type":"string"},"address":{"type":"string"},"aml_score":schema_ref("OtcAmlScore")}
        }),
        ("/api/otc/session/revoke", "post") => json!({
            "type":"object","required":["revoked"],"properties":{"revoked":{"type":"boolean"}}
        }),
        ("/api/otc/session", "get")
        | ("/api/otc/session/guest" | "/api/otc/session/proof", "post") => json!({
            "type":"object","properties":{"guest":{"type":"boolean","default":false},"token":{"type":"string"},"actor":{"type":"string"},"expires_at":{"type":"string","format":"date-time"},
            "login_wallets":{"type":"array","description":"Permanent login identities. Only wallets with a current proof are included in wallets for transfers.","items":{"type":"object","required":["chain","address"],"properties":{"chain":{"type":"string"},"address":{"type":"string"}}}},
            "signing_wallet":{"type":["object","null"],"properties":{"chain":{"type":"string"},"address":{"type":"string"}}},
            "wallets":{"type":"array","items":{
                "type":"object","required":["chain","address","aml_score"],
                "properties":{"chain":{"type":"string"},"address":{"type":"string"},"avatar":{"type":"string"},"aml_score":schema_ref("OtcAmlScore")}
            }}}
        }),
        ("/api/otc/offers" | "/api/otc/offers/mine", "get") => json!({
            "type":"array","items":{
                "type":"object","required":["seller_ever","terms","ever_aml_score","stablecoin_aml_score"],
                "properties":{
                    "seller_ever":{"type":"string"},
                    "owner_ever":{"type":"string","description":"Offer owner's Everscale address for either side of the book."},
                    "seller_avatar":{"type":"string","description":"Owner's avatar or address identicon as a data URI."},
                    "terms":{"type":"object","properties":{
                        "stablecoin":{"type":"string","enum":["USDT","USDC"],"default":"USDT"},
                        "ever_amount":{"type":"string","description":"Decimal quantity of EVER."},
                        "usdt_amount":{"type":"string","description":"Decimal total in the selected stablecoin, including for USDC offers."},
                        "stablecoin_network":{"type":"string","default":"ethereum"},
                        "usdt_address":{"type":"string"}
                    }},
                    "ever_aml_score":schema_ref("OtcAmlScore"),"stablecoin_aml_score":schema_ref("OtcAmlScore")
                }
            }
        }),
        ("/api/otc/wallet/custody", "get" | "put") => schema_ref("OtcWalletCustodyPreference"),
        ("/api/auth/register", "post")
        | ("/api/auth/login", "post")
        | ("/api/auth/oauth/{provider}", "post") => schema_ref("AuthToken"),
        ("/api/auth/me", "get") => schema_ref("User"),
        ("/api/anonymous/register", "post") => schema_ref("AnonymousUser"),
        ("/api/market-values", "post") => schema_ref("MarketValuesResponse"),
        ("/api/market-prices", "get") => schema_ref("MarketPricesResponse"),
        ("/api/reference-rates", "get") => schema_ref("ReferenceRatesResponse"),
        ("/api/referrals/me", "get") => schema_ref("ReferralProfile"),
        ("/api/payments", "post") | ("/api/payments/{id}", "get") => schema_ref("PaymentView"),
        ("/api/payments", "get") => array_schema("PaymentView"),
        ("/api/exchange/orders", "post")
        | ("/api/exchange/orders/{id}", "get")
        | ("/api/exchange/orders/{id}/cancel", "post") => schema_ref("ExchangeOrder"),
        ("/api/exchange/orders", "get") => array_schema("ExchangeOrder"),
        ("/api/exchange/orders/{id}/confirm", "post")
        | ("/api/exchange/orders/{id}/funding/confirm", "post") => schema_ref("JsonResponse"),
        ("/api/p2p/route-executions", "post")
        | ("/api/p2p/route-executions/{id}", "get")
        | ("/api/p2p/route-executions/{id}/submissions", "post") => schema_ref("RouteExecution"),
        ("/api/v1/quotes", "post") => schema_ref("B2BQuote"),
        ("/api/v1/transfers", "post")
        | ("/api/v1/transfers/{id}", "get")
        | ("/api/v1/transfers/{id}/cancel", "post") => schema_ref("B2BTransfer"),
        ("/api/v1/transfers", "get") | ("/api/b2b/orders", "get") => array_schema("B2BTransfer"),
        (
            "/api/v1/payments"
            | "/api/b2b/routes/checkout"
            | "/api/b2b/projects/{project_id}/tokens/{token_id}/test-checkout",
            "post",
        ) => schema_ref("B2BCheckout"),
        ("/api/b2b/routes/preview", "post") => schema_ref("B2BRoutePreview"),
        ("/api/b2b/routes", "get") => json!({
            "type":"object", "required":["env"],
            "properties":{"env":{"type":"string","enum":["live","test"]}}
        }),
        ("/api/b2b/testnet", "get") => json!({
            "type":"object", "required":["available"], "properties":{"available":{"type":"boolean"}}
        }),
        ("/api/v1/receiving-assets", "get") => array_schema("B2BReceivingAsset"),
        ("/api/v1/receiving-assets/validate", "post") => schema_ref("B2BReceivingAsset"),
        ("/pay/{token}/status", "get") | ("/pay/{token}/quote", "post") => {
            schema_ref("B2BCheckoutStatus")
        }
        ("/api/b2b/webhooks", "post") => schema_ref("B2BWebhookEndpoint"),
        ("/api/b2b/analytics", "get") => schema_ref("B2BAnalytics"),
        ("/api/b2b/activity", "get") | ("/api/b2b/projects/{project_id}/activity", "get") => {
            schema_ref("B2BActivity")
        }
        ("/api/p2p/route-activity", "get") => json!({
            "type": "object",
            "required": ["source_currency", "target_currency", "hours"],
            "properties": {
                "source_currency": { "type": "string" },
                "target_currency": { "type": "string" },
                "hours": { "type": "array", "items": { "type": "object", "required": ["started_at", "count"], "properties": {
                    "started_at": { "type": "string", "format": "date-time" },
                    "count": { "type": "integer", "format": "int64", "minimum": 0 }
                } } }
            }
        }),
        _ => schema_ref("JsonResponse"),
    }
}

fn success_response(path: &str, method: &str) -> Value {
    match (path, method) {
        ("/api/b2b/session", "delete") => json!({"description": "Wallet session revoked"}),
        ("/api/b2b/projects/{project_id}/tokens/{token_id}", "delete") => {
            json!({"description": "Token revoked"})
        }
        ("/health", "get") => json!({
            "description": "The backend is reachable.",
            "content": { "text/plain": { "schema": { "type": "string", "example": "ok" } } }
        }),
        ("/metrics", "get") => json!({
            "description": "Prometheus metrics.",
            "content": { "text/plain": { "schema": { "type": "string" } } }
        }),
        ("/pay/{token}", "get") => json!({
            "description": "Self-contained HTML payment page.",
            "content": { "text/html": { "schema": { "type": "string" } } }
        }),
        ("/api/exchange/orders/{id}/live", "get")
        | ("/ws", "get")
        | ("/ws/otc", "get")
        | ("/ws/otc/chat", "get")
        | ("/ws/rates", "get")
        | ("/ws/payments", "get")
        | ("/ws/p2p/routes", "get") => json!({
            "description": "WebSocket upgrade. Connect with a WebSocket client to exchange JSON messages.",
            "headers": { "Upgrade": { "schema": { "type": "string", "example": "websocket" } } }
        }),
        _ => json!({
            "description": "Successful response",
            "content": { "application/json": { "schema": response_schema(path, method) } }
        }),
    }
}

fn extra_parameters(path: &str, method: &str) -> Vec<Value> {
    let mut parameters = Vec::new();
    if matches!(
        path,
        "/api/otc/offers"
            | "/api/otc/offers/funding"
            | "/api/otc/offers/{id}/accept"
            | "/api/otc/p2p/trades/{id}/prepare"
            | "/api/otc/trades/{id}/escrow/prepare"
    ) && method == "post"
    {
        parameters.push(json!({
            "name":"Idempotency-Key", "in":"header", "required":true,
            "schema":{"type":"string","minLength":1,"maxLength":128}
        }));
    }
    if path == "/api/otc/wallet/custody" && method == "get" {
        for name in ["network", "address"] {
            parameters.push(json!({
                "name": name,
                "in": "query",
                "required": true,
                "schema": { "type": "string" }
            }));
        }
    }
    if path == "/api/reference-rates" && method == "get" {
        for name in ["from", "to"] {
            parameters.push(json!({"name":name,"in":"query","required":true,"schema":{"type":"string","enum":["AMD","RUB","USD","BYN","UAH","KZT","GEL","EUR"]}}));
        }
        parameters.push(json!({"name":"market","in":"query","schema":{"type":"string","enum":["cash","noncash"],"default":"noncash"}}));
    }
    if matches!(path, "/api/hex/account" | "/api/hex/history") && method == "get" {
        parameters.push(json!({"name":"account","in":"query","required":path == "/api/hex/account","schema":{"type":"string","maxLength":128},"description":"Omni account identity, including the 0x prefix for EVM-derived accounts."}));
        parameters.push(json!({"name":"skip","in":"query","schema":{"type":"integer","minimum":0,"maximum":100000,"default":0}}));
        parameters.push(json!({"name":"limit","in":"query","schema":{"type":"integer","minimum":1,"maximum":100,"default":100}}));
    }
    if path == "/api/p2p/route-activity" && method == "get" {
        for name in ["source_currency", "target_currency"] {
            parameters.push(json!({
                "name": name, "in": "query", "required": true,
                "schema": { "type": "string", "minLength": 2, "maxLength": 12 }
            }));
        }
        parameters.push(json!({
            "name": "period", "in": "query", "required": false,
            "description": "Time range. Longer ranges use daily, weekly, or monthly buckets.",
            "schema": { "type": "string", "enum": ["1h", "1d", "1w", "1m", "3m", "6m", "1y", "all"], "default": "1w" }
        }));
    }
    if matches!(
        path,
        "/api/b2b/activity" | "/api/b2b/projects/{project_id}/activity"
    ) && method == "get"
    {
        parameters.push(json!({
            "name": "period", "in": "query", "required": false,
            "description": "Window of the series. `24h` is bucketed per hour, the rest per UTC day.",
            "schema": { "type": "string", "enum": ["24h", "7d", "30d", "90d", "all"], "default": "7d" }
        }));
        parameters.push(json!({
            "name": "env", "in": "query", "required": false,
            "description": "Keep one environment only. Omit to report test and live together.",
            "schema": { "type": "string", "enum": ["test", "live"] }
        }));
    }
    if path == "/api/p2p/discovery" && method == "get" {
        for name in [
            "mode",
            "source_fiat",
            "target_fiat",
            "source_amount",
            "source_network",
            "target_network",
            "source_payment_method",
            "target_payment_method",
            "intermediary_assets",
            "sources",
            "methods",
            "exchange_mode",
            "cursor",
        ] {
            parameters.push(json!({ "name": name, "in": "query", "required": name == "source_amount", "schema": {"type":"string"} }));
        }
        for name in ["allow_cross_venue", "merchant_only"] {
            parameters.push(
                json!({"name":name,"in":"query","required":false,"schema":{"type":"boolean"}}),
            );
        }
        for name in [
            "max_actions",
            "min_orders",
            "max_price_deviation_bps",
            "limit",
        ] {
            parameters.push(
                json!({"name":name,"in":"query","required":false,"schema":{"type":"integer"}}),
            );
        }
        parameters.push(json!({"name":"min_completion_rate","in":"query","required":false,"schema":{"type":"number"}}));
    }
    if path == "/api/p2p/routes" && method == "get" {
        parameters.push(json!({
            "name": "methods", "in": "query", "required": false,
            "description": "Comma-separated market categories: p2p, exchanger, swap, spot. Takes precedence over exchange_mode.",
            "schema": { "type": "string" }
        }));
        parameters.push(json!({
            "name": "count_activity", "in": "query", "required": false,
            "description": "Set true for a user-initiated search; false for automatic route refresh.",
            "schema": { "type": "boolean", "default": false }
        }));
    }
    if path == "/api/reviews/profile" && method == "get" {
        parameters.push(json!({
            "name": "url", "in": "query", "required": true,
            "description": "Supported public advertiser profile URL.",
            "schema": { "type": "string", "format": "uri" }
        }));
    }
    if path == "/api/exchange/orders" && method == "get" {
        parameters.push(json!({
            "name": "limit",
            "in": "query",
            "description": "Maximum number of orders to return (1–100).",
            "required": false,
            "schema": { "type": "integer", "minimum": 1, "maximum": 100, "default": 20 }
        }));
    }
    if path == "/api/exchange/orders/{id}/live" && method == "get" {
        parameters.push(json!({
            "name": "access_token",
            "in": "query",
            "description": "Optional JWT for WebSocket clients that cannot send an Authorization header.",
            "required": false,
            "schema": { "type": "string" }
        }));
    }
    if path == "/api/payments" && method == "post"
        || path == "/api/exchange/orders" && method == "post"
        || path == "/api/p2p/route-executions" && method == "post"
    {
        parameters.push(json!({
            "name": "Idempotency-Key",
            "in": "header",
            "description": "Stable key used to safely retry a create request.",
            "required": path == "/api/p2p/route-executions",
            "schema": { "type": "string", "example": "payment-2026-09-26-001" }
        }));
    }
    if path == "/api/v1/quotes" && method == "post"
        || path == "/api/v1/payments" && method == "post"
    {
        parameters.push(json!({
            "name": "Idempotency-Key",
            "in": "header",
            "description": "Optional stable key. The same key with the same body returns the original quote or checkout; a different body conflicts.",
            "required": false,
            "schema": { "type": "string", "example": "quote-2026-11-11-001" }
        }));
    }
    if (matches!(path, "/api/v1/transfers" | "/api/b2b/routes/checkout")
        || path.ends_with("/test-checkout"))
        && method == "post"
    {
        parameters.push(json!({
            "name": "Idempotency-Key",
            "in": "header",
            "description": "Required stable key for accepting the quote.",
            "required": true,
            "schema": { "type": "string", "example": "transfer-2026-11-11-001" }
        }));
    }
    if matches!(path, "/api/v1/transfers" | "/api/b2b/orders") && method == "get" {
        parameters.push(json!({
            "name": "limit",
            "in": "query",
            "description": "Maximum number of orders to return (1–100).",
            "required": false,
            "schema": { "type": "integer", "minimum": 1, "maximum": 100, "default": 20 }
        }));
    }
    if path == "/api/p2p/route-executions/{id}" && method == "get" {
        parameters.push(json!({
            "name": "anonymous_id",
            "in": "query",
            "description": "Pseudonymous owner ID used when the execution was created.",
            "required": true,
            "schema": { "type": "string", "format": "uuid" }
        }));
    }
    parameters
}

#[cfg(test)]
mod tests {
    use super::api_document;

    #[test]
    fn documents_auth_and_real_request_schemas() {
        let document = api_document(true);
        let login = &document["paths"]["/api/auth/login"]["post"];
        assert_eq!(
            login["requestBody"]["content"]["application/json"]["schema"]["$ref"],
            "#/components/schemas/AuthCodeRequest"
        );
        assert_eq!(
            login["responses"]["200"]["content"]["application/json"]["schema"]["$ref"],
            "#/components/schemas/AuthToken"
        );
        assert!(login["description"]
            .as_str()
            .is_some_and(|value| !value.is_empty()));
        assert!(document["components"]["schemas"]["NewPayment"].is_object());
    }

    #[test]
    fn documents_advisory_aml_scores() {
        let document = api_document(true);
        let paths = &document["paths"];
        let qr = &paths["/api/otc/wallet/qr"]["post"];
        assert!(qr.get("security").is_none());
        assert_eq!(
            qr["requestBody"]["content"]["application/json"]["schema"]["oneOf"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
        assert_eq!(
            qr["responses"]["200"]["content"]["application/json"]["schema"]["oneOf"][2]
                ["properties"]["address"]["nullable"],
            true
        );
        let lookup = &paths["/api/otc/wallet/aml"]["post"];
        assert!(lookup.get("security").is_none());
        assert_eq!(
            lookup["responses"]["200"]["content"]["application/json"]["schema"]["properties"]
                ["aml_score"]["$ref"],
            "#/components/schemas/OtcAmlScore"
        );
        for path in ["/api/otc/offers", "/api/otc/offers/mine"] {
            let offer = &paths[path]["get"]["responses"]["200"]["content"]["application/json"]
                ["schema"]["items"]["properties"];
            for field in ["ever_aml_score", "stablecoin_aml_score"] {
                assert_eq!(offer[field]["$ref"], "#/components/schemas/OtcAmlScore");
            }
        }
    }

    #[test]
    fn documents_otc_wallet_custody_contract() {
        let document = api_document(true);
        let challenge = &document["paths"]["/api/otc/wallet/challenge"]["post"];
        let proof = &document["paths"]["/api/otc/wallet/proof"]["post"];
        for (path, linked) in [("challenge", challenge), ("proof", proof)] {
            let login = &document["paths"][format!("/api/otc/session/{path}")]["post"];
            assert!(login["security"].is_null());
            assert_eq!(login["requestBody"], linked["requestBody"]);
        }
        let path = &document["paths"]["/api/otc/wallet/custody"];
        let get = &path["get"];
        let put = &path["put"];
        assert!(challenge["security"][0]["bearerAuth"].is_array());
        assert_eq!(
            challenge["requestBody"]["content"]["application/json"]["schema"]["$ref"],
            "#/components/schemas/OtcWalletChallengeRequest"
        );
        assert_eq!(
            proof["responses"]["200"]["content"]["application/json"]["schema"]["$ref"],
            "#/components/schemas/OtcWalletProof"
        );
        assert!(get["security"][0]["bearerAuth"].is_array());
        assert!(put["security"][0]["bearerAuth"].is_array());
        assert_eq!(get["parameters"].as_array().unwrap().len(), 2);
        assert_eq!(
            get["responses"]["200"]["content"]["application/json"]["schema"]["$ref"],
            "#/components/schemas/OtcWalletCustodyPreference"
        );
        assert_eq!(
            put["requestBody"]["content"]["application/json"]["schema"]["required"],
            serde_json::json!(["network", "address", "custodial"])
        );
        assert_eq!(
            put["responses"]["200"]["content"]["application/json"]["schema"]["$ref"],
            "#/components/schemas/OtcWalletCustodyPreference"
        );
        assert_eq!(
            document["paths"]["/api/otc/config"]["get"]["responses"]["200"]["content"]
                ["application/json"]["schema"]["$ref"],
            "#/components/schemas/OtcConfig"
        );
        assert_eq!(
            document["components"]["schemas"]["OtcConfig"]["properties"]["wallet_proof_chains"]
                ["type"],
            "array"
        );
        assert_eq!(
            document["components"]["schemas"]["OtcConfig"]["properties"]["wallet_custody_chains"]
                ["type"],
            "array"
        );
    }

    #[test]
    fn documents_otc_settlement_progress() {
        let doc = api_document(false);
        for path in ["/api/otc/p2p/trades", "/api/otc/p2p/trades/{id}"] {
            let response = &doc["paths"][path]["get"]["responses"]["200"];
            assert!(response
                .to_string()
                .contains("#/components/schemas/OtcP2pDeal"));
        }
        let accepted = &doc["paths"]["/api/otc/offers/{id}/accept"]["post"]["responses"]["200"];
        assert_eq!(
            accepted["content"]["application/json"]["schema"]["$ref"],
            "#/components/schemas/OtcP2pDeal"
        );
        let fees =
            &doc["components"]["schemas"]["OtcP2pDeal"]["properties"]["fee_policy"]["properties"];
        assert_eq!(fees["route_cost_units"]["type"], "string");
        let phases =
            &doc["components"]["schemas"]["OtcP2pDeal"]["properties"]["settlement_phase"]["enum"];
        assert!(phases
            .as_array()
            .unwrap()
            .iter()
            .any(|phase| phase == "intents_processing"));
    }

    #[test]
    fn documents_background_offer_handoff() {
        let doc = api_document(false);
        let post = &doc["paths"]["/api/otc/offers/funding"]["post"];
        let props = &post["requestBody"]["content"]["application/json"]["schema"]["properties"];
        assert_eq!(props["target_id"]["format"], "uuid");
        assert_eq!(props["destination_key"]["format"], "byte");
        assert!(props["offer"]["properties"]["ever_amount"].is_object());
        assert!(post["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "Idempotency-Key" && p["required"] == true));
        let get = &doc["paths"]["/api/otc/offers/funding/{id}"]["get"];
        assert_eq!(props["qr"]["properties"]["deposit"]["type"], "boolean");
        let address = &doc["paths"]["/api/otc/offers/funding/{id}/address"]["post"];
        assert_eq!(
            address["requestBody"]["content"]["application/json"]["schema"]["properties"]
                ["signature"]["format"],
            "byte"
        );
        assert!(doc["paths"]["/api/otc/session/guest"]["post"]["security"].is_null());
        assert!(get["requestBody"].is_null());
        for op in [post, get, address] {
            assert!(op["security"].is_array());
            assert_eq!(
                op["responses"]["200"]["content"]["application/json"]["schema"]["$ref"],
                "#/components/schemas/OtcOfferFunding"
            );
        }
    }

    #[test]
    fn documents_escrow_deployment() {
        let doc = api_document(false);
        let prepare = &doc["paths"]["/api/otc/trades/{id}/escrow/prepare"]["post"];
        let body = &prepare["requestBody"]["content"]["application/json"]["schema"];
        assert!(body["properties"]["action"]["enum"]
            .as_array()
            .unwrap()
            .iter()
            .any(|action| action == "deploy"));
        assert!(prepare["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| { p["name"] == "Idempotency-Key" && p["required"] == true }));
        assert!(prepare["responses"]["409"].is_object());
    }

    #[test]
    fn documents_reference_rates() {
        let document = api_document(true);
        let operation = &document["paths"]["/api/reference-rates"]["get"];
        assert_eq!(
            operation["responses"]["200"]["content"]["application/json"]["schema"]["$ref"],
            "#/components/schemas/ReferenceRatesResponse"
        );
        assert_eq!(operation["parameters"].as_array().unwrap().len(), 3);
        assert!(operation.get("security").is_none());
        assert!(
            document["components"]["schemas"]["ReferenceRate"]["properties"]["sources"].is_object()
        );
    }

    #[test]
    fn uses_admin_security_for_admin_operations() {
        let document = api_document(true);
        let operation = &document["paths"]["/api/admin/exchange/controls"]["post"];
        assert!(operation["security"][0]["adminBearerAuth"].is_array());
    }

    #[test]
    fn documents_referral_registration_and_profile() {
        let document = api_document(true);
        assert!(
            document["components"]["schemas"]["AuthCodeRequest"]["properties"]["referral_code"]
                .is_object()
        );
        assert_eq!(
            document["paths"]["/api/referrals/me"]["get"]["responses"]["200"]["content"]
                ["application/json"]["schema"]["$ref"],
            "#/components/schemas/ReferralProfile"
        );
    }

    #[test]
    fn documents_b2b_quotes_transfers_and_checkout() {
        let document = api_document(true);
        let quote = &document["paths"]["/api/v1/quotes"]["post"];
        assert_eq!(
            quote["requestBody"]["content"]["application/json"]["schema"]["$ref"],
            "#/components/schemas/B2BQuoteRequest"
        );
        assert!(quote["security"][0]["bearerAuth"].is_array());
        assert_eq!(
            quote["responses"]["200"]["content"]["application/json"]["schema"]["$ref"],
            "#/components/schemas/B2BQuote"
        );
        let transfer = &document["paths"]["/api/v1/transfers"]["post"];
        let parameters = transfer["parameters"].as_array().unwrap();
        assert!(parameters.iter().any(|parameter| {
            parameter["name"] == "Idempotency-Key" && parameter["required"] == true
        }));
        assert_eq!(
            document["paths"]["/pay/{token}"]["get"]["responses"]["200"]["content"]["text/html"]
                ["schema"]["type"],
            "string"
        );
        assert_eq!(
            document["paths"]["/api/b2b/analytics"]["get"]["responses"]["200"]["content"]
                ["application/json"]["schema"]["$ref"],
            "#/components/schemas/B2BAnalytics"
        );
        assert!(
            document["components"]["schemas"]["B2BCheckoutRequest"]["properties"]["success_url"]
                .is_object()
        );
    }
}

#[cfg(test)]
mod launch_document_tests {
    use super::*;
    #[test]
    fn release_gate_hides_disabled_business_endpoints() {
        let disabled = api_document(false);
        assert!(disabled["paths"]
            .as_object()
            .unwrap()
            .keys()
            .all(|path| !pay3flow_runtime::http::is_b2b_path(path)));
        assert!(disabled["paths"].get("/api/banks").is_some());
        assert!(api_document(true)["paths"].get("/api/v1/quotes").is_some());
    }
}
