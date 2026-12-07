use super::{
    error::{Error, Result},
    repo, wallet, Service,
};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WalletCustodyKey {
    pub network: String,
    pub address: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SetWalletCustodyRequest {
    pub network: String,
    pub address: String,
    pub custodial: bool,
}

impl Service {
    pub(crate) async fn wallet_custody(&self, actor: &str, key: WalletCustodyKey) -> Result<Value> {
        let (network, address) = wallet::custody_wallet(&key.network, &key.address)?;
        let client = self.pool.get().await?;
        let preference = repo::custody::get(&client, actor, &network, &address)
            .await?
            .ok_or(Error::Unauthorized)?;
        Ok(json!({
            "network": network,
            "address": address,
            "custodial": preference.custodial,
            "created_at": preference.created_at,
            "updated_at": preference.updated_at,
        }))
    }

    pub(crate) async fn set_wallet_custody(
        &self,
        actor: &str,
        request: SetWalletCustodyRequest,
    ) -> Result<Value> {
        let (network, address) = wallet::custody_wallet(&request.network, &request.address)?;
        let client = self.pool.get().await?;
        let preference = repo::custody::set(&client, actor, &network, &address, request.custodial)
            .await?
            .ok_or(Error::Unauthorized)?;
        Ok(json!({
            "network": network,
            "address": address,
            "custodial": preference.custodial,
            "created_at": preference.created_at,
            "updated_at": preference.updated_at,
        }))
    }
}
