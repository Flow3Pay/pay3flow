#[cfg(test)]
use pay3flow_runtime::core;
use pay3flow_runtime::{db, market_prices, route_engine, route_execution};
pub mod otc;
#[derive(Clone)]
pub struct OtcState {
    pub otc: otc::Service,
    pub market_prices: market_prices::MarketPriceService,
}
