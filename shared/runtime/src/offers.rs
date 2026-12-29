//! Best-effort OTC offer notifications over the shared PostgreSQL connection.
use crate::db::DbPool;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub id: Uuid,
    pub seller: String,
    pub direction: String,
    pub ever_amount: String,
    pub stablecoin: String,
    pub stablecoin_amount: String,
}

#[derive(Clone)]
pub struct OfferNotifier(pub DbPool);
impl OfferNotifier {
    pub async fn notify(&self, offer: Offer) -> anyhow::Result<()> {
        let payload = serde_json::to_string(&offer)?;
        self.0
            .get()
            .await?
            .execute("SELECT pg_notify('pay3flow_otc_offer', $1)", &[&payload])
            .await?;
        Ok(())
    }
}
