use futures::stream::{FuturesUnordered, StreamExt};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::p2p::r#virtual::model::provider::{network_priority, provider_market, ProviderMarket};
use crate::p2p::routes::{
    intermediary_asset_priority, provider_priority, source_selected, NormalizedRouteQuery,
    RouteProviderCapability, MAX_PROVIDER_ASSETS, MAX_WORKFLOW_INTERMEDIARY_ASSETS,
    MAX_WORKFLOW_NETWORKS_PER_SYMBOL,
};
use crate::p2p::P2pSearchService;
use crate::route_engine::{canonical_network_id, Asset, PublicRouteProvider};

impl P2pSearchService {
    pub(in crate::p2p) async fn provider_assets(&self) -> Vec<Asset> {
        // A warm snapshot, including unavailable provider entries, must never
        // make unrelated searches wait for another provider's catalog refresh.
        if self
            .provider_capabilities_cache
            .read()
            .is_ok_and(|cache| cache.is_some())
        {
            return self.cached_provider_assets();
        }
        if self.has_fmatch_backend() {
            self.warm_provider_capabilities();
            return self.cached_provider_assets();
        }
        Self::provider_assets_for(&self.route_providers).await
    }

    pub(in crate::p2p) async fn provider_capabilities(
        providers: &[Arc<dyn PublicRouteProvider>],
    ) -> Arc<[RouteProviderCapability]> {
        let mut loads = providers
            .iter()
            .cloned()
            .map(|provider| async move {
                let assets = provider
                    .supported_assets()
                    .await
                    .into_iter()
                    .collect::<HashSet<_>>();
                RouteProviderCapability { provider, assets }
            })
            .collect::<FuturesUnordered<_>>();
        let mut capabilities = Vec::with_capacity(providers.len());
        while let Some(capability) = loads.next().await {
            capabilities.push(capability);
        }
        capabilities.sort_by_key(|capability| provider_priority(capability.provider.name()));
        capabilities.into()
    }

    pub(crate) fn warm_provider_capabilities(&self) {
        if self
            .provider_capabilities_cache
            .read()
            .is_ok_and(|cache| cache.is_some())
        {
            return;
        }
        let refresh_key = "provider-capabilities".to_string();
        let Ok(mut refreshes) = self.quote_refreshes.lock() else {
            return;
        };
        if !refreshes.insert(refresh_key.clone()) {
            return;
        }
        drop(refreshes);

        let providers = self.route_providers.clone();
        let cache = self.provider_capabilities_cache.clone();
        let active_refreshes = self.quote_refreshes.clone();
        tokio::spawn(async move {
            let mut loads = providers
                .iter()
                .cloned()
                .map(|provider| async move {
                    let name = provider.name().to_string();
                    let assets = provider
                        .supported_assets()
                        .await
                        .into_iter()
                        .collect::<HashSet<_>>();
                    (name, assets)
                })
                .collect::<FuturesUnordered<_>>();
            let mut snapshot = HashMap::new();
            while let Some((name, assets)) = loads.next().await {
                snapshot.insert(name, assets);
            }
            if let Ok(mut cache) = cache.write() {
                *cache = Some(snapshot);
            }
            if let Ok(mut refreshes) = active_refreshes.lock() {
                refreshes.remove(&refresh_key);
            }
        });
    }

    /// Refresh every registered provider, including failed startup catalogs.
    pub async fn refresh_all_provider_capabilities(&self) {
        let names = self
            .route_providers
            .iter()
            .map(|provider| provider.name())
            .collect::<Vec<_>>();
        self.refresh_provider_capabilities(&names).await;
    }

