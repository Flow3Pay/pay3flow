//! Advisory only. No login, order or settlement waits for FlowAML.
use super::{
    error::{invalid, Result},
    repo::aml::{self, Scores, Wallet},
    wallet, Service,
};
use anyhow::ensure;
use deadpool_postgres::GenericClient;
use serde::Deserialize;
use std::time::Duration;

pub(super) fn key(network: &str, address: &str) -> Result<Wallet> {
    if network.len() > 64 || address.len() > 128 {
        return Err(invalid("invalid AML wallet"));
    }
    let network = crate::route_engine::canonical_network_id(network);
    let address = address.trim();
    // Additional EVM networks in the connection picker are not settlement routes.
    if matches!(network.as_str(), "linea" | "plasma" | "ink") {
        return Ok((network, wallet::address("ethereum", address)?));
    }
    let (network, mut address) = wallet::proof_wallet(&network, address)?;
    if network == "aptos" {
        address = format!("0x{:0>64}", &address[2..]);
    }
    Ok((network, address))
}

/// Failure to read an advisory score must not fail the session or book.
pub(super) async fn scores(
    client: &impl GenericClient,
    wallets: impl IntoIterator<Item = Wallet>,
) -> Scores {
    match tokio::time::timeout(
        Duration::from_millis(250),
        aml::scores(client, wallets, false),
    )
    .await
    {
        Ok(Ok(scores)) => return scores,
        Ok(Err(error)) => tracing::warn!(%error, "otc.aml.scores_failed"),
        Err(_) => tracing::warn!("otc.aml.scores_timeout"),
    }
    Scores::new()
}

#[derive(Deserialize)]
struct Assessment {
    network: String,
    address: String,
    status: String,
    score: i16,
}

impl Assessment {
    fn validated_score(self, wallet: &Wallet) -> anyhow::Result<i16> {
        ensure!(
            self.network == wallet.0
                && self.address == wallet.1
                && self.status == "completed"
                && (1..=10).contains(&self.score),
            "invalid FlowAML assessment"
        );
        Ok(self.score)
    }
}

struct FlowAml {
    endpoint: String,
    api_key: Option<String>,
}

impl FlowAml {
    fn from_env() -> Self {
        let base = std::env::var("FLOWAML_URL").unwrap_or_else(|_| "http://127.0.0.1:8787".into());
        let api_key = std::env::var("FLOWAML_API_KEY")
            .or_else(|_| std::env::var("DATA_SECRET"))
            .ok()
            .map(|key| key.trim().to_owned())
            .filter(|key| !key.is_empty());
        Self {
            endpoint: format!("{}/v1/check", base.trim().trim_end_matches('/')),
            api_key,
        }
    }

    async fn check(&self, service: &Service, wallet: Wallet) -> anyhow::Result<()> {
        let mut request = service
            .http
            .get(&self.endpoint)
            .timeout(Duration::from_secs(5))
            .query(&[("network", &wallet.0), ("address", &wallet.1)]);
        if let Some(key) = &self.api_key {
            request = request.bearer_auth(key);
        }
        let response = request
            .send()
            .await?
            .error_for_status()?
            .json::<Assessment>()
            .await?;
        let score = response.validated_score(&wallet)?;
        aml::complete(&service.pool.get().await?, &wallet, score).await?;
        Ok(())
    }

    async fn batch(&self, service: &Service) -> Result<bool> {
        let wallets = aml::claim(&service.pool.get().await?).await?;
        let full = wallets.len() == aml::BATCH_SIZE as usize;
        futures::future::join_all(wallets.into_iter().map(|wallet| async move {
            let network = wallet.0.clone();
            if let Err(error) = self.check(service, wallet).await {
                // reqwest errors can include the address in the query string.
                let status = error
                    .downcast_ref::<reqwest::Error>()
                    .and_then(|e| e.status());
                tracing::warn!(network, ?status, "otc.aml.check_pending");
            }
        }))
        .await;
        Ok(full)
    }
}

