//! Best-effort offer notifications. Only users holds the Telegram credentials.
//! Send just the fields used by the bot over the shared database connection.
use super::bot::BotNotifier;
use crate::db::DbPool;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use tokio_postgres::{AsyncMessage, NoTls};
use uuid::Uuid;

#[derive(Clone)]
pub enum OfferNotifier {
    Local(BotNotifier),
    Users(DbPool),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub id: Uuid,
    pub seller: String,
    pub direction: String,
    pub ever_amount: String,
    pub stablecoin: String,
    pub stablecoin_amount: String,
}

impl OfferNotifier {
    pub async fn notify(&self, offer: Offer) -> Result<()> {
        match self {
            Self::Local(bot) => {
                bot.notify_new_otc_offer(
                    offer.id,
                    &offer.seller,
                    &offer.direction,
                    &offer.ever_amount,
                    &offer.stablecoin,
                    &offer.stablecoin_amount,
                )
                .await
            }
            Self::Users(pool) => {
                let payload = serde_json::to_string(&offer)?;
                pool.get()
                    .await?
                    .execute("SELECT pg_notify('pay3flow_otc_offer', $1)", &[&payload])
                    .await?;
                Ok(())
            }
        }
    }
}

pub fn start(database_url: String, bot: BotNotifier) {
    tokio::spawn(async move {
        loop {
            if let Err(error) = listen(&database_url, |offer| {
                let sender = OfferNotifier::Local(bot.clone());
                tokio::spawn(async move {
                    if let Err(error) = sender.notify(offer).await {
                        tracing::warn!(%error, "Telegram OTC offer notification failed");
                    }
                });
            })
            .await
            {
                tracing::warn!(%error, "lost OTC notification listener");
            }
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        }
    });
}

async fn listen(database_url: &str, on_offer: impl Fn(Offer)) -> Result<()> {
    let (client, mut connection) = tokio_postgres::connect(database_url, NoTls).await?;
    // LISTEN is session-scoped. Elect one listener across rolling updates.
    let subscribe = client.batch_execute(
        "SELECT pg_advisory_lock(hashtext('pay3flow_otc_offer')); LISTEN pay3flow_otc_offer",
    );
    tokio::pin!(subscribe);
    let mut subscribed = false;
    loop {
        tokio::select! {
            result = &mut subscribe, if !subscribed => {
                result?;
                subscribed = true;
            }
            message = std::future::poll_fn(|cx| connection.poll_message(cx)) => {
                let Some(message) = message else { return Ok(()) };
                if let AsyncMessage::Notification(notification) = message? {
                    let Ok(offer) = serde_json::from_str(notification.payload()) else { continue };
                    on_offer(offer);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    #[ignore = "requires a dedicated OTC_TEST_DATABASE_URL"]
    async fn users_receives_otc_offers_over_postgres() {
        let url = std::env::var("OTC_TEST_DATABASE_URL").unwrap();
        let sender = OfferNotifier::Users(crate::db::build_pool(&url).await.unwrap());
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let listener = tokio::spawn(async move {
            listen(&url, move |offer| tx.send(offer).unwrap())
                .await
                .unwrap()
        });
        let offer = Offer {
            id: Uuid::new_v4(),
            seller: "test seller".into(),
            direction: "sell".into(),
            ever_amount: "5.5".into(),
            stablecoin: "USDT".into(),
            stablecoin_amount: "0.75".into(),
        };
        // LISTEN takes effect on commit. Allow the new connection to subscribe.
        let received = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                sender.notify(offer.clone()).await.unwrap();
                tokio::select! {
                    message = rx.recv() => break message.unwrap(),
                    _ = tokio::time::sleep(Duration::from_millis(50)) => {}
                }
            }
        })
        .await
        .unwrap();
        listener.abort();
        assert_eq!(received, offer);
    }
}
