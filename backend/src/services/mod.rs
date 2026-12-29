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
    tg::bot::BotNotifier,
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
        if self.runs(Self::Users) {
            let telegram = BotNotifier::from_env()?;
            routes = routes.merge(api::users(UsersState {
                pool: pool.clone(),
                jwt: Jwt::new(&cfg.jwt_secret),
                otc: wallets.clone(),
                telegram,
            }));
        }
        if self != Self::Users {
            let near = near_intents(cfg)?;
            if self.runs(Self::B2b) {
                routes = routes.merge(b2b::router(
                    cfg,
                    pool.clone(),
                    wallets.clone(),
                    near.clone(),
                )?);
            }
            if self != Self::B2b {
                let market_prices = MarketPriceService::new()?;
                if self.runs(Self::Otc) {
                    let otc = wallets
                        .clone()
                        .with_near_intents(near.clone())
                        .with_telegram(BotNotifier::from_env()?);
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
            }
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