impl Service {
    pub(super) fn start_aml(&self) {
        let service = self.clone();
        let flow = FlowAml::from_env();
        tokio::spawn(async move {
            loop {
                match flow.batch(&service).await {
                    Ok(true) => continue,
                    Ok(false) => {}
                    Err(error) => tracing::warn!(%error, "otc.aml.claim_failed"),
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        });
    }

    pub(super) fn queue_wallet_aml(&self, network: &str, address: &str) {
        let Ok(wallet) = key(network, address) else {
            return;
        };
        let pool = self.pool.clone();
        tokio::spawn(async move {
            match pool.get().await {
                Ok(client) => {
                    scores(&client, [wallet]).await;
                }
                Err(error) => tracing::warn!(%error, "otc.aml.enqueue_failed"),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::otc::repo::public_offers;
    use axum::{
        extract::Query,
        http::{HeaderMap, StatusCode},
        routing::get,
        Json, Router,
    };
    use serde_json::json;
    use std::{
        collections::HashMap,
        sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        },
    };

    #[test]
    fn canonical_keys_and_bound_results() {
        let value = format!("0x{}", "AB".repeat(20));
        let eth = key("ethereum", &value).unwrap();
        assert_eq!(eth.1, value.to_lowercase());
        for chain in ["linea", "plasma", "ink", "base"] {
            assert_eq!(key(chain, &value).unwrap(), (chain.into(), eth.1.clone()));
        }
        let sol = bs58::encode([9; 32]).into_string();
        assert_eq!(key("solana", &sol).unwrap().1, sol);
        assert!(key("ethereum", &sol).is_err());
        assert!(key("unknown", &value).is_err());
        let assessment = |network: &str, score| Assessment {
            network: network.into(),
            address: eth.1.clone(),
            status: "completed".into(),
            score,
        };
        assert!(assessment("base", 10).validated_score(&eth).is_err());
        for score in [0, 11] {
            assert!(assessment("ethereum", score).validated_score(&eth).is_err());
        }
    }

    #[tokio::test]
    #[ignore = "requires OTC_TEST_DATABASE_URL"]
    async fn backfill_retry_and_reconnect_share_one_assessment_per_wallet() {
        let (service, relay, actor) = crate::otc::tests::fixture().await;
        relay.abort();
        let client = service.pool.get().await.unwrap();
        let ever = format!("0:{}", "b".repeat(64));
        client
            .execute("DELETE FROM otc_wallets WHERE address <> $1", &[&ever])
            .await
            .unwrap();
        let migration = include_str!("../../migrations/otc_wallet_aml.sql");
        client.batch_execute(migration).await.unwrap();
        let wallet = key("everscale", &ever.to_uppercase()).unwrap();
        assert_eq!(
            aml::scores(&client, [wallet.clone()], true).await.unwrap()[&wallet],
            0
        );

        let calls = Arc::new(AtomicUsize::new(0));
        let count = calls.clone();
        let app = Router::new().route(
            "/v1/check",
            get(
                move |headers: HeaderMap, Query(q): Query<HashMap<String, String>>| async move {
                    assert_eq!(headers["authorization"], "Bearer fixture");
                    if count.fetch_add(1, Ordering::SeqCst) == 0 {
                        return Err(StatusCode::SERVICE_UNAVAILABLE);
                    }
                    let score = if q["network"] == "everscale" { 1 } else { 10 };
                    Ok(Json(json!({
                        "network": q["network"], "address": q["address"],
                        "status": "completed", "score": score
                    })))
                },
            ),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let flow = FlowAml {
            endpoint: format!("http://{}/v1/check", listener.local_addr().unwrap()),
            api_key: Some("fixture".into()),
        };
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        flow.batch(&service).await.unwrap();
        assert!(aml::claim(&client).await.unwrap().is_empty());
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        let id = uuid::Uuid::new_v4();
        let terms =
            json!({"ethereum_chain_id":1,"usdt_address":"alice.near","stablecoin_network":"near"});
        public_offers::insert_offer(&client, &id, &actor, &ever, &terms, "aml")
            .await
            .unwrap();
        let pending = service.public_offers(None).await.unwrap();
        assert_eq!(pending[0]["ever_aml_score"], 0);
        assert_eq!(pending[0]["stablecoin_aml_score"], 0);
        client
            .batch_execute("UPDATE otc_wallet_aml SET next_attempt_at=now()")
            .await
            .unwrap();
        tokio::try_join!(flow.batch(&service), flow.batch(&service)).unwrap();

        for owner in [None, Some(actor.as_str())] {
            let book = service.public_offers(owner).await.unwrap();
            assert_eq!(book[0]["ever_aml_score"], 1);
            assert_eq!(book[0]["stablecoin_aml_score"], 10);
            assert_eq!(book[0]["terms"], terms);
        }
        client.batch_execute(migration).await.unwrap();
        assert_eq!(
            aml::scores(&client, [wallet.clone()], true).await.unwrap()[&wallet],
            1
        );
        flow.batch(&service).await.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        assert!(public_offers::cancel_offer(&client, &id, &actor)
            .await
            .unwrap()
            .is_some());
        server.abort();
    }
}
