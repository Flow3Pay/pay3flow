use super::*;
use candid::CandidType;
use ic_cdk::management_canister as ic;
use std::cell::{OnceCell, RefCell};

thread_local! {
    static CONFIG: OnceCell<Config> = const { OnceCell::new() };
    static PUBLIC: OnceCell<[u8;32]> = const { OnceCell::new() };
    static REGISTRY: RefCell<Registry> = RefCell::default();
}

#[ic_cdk::init]
fn init(config: String) {
    let config: Config = serde_json::from_str(&config).expect("invalid verifier config");
    assert_ne!(config.direct, config.swap);
    assert_eq!(hex::decode(&config.access_sha256).unwrap().len(), 32);
    for chain in ["near", "everscale", "ethereum", "solana"] {
        let endpoints = &config.rpcs[chain];
        assert_ne!(endpoints[0], endpoints[1]);
        assert!(endpoints.iter().all(|s| s.starts_with("https://")));
    }
    CONFIG.with(|c| assert!(c.set(config).is_ok()));
}

fn key_id() -> ic::SchnorrKeyId {
    ic::SchnorrKeyId {
        algorithm: ic::SchnorrAlgorithm::Ed25519,
        name: "key_1".into(),
    }
}

#[ic_cdk::update]
async fn activate() -> String {
    if let Some(account) = PUBLIC.with(|p| p.get().map(hex::encode)) {
        return account;
    }
    let args = ic::SchnorrPublicKeyArgs {
        canister_id: None,
        derivation_path: vec![],
        key_id: key_id(),
    };
    let key: [u8; 32] = ic::schnorr_public_key(&args)
        .await
        .unwrap()
        .public_key
        .try_into()
        .unwrap();
    PUBLIC.with(|p| hex::encode(p.get_or_init(|| key)))
}

#[ic_cdk::query]
fn transform(args: ic::TransformArgs) -> ic::HttpRequestResult {
    // Discard nondeterministic headers and extraneous RPC metadata.
    let mut response = args.response;
    response.headers.clear();
    if let Ok(mut body) = serde_json::from_slice::<Value>(&response.body) {
        if let Some(map) = body.as_object_mut() {
            map.remove("extensions");
            map.remove("timeEstimate");
            map.remove("updatedAt");
        }
        let result = &body["result"];
        if let Some(number) = result.get("number") {
            body = json!({"result":{"number":number,"timestamp":result["timestamp"],"hash":result["hash"]}});
        } else if let Some(header) = result.get("header") {
            body = json!({"result":{"header":{"timestamp":header["timestamp"]}}});
        }
        response.body = body.to_string().into_bytes();
    }
    response
}

struct Consensus;
impl evidence::Reader for Consensus {
    async fn read(&self, url: &str, body: Option<Value>) -> Result<Value> {
        let args = ic::HttpRequestArgs {
            url: url.into(),
            method: if body.is_some() {
                ic::HttpMethod::POST
            } else {
                ic::HttpMethod::GET
            },
            body: body.map(|v| v.to_string().into_bytes()),
            headers: vec![ic::HttpHeader {
                name: "Content-Type".into(),
                value: "application/json".into(),
            }],
            max_response_bytes: Some(256 * 1024),
            transform: Some(ic::transform_context_from_query("transform".into(), vec![])),
        };
        let response = ic::http_request(&args)
            .await
            .map_err(|_| "no outcall consensus")?;
        check(response.status == candid::Nat::from(200u16))?;
        serde_json::from_slice(&response.body).map_err(|_| "invalid RPC response")
    }
}

