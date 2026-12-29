mod http;
mod referrals;
mod tg;
mod user;
use core::jwt::Jwt;
use pay3flow_runtime::{self as runtime, core, db};
use tg::bot::BotNotifier;
#[derive(Clone)]
pub struct UsersState {
    pub pool: db::DbPool,
    pub jwt: Jwt,
    pub wallets: pay3flow_wallets::Service,
    pub telegram: Option<BotNotifier>,
}
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let (cfg, pool) = runtime::connect(12).await?;
    let telegram = BotNotifier::from_env()?;
    if let Some(bot) = telegram.clone() {
        tg::offers::start(cfg.database_url.clone(), bot);
    }
    let wallets = pay3flow_wallets::Service::build(
        pool.clone(),
        &cfg.ap_origin,
        &cfg.secrets_key,
        &cfg.jwt_secret,
    )?;
    let routes = http::users(UsersState {
        pool: pool.clone(),
        jwt: Jwt::new(&cfg.jwt_secret),
        wallets,
        telegram,
    });
    runtime::serve(cfg, pool, routes).await
}

#[tokio::test]
async fn wallet_routes_belong_to_users_and_keep_their_cache_policy() {
    let pool = db::build_pool_for_tests();
    let secret = "test-secret-with-at-least-thirty-two-bytes";
    let wallets =
        pay3flow_wallets::Service::build(pool.clone(), "https://example.org", secret, secret)
            .unwrap();
    let routes = http::users(UsersState {
        pool,
        jwt: Jwt::new(secret),
        wallets,
        telegram: None,
    });
    runtime::http::assert_wallet_routes(routes, true).await;
}
