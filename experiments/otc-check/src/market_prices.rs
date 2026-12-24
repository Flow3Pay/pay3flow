use serde::Serialize;
pub(crate) const MAX_SOURCE_CANDLES: u32 = 10_100;
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct ExchangeCandle {
    pub t: i64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
}