async fn process(cfg: &Config, request: Value) -> Result<Value> {
    let public = PUBLIC.with(|p| p.get().copied()).ok_or("not activated")?;
    check(request["verifier"] == hex::encode(public))?;
    let op = field(&request, "op")?;
    let id = field(&request, "id")?;
    if op == "register" {
        let r: Registration = serde_json::from_value(request["registration"].clone())
            .map_err(|_| "invalid registration")?;
        check(r.id == id)?;
        REGISTRY.with_borrow_mut(|db| db.register(cfg, r, ic_cdk::api::time() / 1_000_000_000))?;
        return Ok(json!({"ok":true}));
    }
    if op == "bind" {
        REGISTRY.with_borrow_mut(|db| {
            db.bind(id, field(&request, "payee")?, field(&request, "signature")?)
        })?;
        return Ok(json!({"ok":true}));
    }

    let nonce = request["nonce"].as_u64().ok_or("missing nonce")?;
    let block = decode(field(&request, "block")?)?;
    let terms = &request["terms"];
    let pair = REGISTRY.with_borrow(|db| db.pair(id, terms))?;
    let vault = &pair.bid.vault;
    if op != "lock" {
        REGISTRY.with_borrow(|db| check(db.locks.get(id) == Some(terms)))?;
    }
    // Every method, receiver, amount and argument is selected or checked
    // here. No message or transaction supplied by a caller can be signed.
    let args = match op {
        "lock" | "route" => {
            let locking = op == "lock";
            let refund = if locking {
                pair.seller.is_none()
            } else {
                request["refund"].as_bool().ok_or("missing direction")?
            };
            check(
                pair.seller
                    .as_ref()
                    .is_none_or(|(s, _)| (s.network != pair.bid.network) == (vault == &cfg.swap)),
            )?;
            if locking {
                evidence::deposits(cfg, &Consensus, &pair, terms).await?;
            }
            let withdrawal = evidence::Withdrawal::new(terms, vault, refund)?;
            let route = withdrawal
                .route(
                    &Consensus,
                    &request["account"],
                    ic_cdk::api::time() / 1_000_000_000,
                )
                .await?;
            check(locking || !route.is_null())?;
            REGISTRY.with_borrow_mut(|db| -> Result<()> {
                let account = route["account"].as_str();
                let owner = (id.to_owned(), refund);
                if let Some(key) = account {
                    check(db.routes.get(key).is_none_or(|v| v == &owner))?;
                }
                if locking {
                    db.commit(id, terms)?;
                }
                if let Some(key) = account {
                    db.routes.insert(key.into(), owner);
                }
                Ok(())
            })?;
            if locking {
                json!({"id":id,"terms":terms,"route":route})
            } else {
                json!({"id":id,"route":route,"refund":refund})
            }
        }
        "release" => {
            let receipt = field(&request, "receipt")?;
            let paid_at = evidence::payout(cfg, &Consensus, terms, receipt).await?;
            json!({"id":id,"receipt":receipt,"paid_at":paid_at})
        }
        "delivered" => {
            let refund = request["refund"]
                .as_bool()
                .ok_or("missing delivery direction")?;
            let account = field(&request, "account")?;
            REGISTRY.with_borrow(|db| {
                check(db.routes.get(account) == Some(&(id.to_owned(), refund)))
            })?;
            let receipt = evidence::Withdrawal::new(terms, vault, refund)?
                .delivery(cfg, &Consensus, account)
                .await?;
            json!({"id":id,"account":account,"receipt":receipt})
        }
        "progress" | "cancel_unfilled" => json!({"id":id}),
        _ => return Err("invalid method"),
    };
    let mut tx = transaction(public, nonce, block, vault, op, &args)?;
    let hash = Sha256::digest(&tx);
    let args = ic::SignWithSchnorrArgs {
        message: hash.to_vec(),
        derivation_path: vec![],
        key_id: key_id(),
        aux: None,
    };
    let signature = ic::sign_with_schnorr(&args)
        .await
        .map_err(|_| "threshold signing unavailable")?
        .signature;
    check(signature.len() == 64)?;
    tx.push(0); // Ed25519 signature variant
    tx.extend(signature);
    Ok(json!({"ok":true,"transaction":STANDARD.encode(tx)}))
}

#[derive(CandidType, Deserialize)]
struct Request {
    method: String,
    body: Vec<u8>,
    headers: Vec<(String, String)>,
}
#[derive(CandidType)]
struct Response {
    status_code: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    upgrade: Option<bool>,
}

#[ic_cdk::query]
fn http_request(_: Request) -> Response {
    Response {
        status_code: 200,
        headers: vec![],
        body: vec![],
        upgrade: Some(true),
    }
}

#[ic_cdk::update]
async fn http_request_update(request: Request) -> Response {
    let cfg = CONFIG.with(|c| c.get().unwrap().clone());
    let authorized = request.headers.iter().any(|(name, value)| {
        name.eq_ignore_ascii_case("authorization")
            && value.strip_prefix("Bearer ").is_some_and(|token| {
                hex::encode(Sha256::digest(token.as_bytes())) == cfg.access_sha256
            })
    });
    let result = if authorized && request.method == "POST" && request.body.len() <= 8192 {
        match serde_json::from_slice(&request.body) {
            Ok(data) => process(&cfg, data).await,
            Err(_) => Err("invalid request"),
        }
    } else {
        Err("unauthorized request")
    };
    Response {
        status_code: if result.is_ok() { 200 } else { 422 },
        headers: vec![("content-type".into(), "application/json".into())],
        body: result
            .unwrap_or_else(|error| json!({"error":error}))
            .to_string()
            .into_bytes(),
        upgrade: None,
    }
}
