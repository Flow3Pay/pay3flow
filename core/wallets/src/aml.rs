//! Advisory only. No login, order or settlement waits for FlowAML.
use super::{
    error::{invalid, Result},
    repo::aml::{self, Scores, Wallet},
    wallet, Service,
};
use deadpool_postgres::GenericClient;
use std::time::Duration;
pub fn key(network: &str, address: &str) -> Result<Wallet> {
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
pub async fn scores(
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

pub fn order_address(network: &str, value: &str) -> Result<String> {
    let (_, address) = super::aml::key(network, value)?;
    if address == format!("0:{}", "0".repeat(64)) || address == format!("0x{}", "0".repeat(40)) {
        return Err(invalid("zero wallet address"));
    }
    Ok(address)
}

impl Service {
    pub fn queue_wallet_aml(&self, network: &str, address: &str) {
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
