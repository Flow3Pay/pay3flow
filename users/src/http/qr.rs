//! A phone can suggest one public address. Only the requesting tab has the
//! reader key, and accepting the suggestion still requires the usual order API.
use deadpool_postgres::GenericClient;
use pay3flow_wallets::{
    aml::order_address,
    error::{Error, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Request {
    Start {
        network: String,
    },
    Send {
        writer: Uuid,
        network: String,
        address: String,
    },
    Read {
        reader: Uuid,
    },
}

pub(super) async fn exchange(db: &(impl GenericClient + Sync), request: Request) -> Result<Value> {
    match request {
        Request::Start { network } => {
            let reader = Uuid::new_v4();
            let writer = Uuid::new_v4();
            db.execute("DELETE FROM otc_wallet_qr WHERE expires_at <= now()", &[])
                .await?;
            // Bound outstanding requests even if clients abandon the dialog.
            let created = db
                .execute(
                    "INSERT INTO otc_wallet_qr (reader, writer, network)
                 SELECT $1, $2, $3 WHERE (SELECT count(*) FROM otc_wallet_qr) < 4096",
                    &[&reader, &writer, &network],
                )
                .await?;
            if created == 0 {
                return Err(Error::RouteUnavailable);
            }
            Ok(json!({ "reader": reader, "writer": writer }))
        }
        Request::Send {
            writer,
            network,
            address,
        } => {
            let address = order_address(&network, address.trim())?;
            let updated = db
                .execute(
                    "UPDATE otc_wallet_qr SET address = $3
                 WHERE writer = $1 AND network = $2 AND expires_at > now()
                   AND (address IS NULL OR address = $3)",
                    &[&writer, &network, &address],
                )
                .await?;
            if updated == 0 {
                return Err(Error::NotFound);
            }
            Ok(json!({ "sent": true }))
        }
        Request::Read { reader } => {
            let result = db
                .query_opt(
                    "SELECT address FROM otc_wallet_qr WHERE reader = $1 AND expires_at > now()",
                    &[&reader],
                )
                .await?
                .ok_or(Error::NotFound)?;
            Ok(json!({ "address": result.get::<_, Option<String>>(0) }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{exchange, Request::*};
    use uuid::Uuid;

    #[tokio::test]
    #[ignore = "requires OTC_TEST_DATABASE_URL"]
    async fn qr_phone_can_only_suggest_one_valid_address_before_expiry() {
        let mut cfg = deadpool_postgres::Config::new();
        cfg.url = Some(std::env::var("OTC_TEST_DATABASE_URL").unwrap());
        let pool = cfg
            .create_pool(
                Some(deadpool_postgres::Runtime::Tokio1),
                tokio_postgres::NoTls,
            )
            .unwrap();
        let db = pool.get().await.unwrap();
        db.batch_execute(
            &include_str!("../../../shared/migrations/otc_wallet_qr.sql")
                .replace("UNLOGGED TABLE IF NOT EXISTS", "TEMP TABLE"),
        )
        .await
        .unwrap();
        let network = "ethereum".to_owned();
        let keys = exchange(
            &db,
            Start {
                network: network.clone(),
            },
        )
        .await
        .unwrap();
        let reader: Uuid = keys["reader"].as_str().unwrap().parse().unwrap();
        let writer: Uuid = keys["writer"].as_str().unwrap().parse().unwrap();
        let address = format!("0x{}", "1".repeat(40));
        let send = |writer, network: &str, address: &str| Send {
            writer,
            network: network.into(),
            address: address.into(),
        };
        assert!(exchange(&db, Read { reader: writer }).await.is_err());
        assert!(exchange(&db, send(reader, &network, &address))
            .await
            .is_err());
        assert!(exchange(&db, send(writer, "base", &address)).await.is_err());
        assert!(exchange(&db, send(writer, &network, "invalid"))
            .await
            .is_err());
        assert!(exchange(&db, Read { reader }).await.unwrap()["address"].is_null());
        for _ in 0..2 {
            exchange(&db, send(writer, &network, &address))
                .await
                .unwrap();
        }
        assert!(exchange(
            &db,
            send(writer, &network, &format!("0x{}", "2".repeat(40)))
        )
        .await
        .is_err());
        assert_eq!(
            exchange(&db, Read { reader }).await.unwrap()["address"],
            address
        );
        db.execute("UPDATE otc_wallet_qr SET expires_at = now()", &[])
            .await
            .unwrap();
        assert!(exchange(&db, Read { reader }).await.is_err());
        assert!(exchange(&db, send(writer, &network, &address))
            .await
            .is_err());
    }
}