    /// Refresh providers whose runtime catalogs can change after startup.
    pub async fn refresh_provider_capabilities(&self, provider_names: &[&str]) {
        let selected = provider_names.iter().copied().collect::<HashSet<_>>();
        let mut loads = self
            .route_providers
            .iter()
            .filter(|provider| selected.contains(provider.name()))
            .cloned()
            .map(|provider| async move {
                let name = provider.name().to_string();
                let assets = provider
                    .supported_assets()
                    .await
                    .into_iter()
                    .collect::<HashSet<_>>();
                (name, assets)
            })
            .collect::<FuturesUnordered<_>>();
        let mut refreshed = Vec::new();
        while let Some(capability) = loads.next().await {
            refreshed.push(capability);
        }
        if let Ok(mut cache) = self.provider_capabilities_cache.write() {
            let snapshot = cache.get_or_insert_with(HashMap::new);
            for (name, assets) in refreshed {
                if assets.is_empty()
                    && snapshot
                        .get(&name)
                        .is_some_and(|previous| !previous.is_empty())
                {
                    tracing::debug!(provider = %name, "keeping warm capabilities after empty refresh");
                    continue;
                }
                snapshot.insert(name, assets);
            }
        }
    }

    pub(in crate::p2p) fn cached_provider_assets(&self) -> Vec<Asset> {
        let mut assets = self
            .provider_capabilities_cache
            .read()
            .ok()
            .and_then(|cache| cache.clone())
            .into_iter()
            .flat_map(|snapshot| snapshot.into_values().flatten())
            .collect::<Vec<_>>();
        assets.sort_by_key(|asset| asset.to_string());
        assets.dedup();
        assets
    }

    pub(in crate::p2p) async fn provider_capabilities_for_query(
        &self,
        query: &NormalizedRouteQuery,
    ) -> Arc<[RouteProviderCapability]> {
        let providers = self.route_providers_for_query(query);
        if self.has_fmatch_backend() {
            self.warm_provider_capabilities();
        }
        let snapshot = self
            .provider_capabilities_cache
            .read()
            .ok()
            .and_then(|cache| cache.clone());
        let Some(snapshot) = snapshot else {
            // A cold deployment must not omit every provider from its first search.
            return Self::provider_capabilities(&providers).await;
        };
        let mut capabilities = providers
            .iter()
            .filter_map(|provider| {
                snapshot
                    .get(provider.name())
                    .cloned()
                    .map(|assets| RouteProviderCapability {
                        provider: provider.clone(),
                        assets,
                    })
            })
            .collect::<Vec<_>>();
        let missing = providers
            .iter()
            .filter(|provider| !snapshot.contains_key(provider.name()))
            .cloned()
            .collect::<Vec<_>>();
        capabilities.extend(Self::provider_capabilities(&missing).await.iter().cloned());
        capabilities.sort_by_key(|capability| provider_priority(capability.provider.name()));
        capabilities.into()
    }

    pub(crate) async fn provider_assets_for(
        providers: &[Arc<dyn PublicRouteProvider>],
    ) -> Vec<Asset> {
        let mut loads = providers
            .iter()
            .cloned()
            .map(|provider| async move { provider.supported_assets().await })
            .collect::<FuturesUnordered<_>>();
        let mut assets = Vec::new();
        while let Some(provider_assets) = loads.next().await {
            assets.extend(provider_assets);
        }
        assets.sort_by_key(|asset| asset.to_string());
        assets.dedup();
        assets
    }

    pub(in crate::p2p) fn route_providers_for_query(
        &self,
        query: &NormalizedRouteQuery,
    ) -> Arc<[Arc<dyn PublicRouteProvider>]> {
        self.route_providers
            .iter()
            .filter(|provider| source_selected(query, provider.name()))
            .filter(|provider| match provider_market(provider.name()) {
                ProviderMarket::Swap => query.includes_swap(),
                ProviderMarket::Exchanger => query.includes_exchangers(),
            })
            .cloned()
            .collect::<Vec<_>>()
            .into()
    }

