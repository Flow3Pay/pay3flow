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

#[derive(Clone)]
pub struct B2bState {
    pub pool: DbPool,
    pub jwt: Jwt,
    // Merchant login uses the same wallet proof verifier as user login.
    pub otc: crate::otc::Service,
    pub b2b: crate::b2b::Service,
}
