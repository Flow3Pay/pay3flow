//! Only public order data crosses this boundary. The isolated sponsor re-reads
//! the chains and the vault before submitting any state transition.
use super::{
    amount,
    error::{invalid, Error, Result},
    repo, Service,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

pub mod sponsor;

const USDT: &str = "nep141:usdt.tether-token.near";

#[derive(Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Command {
    Open {
        buy: bool,
        network: String,
        asset: String,
        symbol: String,
        net: String,
        ever: String,
        supplement: String,
        payer: String,
        payee: String,
        target: Option<String>,
        ever_wallet: Option<String>,
    },
    Credit {
        id: String,
        payer: String,
        payee: String,
        reference: String,
    },
    Pair {
        id: String,
        seller: String,
    },
    Settle {
        id: String,
        reference: Option<String>,
        refund: bool,
    },
}

pub(super) fn field<'a>(data: &'a Value, key: &str) -> Result<&'a str> {
    data[key]
        .as_str()
        .ok_or_else(|| invalid("missing Intents order field"))
}

fn units(data: &Value, key: &str) -> Result<u128> {
    amount::integer(field(data, key)?)
}

impl Service {
    pub(super) async fn vault_command(&self, command: Command) -> Result<Value> {
        let url = self.cfg.intents_sponsor.as_deref().ok_or(Error::Disabled)?;
        let contract = self.cfg.intents_vault.as_deref().ok_or(Error::Disabled)?;
        let fee = self.cfg.fee_recipients.get("near").ok_or(Error::Disabled)?;
        let response: Value = self
            .http
            .post(url)
            .json(&command)
            .timeout(std::time::Duration::from_secs(60))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        if response["contract"] != contract || response["fee_recipient"] != *fee {
            return Err(Error::RouteUnavailable);
        }
        Ok(response)
    }

    /// Reconcile from finalized vault state on every pass, including after a
    /// lost response. Only mark the DB fee collected after its callback.
    pub(super) async fn vault_tick(&self) -> Result<()> {
        let client = self.pool.get().await?;
        let rows = client.query("SELECT s.trade_id,t.body,s.ever_reference,s.ever_state,s.intents_progress
            FROM otc_temp_settlements s JOIN otc_p2p_trades t ON t.id=s.trade_id
            WHERE t.body ? 'vault_order' AND s.state='awaiting_payment'
            AND ((t.state='cancelled' AND t.body->>'offer_refund'='usd') OR
                (t.state='delivery_pending' AND (s.ever_state='paid' OR s.intents_progress IS NULL)))
            ORDER BY s.last_polled_at NULLS FIRST, s.trade_id LIMIT 20", &[]).await?;
        drop(client);
        for row in rows {
            let trade: Uuid = row.get(0);
            let body: Value = row.get(1);
            let paid = row.get::<_, Option<String>>(3).as_deref() == Some("paid");
            let result = self.advance_vault(trade, &body, paid, row.get(2)).await;
            let client = self.pool.get().await?;
            repo::temp_wallets::mark_polled(&client, &trade).await?;
            if let Err(error) = result {
                tracing::warn!(%trade,%error,"otc.intents.reconciliation_pending");
                client.execute("UPDATE otc_temp_settlements SET last_error=$2 WHERE trade_id=$1 AND state='awaiting_payment'",
                    &[&trade,&error.to_string()]).await?;
            }
        }
        Ok(())
    }

    async fn advance_vault(
        &self,
        trade: Uuid,
        body: &Value,
        paid: bool,
        reference: Option<String>,
    ) -> Result<()> {
        let id = field(body, "vault_order")?.to_owned();
        let refund = body["offer_refund"] == "usd";
        if body["vault_contract"] != self.cfg.intents_vault.as_deref().ok_or(Error::Disabled)? {
            return Err(Error::Disabled);
        }
        let command = if refund || paid {
            Command::Settle {
                id: id.clone(),
                reference,
                refund,
            }
        } else {
            Command::Pair {
                id: id.clone(),
                seller: field(body, "vault_seller")?.into(),
            }
        };
        let response = self.vault_command(command).await?;
        let order = &response["order"];
        if response["id"] != id
            || order["terms"]["net"] != body["usdt_units"]
            || order["terms"]["ever"] != body["ever_units"]
            || order["terms"]["payer"] != body["usdt_payer"]
            || (!refund
                && (order["mirror"] != body["vault_seller"]
                    || order["terms"]["payee"] != body["ever_payee"]))
        {
            return Err(invalid("vault order differs from trade"));
        }
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        match field(order, "phase")? {
            "Matched" if !paid && !refund => {
                tx.execute(
                    "UPDATE otc_temp_settlements SET intents_progress='matched',last_error=NULL
                    WHERE trade_id=$1 AND state='awaiting_payment' AND intents_progress IS NULL",
                    &[&trade],
                )
                .await?;
            }
            "Settled" if paid && !refund => {
                tx.execute(
                    "UPDATE otc_temp_settlements SET state='settled',last_error=NULL,reference=$2
                    WHERE trade_id=$1 AND ever_state='paid'",
                    &[&trade, &field(order, "withdrawal")?],
                )
                .await?;
                repo::p2p::collect_fee(&tx, &trade).await?;
                repo::p2p::finish_trade(&tx, &trade).await?;
            }
            "Refunded" if refund && !paid => {
                tx.execute(
                    "UPDATE otc_temp_settlements SET state='refunded',last_error=NULL,reference=$2
                    WHERE trade_id=$1 AND ever_state IS NULL",
                    &[&trade, &field(order, "withdrawal")?],
                )
                .await?;
            }
            _ => tracing::debug!(%trade,phase=?order["phase"],"otc.intents.pending"),
        }
        tx.commit().await?;
        Ok(())
    }
}
