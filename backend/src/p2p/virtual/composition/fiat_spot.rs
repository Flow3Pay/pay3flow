use super::*;
use crate::p2p::P2pSide;

impl ConversionQuote {
    pub(in crate::p2p) fn after_spot_fee(&self, input: f64) -> f64 {
        input * self.rate * (1.0 - SPOT_FEE_RATE)
    }
}

/// A P2P buy followed by Spot, or Spot followed by a P2P sale on the same exchange.
pub(in crate::p2p) fn compose_fiat_spot_routes(
    query: &NormalizedRouteQuery,
    venue: &str,
    intermediary: &str,
    side: P2pSide,
    offers: &[P2pOffer],
    conversion: &ConversionQuote,
) -> Vec<P2pRoute> {
    if !conversion.rate.is_finite() || conversion.rate <= 0.0 {
        return Vec::new();
    }
    let buying = side == P2pSide::BuyCrypto;
    let (fiat, method) = if buying {
        (&query.source_currency, &query.source_payment_method)
    } else {
        (&query.target_currency, &query.target_payment_method)
    };
    offers
        .iter()
        .filter(|offer| {
            query.accepts_offer(offer)
                && offer.source.eq_ignore_ascii_case(venue)
                && offer.asset.eq_ignore_ascii_case(intermediary)
                && offer.fiat.eq_ignore_ascii_case(fiat)
                && offer.side == side && offer.market == P2pOfferMarket::P2p
        })
        .filter_map(|offer| {
            let price = positive_number(&offer.price)?;
            let (acquired, output) = if buying {
                let acquired = query.source_amount / price;
                (acquired, conversion.after_spot_fee(acquired))
            } else {
                let acquired = conversion.after_spot_fee(query.source_amount);
                (acquired, acquired * price)
            };
            let fiat_amount = if buying { query.source_amount } else { output };
            if !output.is_finite() || output <= 0.0 || !covers_target(offer, fiat_amount)
                || positive_number(&offer.available_asset)? < acquired {
                return None;
            }
            let payment_methods_verified = method.as_deref().is_none_or(|method| {
                offer.payment_method_match(method) == PaymentMethodMatch::Exact
            });
            let qualified = |symbol: &str, network: Option<&str>| network.map_or_else(
                || symbol.to_string(), |network| format!("{symbol}@{network}"),
            );
            let mut warnings = vec![
                if buying {
                    "Buy the intermediate asset using the selected P2P listing, then trade it on the same venue's Spot market."
                } else {
                    "Trade on Spot first, then sell the filled quantity using the selected P2P listing on the same venue."
                }.into(),
                "Spot estimate includes a 0.1% estimated trading fee; final fees, fills and deposit or withdrawal network availability must be checked on the venue.".into(),
            ];
            if !payment_methods_verified {
                warnings.push("The selected payment method was not confirmed by the P2P listing; check it before placing an order.".into());
            }
            Some(P2pRoute {
                route_id: String::new(),
                rank: 0,
                asset: intermediary.into(),
                entry_network: if buying { offer.network.clone() } else { query.source_network.clone() },
                source_network: query.source_network.clone(),
                target_network: query.target_network.clone(),
                source_fiat: query.source_currency.clone(),
                source_amount: fixed(query.source_amount, 8),
                acquired_asset_amount: fixed(acquired, 12),
                provider_input_amount: Some(fixed(acquired, 12)),
                target_fiat: query.target_currency.clone(),
                target_amount: fixed(output, if buying { 12 } else { 2 }),
                effective_rate: fixed(output / query.source_amount, 12),
                same_venue: true,
                requires_asset_transfer: false,
                transfer_fee_included: false,
                route_kind: if buying { "fiat_to_crypto" } else { "crypto_to_fiat" }.into(),
                profitability: None,
                cycle_legs: Vec::new(),
                profitability_decimals: None,
                bridge_currency: None,
                market_path: Some(CryptoMarketPath {
                    venue: venue.into(),
                    source_pair: conversion.pair.clone(),
                    target_pair: conversion.pair.clone(),
                    source_rate: fixed(conversion.rate, 12),
                    target_rate: "1".into(),
                    intermediary_amount: fixed(if buying { output } else { acquired }, 12),
                }),
                route_provider: None,
                route_provider_url: None,
                provider_quote_id: None,
                route_path: vec![
                    qualified(&query.source_currency, query.source_network.as_deref()),
                    intermediary.into(),
                    qualified(&query.target_currency, query.target_network.as_deref()),
                ],
                route_fees: Vec::new(),
                quote_expires_at: None,
                execution: None,
                executions: Vec::new(),
                payment_methods_verified,
                entry_offer: buying.then(|| offer.clone()),
                exit_offer: (!buying).then(|| offer.clone()),
                warnings,
                services: Vec::new(),
                reputation: None,
                feedback: None,
                service_links: Vec::new(),
            })
        })
        .collect()
}
