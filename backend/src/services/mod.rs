mod b2b;
pub(crate) mod state;
mod swap;

use crate::{
    config::Config,
    core::jwt::Jwt,
    db::DbPool,
    market_prices::MarketPriceService,
    otc,
    route_engine::NearIntentsProvider,
    server::routing::api,
    services::state::{OtcState, UsersState},
    tg::{
        bot::BotNotifier,
        offers::{self, OfferNotifier},
    },
};
use axum::Router;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Service {
    Swap,
    Otc,
    B2b,
    Users,
    // Preserve the single-process entry point for local tools and integration tests.
    All,
}

impl Service {
    pub fn parse(name: Option<&str>) -> anyhow::Result<Self> {
        Ok(match name {
            None => Self::All,
            Some("swap") => Self::Swap,
            Some("otc") => Self::Otc,
            Some("b2b") => Self::B2b,
            Some("users") => Self::Users,
            Some(name) => {
                anyhow::bail!("unknown service {name:?}, expected swap, otc, b2b or users")
            }
        })
    }

    pub fn runs(self, service: Self) -> bool {
        self == Self::All || self == service
    }

    pub async fn router(self, cfg: &Config, pool: DbPool) -> anyhow::Result<Router> {
        // The wallet verifier, session storage and public-offer capability checks
        // share the same configuration. Building the handle starts no workers.
        let wallets = otc::Service::build(
            pool.clone(),
            &cfg.ap_origin,
            &cfg.secrets_key,
            &cfg.jwt_secret,
        )?;
        let mut routes = Router::new();
        let mut notifications = None;
        if self.runs(Self::Users) {
            let telegram = BotNotifier::from_env()?;
            if let Some(bot) = telegram.clone() {
                if self == Self::Users {
                    offers::start(cfg.database_url.clone(), bot);
                } else {
                    notifications = Some(OfferNotifier::Local(bot));
                }
            }
            routes = routes.merge(api::users(UsersState {
                pool: pool.clone(),
                jwt: Jwt::new(&cfg.jwt_secret),
                otc: wallets.clone(),
                telegram,
            }));
        }
        if self == Self::Users {
            return Ok(api::serve(routes, pool, cfg.b2b_enabled));
        }
        let near = near_intents(cfg)?;
        // Before the split these consumers read the SWAP process's in-memory
        // token catalog. Refresh their local copy without running route discovery.
        if matches!(self, Self::Otc | Self::B2b) {
            let catalog = near.clone();
            let interval = std::time::Duration::from_secs(cfg.near_intents_refresh_secs.max(30));
            tokio::spawn(async move {
                loop {
                    if let Err(error) = catalog.load_supported_tokens().await {
                        tracing::warn!(%error, "NEAR Intents token refresh failed");
                    }
                    tokio::time::sleep(interval).await;
                }
            });
        }
        if self.runs(Self::B2b) {
            routes = routes.merge(b2b::router(
                cfg,
                pool.clone(),
                wallets.clone(),
                near.clone(),
            )?);
        }
        if self == Self::B2b {
            return Ok(api::serve(routes, pool, cfg.b2b_enabled));
        }
        if self == Self::Otc {
            notifications = Some(OfferNotifier::Users(pool.clone()));
        }
        let market_prices = MarketPriceService::new()?;
        if self.runs(Self::Otc) {
            let otc = wallets
                .clone()
                .with_near_intents(near.clone())
                .with_telegram(notifications);
            otc.start();
            routes = routes.merge(api::otc(OtcState {
                otc,
                market_prices: market_prices.clone(),
            }));
        }
        if self.runs(Self::Swap) {
            routes = routes.merge(
                swap::router(
                    cfg,
                    pool.clone(),
                    near,
                    wallets.public_offers_available(),
                    market_prices,
                )
                .await?,
            );
        }
        Ok(api::serve(routes, pool, cfg.b2b_enabled))
    }
}

fn near_intents(cfg: &Config) -> anyhow::Result<NearIntentsProvider> {
    let provider =
        NearIntentsProvider::new(cfg.near_intents_url.clone(), cfg.near_intents_jwt.clone())?;
    let provider = match (
        cfg.near_intents_quote_recipient.clone(),
        cfg.near_intents_quote_refund_to.clone(),
    ) {
        (Some(recipient), Some(refund_to)) => {
            provider.with_quote_addresses(recipient, refund_to)?
        }
        _ => provider,
    };
    provider.with_quote_network_addresses(
        &cfg.near_intents_quote_recipients,
        &cfg.near_intents_quote_refunds,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;

    #[test]
    fn explicit_service_runs_only_its_own_workers() {
        let services = [
            ("swap", Service::Swap),
            ("otc", Service::Otc),
            ("b2b", Service::B2b),
            ("users", Service::Users),
        ];
        for (name, expected) in services {
            let service = Service::parse(Some(name)).unwrap();
            for (_, other) in services {
                assert_eq!(service.runs(other), expected == other);
            }
            assert!(Service::parse(None).unwrap().runs(expected));
        }
        assert!(Service::parse(Some("swpa")).is_err());
    }

    #[tokio::test]
    async fn wallet_routes_move_to_users_and_keep_their_cache_policy() {
        let pool = crate::db::build_pool_for_tests();
        let secret = "test-secret-with-at-least-thirty-two-bytes";
        let otc = otc::Service::build(pool.clone(), "https://example.org", secret, secret).unwrap();
        let users = api::users(UsersState {
            pool,
            jwt: Jwt::new(secret),
            otc: otc.clone(),
            telegram: None,
        });
        let trading = api::otc(OtcState {
            otc,
            market_prices: MarketPriceService::new().unwrap(),
        });
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        for (router, is_users) in [(users, true), (trading, false)] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
            for path in [
                "/api/otc/session",
                "/api/otc/wallet/challenge",
                "/api/otc/avatar",
                "/api/otc/config",
                "/ws/otc/chat",
            ] {
                let response = client
                    .get(format!("http://{address}{path}"))
                    .send()
                    .await
                    .unwrap();
                let wallet = !matches!(path, "/api/otc/config" | "/ws/otc/chat");
                assert_eq!(
                    response.status() != StatusCode::NOT_FOUND,
                    wallet == is_users,
                    "{path}"
                );
                if is_users && path == "/api/otc/session" {
                    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
                    assert!(response.headers()["cache-control"]
                        .to_str()
                        .unwrap()
                        .contains("no-store"));
                }
            }
            server.abort();
        }
    }
}
