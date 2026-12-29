use crate::core::{error::AppError, state::AppState};
use axum::{extract::State, Json};
pub use pay3flow_runtime::market_prices::*;
use serde::Deserialize;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarketValuesRequest {
    items: Vec<MarketValueInput>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MarketValueInput {
    asset: String,
    amount: String,
}

pub async fn market_prices(State(state): State<AppState>) -> Json<MarketPricesResponse> {
    let mut response = state.market_prices.list().await;
    response.fiat = state.reference_rates.usd_rates().await;
    Json(response)
}

pub async fn market_values(
    State(state): State<AppState>,
    Json(request): Json<MarketValuesRequest>,
) -> Result<Json<MarketValuesResponse>, AppError> {
    if request.items.is_empty() || request.items.len() > 4 {
        return Err(AppError::BadRequest("Expected 1–4 asset amounts".into()));
    }
    let mut items = Vec::with_capacity(request.items.len());
    for item in request.items {
        let asset = item.asset.trim().to_ascii_uppercase();
        if !(2..=12).contains(&asset.len())
            || !asset.bytes().all(|byte| byte.is_ascii_alphanumeric())
        {
            return Err(AppError::BadRequest("Invalid asset".into()));
        }
        let amount = item.amount.trim();
        if amount.len() > 40
            || !amount
                .bytes()
                .all(|byte| byte.is_ascii_digit() || byte == b'.')
        {
            return Err(AppError::BadRequest("Invalid amount".into()));
        }
        let quantity = amount
            .parse::<f64>()
            .map_err(|_| AppError::BadRequest("Invalid amount".into()))?;
        if !quantity.is_finite() || !(0.0..=1e15).contains(&quantity) {
            return Err(AppError::BadRequest("Invalid amount".into()));
        }
        items.push((asset, amount.to_owned(), quantity));
    }
    Ok(Json(state.market_prices.value(items).await))
}
