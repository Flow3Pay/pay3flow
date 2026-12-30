//! In-memory sponsor boundary for the PostgreSQL order and worker tests.
use super::{Arc, Service, Uuid};
use axum::{extract::State, routing::post, Json, Router};
use serde_json::{json, Value};
use std::{collections::HashMap, sync::Mutex};

pub(super) fn enable(service: &mut Service) {
    let cfg = Arc::make_mut(&mut service.cfg);
    cfg.intents_vault = Some("escrow.near".into());
    cfg.intents_sponsor = Some(format!("{}/vault", cfg.relay_origin));
    cfg.fee_recipients.insert("near".into(), "fees.near".into());
}

type Orders = Arc<Mutex<HashMap<String, Value>>>;

pub(super) fn routes() -> Router {
    Router::new()
        .route("/vault", post(command))
        .with_state(Orders::default())
}

async fn command(State(orders): State<Orders>, Json(mut body): Json<Value>) -> Json<Value> {
    let mut orders = orders.lock().unwrap();
    let action = body["action"].as_str().unwrap().to_owned();
    let id = if action == "open" {
        let id = body["ever_wallet"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| format!("0x00000000{}", Uuid::new_v4().simple()));
        let units = |key: &str| body[key].as_str().unwrap().parse::<u128>().unwrap();
        let gross = if body["buy"] == true {
            (units("net") * 103).div_ceil(100) + units("supplement")
        } else {
            units("ever") + 50_000_000
        };
        body["token"] = json!(crate::otc::config::USDT);
        body["gross"] = json!(gross.to_string());
        orders.insert(id.clone(), json!({"phase":"Open","terms":body}));
        id
    } else {
        let id = body["id"].as_str().unwrap();
        let order = orders.get_mut(id).unwrap();
        match action.as_str() {
            "credit" => {
                order["terms"]["payer"] = body["payer"].clone();
                order["terms"]["payee"] = body["payee"].clone();
                order["phase"] = json!("Funded");
            }
            "pair" => {
                order["mirror"] = body["seller"].clone();
                order["phase"] = json!("Matched");
            }
            "settle" => {
                order["withdrawal"] = json!("withdraw.near");
                order["phase"] = match (body["refund"] == true, order["phase"].as_str().unwrap()) {
                    (true, "Funded") => json!("RefundSent"),
                    (true, "RefundSent") => json!("Refunded"),
                    (false, "Matched") if body["reference"].is_string() => json!("Sent"),
                    (false, "Sent") => json!("Settled"),
                    _ => panic!("out of order or repeated settlement"),
                };
            }
            _ => unreachable!(),
        }
        id.into()
    };
    Json(json!({"id":id,"order":orders[&id],"contract":"escrow.near","fee_recipient":"fees.near"}))
}
