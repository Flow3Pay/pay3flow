#![allow(unused)]
mod otc;
mod db;
mod route_execution;
mod route_engine;
pub mod near_intents;
mod compiled_provider_code { pub use crate::near_intents; }
mod market_prices;
mod core {
    pub mod jwt;
    pub mod crypto;
    pub mod hex;
    pub mod state {
        #[derive(Clone)] pub struct AppState { pub otc:crate::otc::Service,pub pool:crate::db::DbPool,pub market_prices:Prices }
        #[derive(Clone)] pub struct Prices;
        impl Prices {
            pub async fn spot_history(&self,_:&str,_:&str,_:u32)->(Vec<serde_json::Value>,bool) {unimplemented!()}
            pub async fn exchange_candles(&self,_:&str,_:&str,_:u32)->(Vec<crate::market_prices::ExchangeCandle>,bool){unimplemented!()}
        }
    }
}
mod tg {pub mod bot {
    #[derive(Clone)] pub struct BotNotifier;
    impl BotNotifier {pub async fn notify_new_otc_offer(&self,_:uuid::Uuid,_:&str,_:&str,_:&str,_:&str,_:&str)->anyhow::Result<()> {unimplemented!()}}
}}
