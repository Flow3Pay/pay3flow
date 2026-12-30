mod declarative;
pub mod discovery;
mod futures;
mod latency;
mod models;
mod routes;
mod service;
mod spot;
mod r#virtual;

pub use crate::compiled_provider_code::id_pay::IdPayRouteProvider;
pub use futures::{FuturesOpportunity, FuturesSearchQuery, FuturesSearchResponse};
pub use models::{
    Advertiser, FiatRouteQuote, P2pOffer, P2pSearchQuery, P2pSearchResponse, P2pSide, SourceStatus,
};

pub(crate) use declarative::DeclarativeP2pSource;
pub(crate) use models::P2pOfferMarket;
pub use routes::{
    CryptoCycleLeg, CryptoMarketPath, ExchangeMode, MarketSelection, P2pRoute, P2pRouteSearchQuery,
    P2pRouteSearchResponse, RouteAssetStatus, RouteCostKind, RouteExecutionDescriptor, RouteFee,
    RouteProfitability,
};
pub use service::normalize_sources;
pub(crate) use service::P2pSource;
pub use service::{P2pSearchService, PublicFiatRouteProvider};