    pub(in crate::p2p) async fn intermediary_assets(
        &self,
        query: &NormalizedRouteQuery,
    ) -> Vec<Asset> {
        let providers = self.route_providers_for_query(query);
        let provider_assets = if self.has_fmatch_backend() {
            self.warm_provider_capabilities();
            self.cached_provider_assets()
        } else {
            Self::provider_assets_for(&providers).await
        };
        // A cash or bank balance is not a transferable crypto intermediary.
        let provider_assets = provider_assets
            .into_iter()
            .filter(|asset| asset.location.is_some())
            .collect::<Vec<_>>();
        let allowed_symbols = query.assets.iter().collect::<HashSet<_>>();
        let mut assets = if query.assets_explicit {
            provider_assets
                .into_iter()
                .filter(|asset| allowed_symbols.contains(&asset.symbol))
                .collect::<Vec<_>>()
        } else {
            provider_assets
        };
        if assets.is_empty() {
            assets = query
                .assets
                .iter()
                .flat_map(|symbol| {
                    self.networks
                        .compatible_networks(symbol)
                        .into_iter()
                        .filter_map(move |network| Asset::new(symbol, Some(&network.id)).ok())
                })
                .collect();
        }
        let target_symbol = query.target_currency.as_str();
        assets.sort_by(|left, right| {
            intermediary_asset_priority(&left.symbol, target_symbol)
                .cmp(&intermediary_asset_priority(&right.symbol, target_symbol))
                .then_with(|| left.symbol.cmp(&right.symbol))
                .then_with(|| left.to_string().cmp(&right.to_string()))
        });
        assets.dedup();
        // Bound symbols, keeping every supported network for each chosen symbol.
        let symbols = assets
            .iter()
            .map(|asset| asset.symbol.clone())
            .collect::<Vec<_>>();
        let mut seen = HashSet::new();
        let allowed = symbols
            .into_iter()
            .filter(|symbol| seen.insert(symbol.clone()))
            .take(MAX_PROVIDER_ASSETS)
            .collect::<HashSet<_>>();
        assets.retain(|asset| allowed.contains(&asset.symbol));
        assets
    }

    /// Provider workflows quote each intermediary network separately. Bound the
    /// Cartesian product so a token with many networks cannot turn one search
    /// into hundreds of external quote requests.
    pub(in crate::p2p) async fn workflow_intermediary_assets(
        &self,
        query: &NormalizedRouteQuery,
    ) -> Vec<Asset> {
        let assets = self.intermediary_assets(query).await;
        let mut groups: Vec<(String, Vec<Asset>)> = Vec::new();
        for asset in assets {
            if let Some((_, group)) = groups
                .iter_mut()
                .find(|(symbol, _)| symbol == &asset.symbol)
            {
                group.push(asset);
            } else {
                groups.push((asset.symbol.clone(), vec![asset]));
            }
        }
        for (_, group) in &mut groups {
            group.sort_by_key(|asset| network_priority(asset.location.as_deref()));
        }
        let mut bounded = Vec::new();
        for round in 0..MAX_WORKFLOW_NETWORKS_PER_SYMBOL {
            for (_, group) in &groups {
                if let Some(asset) = group.get(round) {
                    bounded.push(asset.clone());
                }
            }
        }
        bounded.truncate(MAX_WORKFLOW_INTERMEDIARY_ASSETS);
        bounded
    }

    pub(in crate::p2p) fn assets_on_network(
        &self,
        symbol: &str,
        network: Option<&str>,
        provider_assets: &[Asset],
    ) -> Vec<Asset> {
        let requested_network = network.map(canonical_network_id);
        let mut assets = provider_assets
            .iter()
            .filter(|asset| asset.symbol.eq_ignore_ascii_case(symbol))
            .filter(|asset| {
                requested_network
                    .as_deref()
                    .is_none_or(|network| asset.location.as_deref() == Some(network))
            })
            .cloned()
            .collect::<Vec<_>>();
        if assets.is_empty() {
            assets = self
                .networks
                .compatible_networks(symbol)
                .into_iter()
                .filter(|candidate| {
                    requested_network
                        .as_deref()
                        .is_none_or(|network| candidate.id == network)
                })
                .filter_map(|candidate| Asset::new(symbol, Some(&candidate.id)).ok())
                .collect();
        }
        assets.sort_by_key(|asset| asset.to_string());
        assets.dedup();
        assets
    }
}
