use anyhow::Result;
use futures::stream::{FuturesUnordered, StreamExt};
use tokio::sync::mpsc;

use crate::p2p::routes::{
    compose_fiat_spot_routes, conversion_quote, intermediary_asset_priority, matching_offers,
    reject_price_outliers, NormalizedRouteQuery, MAX_PROVIDER_ASSETS,
};
use crate::p2p::{P2pOfferMarket, P2pSearchService, P2pSide};

use super::super::model::RouteBatch;
use super::super::streaming::send_batch;

/// Streams same-venue P2P and Spot combinations in either direction as each market finishes discovery.
pub(super) async fn produce_fiat_spot_routes(
    service: &P2pSearchService,
    query: &NormalizedRouteQuery,
    side: P2pSide,
    batches: mpsc::Sender<RouteBatch>,
) -> Result<()> {
    let (fiat, crypto) = match side {
        P2pSide::BuyCrypto => (&query.source_currency, &query.target_currency),
        P2pSide::SellCrypto => (&query.target_currency, &query.source_currency),
    };
    let (updates, mut markets) = mpsc::channel(8);
    let market_search = service.stream_market_tickers(query.sources.as_deref(), updates);
    tokio::pin!(market_search);
    let mut market_search_done = false;
    let mut market_channel_open = true;
    let mut entries = FuturesUnordered::new();

    while !market_search_done || market_channel_open || !entries.is_empty() {
        tokio::select! {
            () = &mut market_search, if !market_search_done => market_search_done = true,
            market = markets.recv(), if market_channel_open => {
                let (venue, tickers) = match market {
                    Some((venue, Ok(tickers))) => (venue, tickers),
                    Some((_, Err(_))) => continue,
                    None => {
                        market_channel_open = false;
                        continue;
                    }
                };
                let mut assets = query.assets.iter()
                    .filter(|asset| !asset.eq_ignore_ascii_case(crypto))
                    .filter_map(|asset| {
                        let quote = match side {
                            P2pSide::BuyCrypto => conversion_quote(&tickers, asset, crypto),
                            P2pSide::SellCrypto => conversion_quote(&tickers, crypto, asset),
                        }?;
                        Some((asset, quote))
                    }).collect::<Vec<_>>();
                assets.sort_by_key(|(asset, _)| intermediary_asset_priority(asset, crypto));
                assets.dedup_by_key(|(asset, _)| *asset);
                for (asset, conversion) in assets.into_iter().take(MAX_PROVIDER_ASSETS) {
                    let venue = venue.clone();
                    entries.push(async move {
                        let mut leg = super::leg_query_for(query, fiat, asset, side);
                        // Filter sell ads by the post-fee quantity before the venue's offer limit.
                        if side == P2pSide::SellCrypto {
                            leg.asset_amount = Some(conversion.after_spot_fee(query.source_amount));
                        }
                        leg.sources = Some(venue.clone());
                        let response = service.search_market(leg, Some(P2pOfferMarket::P2p)).await.ok()?;
                        let offers = reject_price_outliers(
                            matching_offers(&response.offers, query), query.max_price_deviation_bps,
                        );
                        Some(compose_fiat_spot_routes(query, &venue, asset, side, &offers, &conversion))
                    });
                }
            }
            result = entries.next(), if !entries.is_empty() => {
                if let Some(Some(routes)) = result {
                    if !routes.is_empty() && !send_batch(&batches, RouteBatch::Routes { routes, exhaustive: true }).await {
                        break;
                    }
                }
            }
        }
    }
    Ok(())
}
