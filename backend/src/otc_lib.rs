//! Wallet and OTC application services, shared with the HTTP entry points.
use pay3flow_backend::{core, db, market_prices, route_engine, route_execution};
pub mod otc;
pub mod tg;

use crate::{core::jwt::Jwt, db::DbPool, market_prices::MarketPriceService};
#[derive(Clone)]
pub struct OtcState {
    pub otc: crate::otc::Service,
    pub market_prices: MarketPriceService,
}

#[derive(Clone)]
pub struct UsersState {
    pub pool: DbPool,
    pub jwt: Jwt,
    pub otc: crate::otc::Service,
    pub telegram: Option<crate::tg::bot::BotNotifier>,
}
