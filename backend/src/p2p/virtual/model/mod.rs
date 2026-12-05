pub(in crate::p2p) mod provider;

use crate::p2p::routes::MarketSelection;
use crate::p2p::{P2pOffer, P2pOfferMarket, P2pRoute, P2pSearchResponse, SourceStatus};

#[derive(Debug, Clone)]
pub(in crate::p2p) struct NormalizedRouteQuery {
    pub(in crate::p2p) source_currency: String,
    pub(in crate::p2p) target_currency: String,
    pub(in crate::p2p) source_amount: f64,
    pub(in crate::p2p) source_network: Option<String>,
    pub(in crate::p2p) target_network: Option<String>,
    pub(in crate::p2p) assets: Vec<String>,
    pub(in crate::p2p) assets_explicit: bool,
    pub(in crate::p2p) source_payment_method: Option<String>,
    pub(in crate::p2p) target_payment_method: Option<String>,
    pub(in crate::p2p) source_payment_fee_bps: Option<u32>,
    pub(in crate::p2p) target_payment_fee_bps: Option<u32>,
    pub(in crate::p2p) merchant_only: bool,
    pub(in crate::p2p) min_orders: Option<u64>,
    pub(in crate::p2p) min_completion_rate: Option<f64>,
    pub(in crate::p2p) allow_cross_venue: bool,
    pub(in crate::p2p) max_actions: Option<usize>,
    pub(in crate::p2p) max_price_deviation_bps: u32,
    pub(in crate::p2p) limit: usize,
    pub(in crate::p2p) sources: Option<String>,
    pub(in crate::p2p) methods: MarketSelection,
}

impl NormalizedRouteQuery {
    pub(in crate::p2p) fn is_crypto_cycle(&self) -> bool {
        self.source_currency == self.target_currency
            && self.source_network.is_some()
            && self.source_network == self.target_network
    }

    pub(in crate::p2p) fn includes_p2p(&self) -> bool {
        self.methods.p2p
    }

    pub(in crate::p2p) fn includes_exchangers(&self) -> bool {
        self.methods.exchanger
    }

    pub(in crate::p2p) fn includes_swap(&self) -> bool {
        self.methods.swap
    }

    pub(in crate::p2p) fn includes_spot(&self) -> bool {
        self.methods.spot
    }

    /// P2P ads and exchange-office offers share the offer pipeline. Either one
    /// keeps that pipeline running; both together leave the market unfiltered.
    pub(in crate::p2p) fn includes_offers(&self) -> bool {
        self.methods.p2p || self.methods.exchanger
    }

    pub(in crate::p2p) fn offer_market(&self) -> Option<P2pOfferMarket> {
        match (self.methods.p2p, self.methods.exchanger) {
            (true, true) => None,
            (false, true) => Some(P2pOfferMarket::DirectExchange),
            _ => Some(P2pOfferMarket::P2p),
        }
    }

    pub(in crate::p2p) fn accepts_offer(&self, offer: &P2pOffer) -> bool {
        let market_matches = match offer.market {
            P2pOfferMarket::P2p => self.includes_p2p(),
            P2pOfferMarket::DirectExchange => self.includes_exchangers(),
        };
        market_matches
            && self.sources.as_deref().is_none_or(|sources| {
                sources
                    .split(',')
                    .any(|source| offer.source.eq_ignore_ascii_case(source))
            })
    }
}

/// A validated unit of route-search work produced independently by one
/// pipeline routine and consumed by the incremental aggregator.
pub(in crate::p2p) enum RouteBatch {
    FiatAsset {
        asset: String,
        entry: Box<P2pSearchResponse>,
        exit: Box<P2pSearchResponse>,
    },
    FiatToCrypto {
        asset: String,
        response: Box<P2pSearchResponse>,
    },
    CryptoToFiat {
        asset: String,
        response: Box<P2pSearchResponse>,
    },
    Routes {
        routes: Vec<P2pRoute>,
        exhaustive: bool,
    },
    ProviderResult {
        status: SourceStatus,
        routes: Vec<P2pRoute>,
        exhaustive: bool,
    },
}
