//! Background settlement and expiry for B2B orders.
//!
//! `paid` means the provider delivered to the recipient. The deposit hash is
//! only evidence that funds arrived, never the success signal.

use serde_json::Value;

use super::*;

/// Single-flight key for the order poller. Webhook delivery has its own row
/// locks and does not need this lock.
const WORKER_LOCK: i64 = 0x4232_424C_4F43_4B31;

struct VerifiedFee {
    asset: &'static str,
    recipient: String,
    amount: String,
}

impl Service {
    pub fn start(self) {
        if !self.is_enabled() {
            return;
        }
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(15));
            loop {
                interval.tick().await;
                self.tick().await;
            }
        });
    }

    async fn tick(&self) {
        let client = match self.pool.get().await {
            Ok(client) => client,
            Err(error) => {
                tracing::warn!(%error, "b2b worker could not get a database connection");
                return;
            }
        };
        let locked: bool = client
            .query_one("SELECT pg_try_advisory_lock($1)", &[&WORKER_LOCK])
            .await
            .map(|row| row.get(0))
            .unwrap_or(false);
        if !locked {
            return;
        }
        if let Err(error) = self.poll_orders().await {
            tracing::warn!(%error, "b2b order poll failed");
        }
        if let Err(error) = self.expire_unaccepted().await {
            tracing::warn!(%error, "b2b quote expiry failed");
        }
        if let Err(error) = self.deliver_webhooks().await {
            tracing::warn!(%error, "b2b webhook delivery failed");
        }
        let _ = client
            .execute("SELECT pg_advisory_unlock($1)", &[&WORKER_LOCK])
            .await;
    }

    async fn poll_orders(&self) -> Result<()> {
        for order in self.accepted_orders().await? {
            if order.provider == relay::PROVIDER {
                if let Err(error) = self.poll_relay(&order).await {
                    tracing::warn!(order_id = %order.order_id, %error, "B2B Relay poll failed");
                }
                continue;
            }
            if order.provider != "near-intents" {
                tracing::warn!(order_id = %order.order_id, provider = %order.provider, "unknown B2B provider");
                continue;
            }
            let status = self
                .near
                .status_with_memo(&order.deposit_address, order.deposit_memo.as_deref())
                .await;
            let mut status = match status {
                Ok(status) => status,
                Err(error) => {
                    tracing::warn!(
                        order_id = %order.order_id,
                        %error,
                        "b2b provider status poll failed"
                    );
                    continue;
                }
            };
            let mapped = map_provider_status(&status.status, &status.raw, &order.input_amount);
            let pilot = order
                .settlement_quote
                .as_ref()
                .filter(|_| order.routing_pilot);
            if matches!(mapped, Some("paid" | "overpaid"))
                && order.settlement_quote.as_ref().is_some_and(|quote| {
                    if order.routing_pilot {
                        pilot_amount(quote, &status.raw, &order.deposit_address).is_none()
                    } else {
                        !confirms_settlement(quote, &status.raw, &order.deposit_address)
                    }
                })
            {
                tracing::warn!(order_id = %order.order_id, "Pay3Flow status did not confirm the requested settlement");
                continue;
            }
            if let Some(quote) = pilot.filter(|_| matches!(mapped, Some("paid" | "overpaid"))) {
                let Some(recipient) = status
                    .raw
                    .pointer("/quoteResponse/quoteRequest/recipient")
                    .and_then(Value::as_str)
                else {
                    continue;
                };
                let Some(amount) = pilot_amount(quote, &status.raw, &order.deposit_address) else {
                    continue;
                };
                let hashes = tx_hashes(&status.raw["swapDetails"], "destinationChainTxHashes");
                match self
                    .confirm_ton_payout(hashes.iter().map(String::as_str), recipient, &amount)
                    .await
                {
                    Ok(Some(hash)) => {
                        status.raw["swapDetails"]["destinationChainTxHashes"] = json!([hash]);
                        status.raw["swapDetails"]["amountOutFormatted"] = json!(amount);
                    }
                    Ok(None) => continue,
                    Err(error) => {
                        tracing::warn!(order_id = %order.order_id, %error, "B2B TON proof unavailable");
                        continue;
                    }
                }
            }
            if matches!(order.status.as_str(), "paid" | "overpaid")
                && !matches!(mapped, Some("paid" | "overpaid"))
            {
                tracing::warn!(order_id = %order.order_id, "1Click status changed after payout");
                continue;
            }
            let mut verified_fee = None;
            if let Some((reader, quote)) =
                self.near_fees.as_ref().zip(pilot).filter(|_| {
                    order.captured_bps > 0 && matches!(mapped, Some("paid" | "overpaid"))
                })
            {
                match reader.read(&status.raw, quote).await {
                    Ok(Some((recipient, amount))) => {
                        verified_fee = Some(VerifiedFee {
                            asset: "USDT",
                            recipient,
                            amount,
                        });
                    }
                    Ok(None) => {}
                    Err(error) => {
                        tracing::warn!(order_id = %order.order_id, %error, "1Click fee evidence is unavailable")
                    }
                }
            }
            if let Some(next) = next_order_status(&order.status, mapped) {
                self.apply_status(&order, next, &status.raw, verified_fee.as_ref())
                    .await?;
            } else if let Some(fee) = verified_fee {
                let mut client = self.client().await?;
                let tx = client.transaction().await?;
                self.record_verified_fee(&tx, &order, &fee).await?;
                tx.commit().await?;
            }
        }
        Ok(())
    }

    async fn confirm_ton_payout<'a>(
        &self,
        hashes: impl Iterator<Item = &'a str>,
        recipient: &str,
        amount: &str,
    ) -> Result<Option<String>> {
        let proof = self
            .ton_proof
            .as_ref()
            .ok_or_else(|| Error::Unavailable("TON proof is unavailable".into()))?;
        for hash in hashes.take(5) {
            if let Some(confirmed) = proof.payout(hash, recipient, amount).await? {
                return Ok(Some(confirmed));
            }
        }
        Ok(None)
    }

    async fn poll_relay(&self, order: &AcceptedOrder) -> Result<()> {
        let relay = self
            .relay
            .as_ref()
            .ok_or_else(|| Error::Unavailable("Relay is not configured".into()))?;
        let quote = order
            .settlement_quote
            .as_ref()
            .ok_or_else(|| Error::Unavailable("Relay quote is missing".into()))?;
        let rows = relay.requests(&order.deposit_address).await?;
        let Some(row) = relay::linked_request(&rows, &order.deposit_address, quote) else {
            return Ok(());
        };
        let mut details = json!({"originChainTxHashes": [row["depositAddress"]["depositTxHash"]]});
        let status = match row["status"].as_str() {
            Some("success") => {
                let recipient = quote["recipient"]
                    .as_str()
                    .ok_or_else(|| Error::Unavailable("Relay recipient is missing".into()))?;
                let received = self
                    .confirm_ton_payout(
                        relay::successful_tx_hashes(row, relay::TON),
                        recipient,
                        &order.output_amount,
                    )
                    .await?;
                let Some(received) = received else {
                    return Ok(());
                };
                details["destinationChainTxHashes"] = json!([received]);
                details["amountOutFormatted"] = json!(order.output_amount);
                "paid"
            }
            Some("refund") => {
                let Some((hash, amount)) = relay::confirmed_refund(row, quote) else {
                    tracing::warn!(order_id = %order.order_id, "Relay refund lacks transaction evidence");
                    return Ok(());
                };
                details["refundTxHash"] = json!(hash);
                details["refundedAmountFormatted"] = json!(amount);
                "refunded"
            }
            // Relay's failure can still be followed by a payout or a refund.
            Some("failure" | "depositing" | "pending" | "submitted") => "processing",
            _ => return Ok(()),
        };
        if matches!(order.status.as_str(), "paid" | "overpaid") && status != "paid" {
            tracing::warn!(order_id = %order.order_id, %status, "Relay status changed after payout");
            return Ok(());
        }
        let fee = (status == "paid")
            .then(|| relay::collected_fee(row, quote))
            .flatten()
            .map(|(recipient, amount)| VerifiedFee {
                asset: "USDC",
                recipient,
                amount,
            });
        let raw = json!({"swapDetails": details});
        if status != order.status {
            self.apply_status(order, status, &raw, fee.as_ref()).await?;
        } else if let Some(fee) = fee {
            let mut client = self.client().await?;
            let tx = client.transaction().await?;
            self.record_verified_fee(&tx, order, &fee).await?;
            tx.commit().await?;
        }
        Ok(())
    }

    async fn apply_status(
        &self,
        order: &AcceptedOrder,
        new_status: &str,
        provider_raw: &Value,
        verified_fee: Option<&VerifiedFee>,
    ) -> Result<()> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        let updated = tx
            .execute(
                "UPDATE b2b_orders SET status = $3, updated_at = now() \
                 WHERE id = $1 AND status = $2",
                &[&order.order_id, &order.status, &new_status],
            )
            .await?;
        if updated == 0 {
            // Another worker moved the order first; never emit a duplicate.
            tx.rollback().await?;
            return Ok(());
        }
        self.record_attempts(&tx, order, provider_raw, new_status)
            .await?;
        let pilot = order.routing_pilot;
        if matches!(new_status, "paid" | "overpaid") {
            if let Some(fee) = verified_fee {
                self.record_verified_fee(&tx, order, fee).await?;
            } else if !pilot && order.provider == "near-intents" {
                self.record_fee(&tx, order).await?;
            }
        }
        let body = self
            .transfer_body(&tx, order.merchant_id, order.order_id)
            .await?;
        webhook::queue_event(&tx, order.order_id, &format!("order.{new_status}"), &body).await?;
        tx.commit().await?;
        tracing::info!(
            order_id = %order.order_id,
            status = new_status,
            "b2b order status changed"
        );
        Ok(())
    }

    async fn record_verified_fee(
        &self,
        tx: &tokio_postgres::Transaction<'_>,
        order: &AcceptedOrder,
        fee: &VerifiedFee,
    ) -> Result<()> {
        tx.execute(
            "INSERT INTO b2b_fee_ledger (merchant_id, order_id, asset, amount, captured_bps, recipient)
             SELECT $1, $2, $3, $4, $5, $6
             WHERE NOT EXISTS (SELECT 1 FROM b2b_fee_ledger WHERE order_id = $2)",
            &[&order.merchant_id, &order.order_id, &fee.asset, &fee.amount, &order.captured_bps, &fee.recipient],
        ).await?;
        Ok(())
    }

    async fn record_fee(
        &self,
        tx: &tokio_postgres::Transaction<'_>,
        order: &AcceptedOrder,
    ) -> Result<()> {
        let Some(recipient) = self.fee_recipient() else {
            return Ok(());
        };
        if order.captured_bps <= 0 {
            return Ok(());
        }
        let Some(amount) = bps_amount(&order.input_amount, order.captured_bps) else {
            tracing::warn!(
                order_id = %order.order_id,
                "b2b fee amount could not be computed"
            );
            return Ok(());
        };
        tx.execute(
            r#"
INSERT INTO b2b_fee_ledger
    (merchant_id, order_id, asset, amount, captured_bps, recipient)
SELECT $1, $2, input_asset, $3, $4, $5 FROM b2b_orders WHERE id = $2
"#,
            &[
                &order.merchant_id,
                &order.order_id,
                &amount,
                &order.captured_bps,
                &recipient,
            ],
        )
        .await?;
        Ok(())
    }

    async fn record_attempts(
        &self,
        tx: &tokio_postgres::Transaction<'_>,
        order: &AcceptedOrder,
        raw: &Value,
        status: &str,
    ) -> Result<()> {
        let details = raw.get("swapDetails").cloned().unwrap_or(Value::Null);
        let status = status.to_ascii_uppercase();
        let deposit_amount = details
            .get("depositedAmountFormatted")
            .or_else(|| details.get("amountInFormatted"))
            .and_then(Value::as_str)
            .unwrap_or(&order.input_amount);
        for hash in tx_hashes(&details, "originChainTxHashes") {
            tx.execute(
                r#"
INSERT INTO b2b_attempts
    (order_id, quote_id, kind, chain, tx_hash, amount, status)
VALUES ($1, $2, 'deposit', $3, $4, $5, $6)
ON CONFLICT (chain, tx_hash, kind) DO NOTHING
"#,
                &[
                    &order.order_id,
                    &order.quote_id,
                    &order.input_network,
                    &hash,
                    &deposit_amount,
                    &status,
                ],
            )
            .await?;
        }
        let delivery_amount = details
            .get("amountOutFormatted")
            .and_then(Value::as_str)
            .unwrap_or(&order.output_amount);
        for hash in tx_hashes(&details, "destinationChainTxHashes") {
            let inserted = tx
                .execute(
                    r#"
INSERT INTO b2b_attempts
    (order_id, quote_id, kind, chain, tx_hash, amount, status)
VALUES ($1, $2, 'delivery', $3, $4, $5, $6)
ON CONFLICT (chain, tx_hash, kind) DO NOTHING
"#,
                    &[
                        &order.order_id,
                        &order.quote_id,
                        &order.output_network,
                        &hash,
                        &delivery_amount,
                        &status,
                    ],
                )
                .await?;
            if order.routing_pilot && inserted == 0 {
                let saved = tx.query_one(
                    "SELECT order_id FROM b2b_attempts WHERE chain = $1 AND tx_hash = $2 AND kind = 'delivery'",
                    &[&order.output_network, &hash],
                ).await?;
                if saved.get::<_, Uuid>(0) != order.order_id {
                    return Err(Error::Conflict(
                        "TON payout is already attributed to another checkout".into(),
                    ));
                }
            }
        }
        if let Some(hash) = details
            .get("refundTxHash")
            .or_else(|| details.get("refundedTxHash"))
            .and_then(Value::as_str)
        {
            let amount = details
                .get("refundedAmountFormatted")
                .and_then(Value::as_str)
                .unwrap_or(&order.input_amount);
            tx.execute(
                r#"
INSERT INTO b2b_attempts
    (order_id, quote_id, kind, chain, tx_hash, amount, status)
VALUES ($1, $2, 'refund', $3, $4, $5, $6)
ON CONFLICT (chain, tx_hash, kind) DO NOTHING
"#,
                &[
                    &order.order_id,
                    &order.quote_id,
                    &order.input_network,
                    &hash,
                    &amount,
                    &status,
                ],
            )
            .await?;
        }
        Ok(())
    }
}

fn pilot_amount(quote: &Value, status: &Value, deposit: &str) -> Option<String> {
    let request = &quote["quoteRequest"];
    let observed = &status["quoteResponse"];
    if observed["quote"]["depositAddress"] != deposit
        || ![
            "originAsset",
            "destinationAsset",
            "recipient",
            "refundTo",
            "swapType",
        ]
        .iter()
        .all(|field| {
            request[field]
                .as_str()
                .is_some_and(|value| observed["quoteRequest"][field] == value)
        })
    {
        return None;
    }
    let actual = status["swapDetails"]["amountOut"]
        .as_str()?
        .parse::<u128>()
        .ok()?;
    let fixed = match request["swapType"].as_str()? {
        "EXACT_OUTPUT" => actual == quote["quote"]["amountOut"].as_str()?.parse::<u128>().ok()?,
        "EXACT_INPUT" => {
            actual
                >= quote["quote"]["minAmountOut"]
                    .as_str()?
                    .parse::<u128>()
                    .ok()?
        }
        _ => false,
    };
    if fixed && actual > 0 {
        crate::route_engine::atomic_to_decimal(&actual.to_string(), 9).ok()
    } else {
        None
    }
}

fn confirms_settlement(quote: &Value, status: &Value, deposit: &str) -> bool {
    let request = &quote["quoteRequest"];
    let reported_quote = &status["quoteResponse"];
    let same_field = |field: &str| {
        request[field]
            .as_str()
            .is_some_and(|value| reported_quote["quoteRequest"][field] == value)
    };
    same_field("destinationAsset")
        && same_field("recipient")
        && reported_quote["quote"]["depositAddress"] == deposit
        && quote["quote"]["amountOut"]
            .as_str()
            .is_some_and(|amount| status["swapDetails"]["amountOut"] == amount)
}

// A quote deadline cannot prove whether a deposit is still in flight. Keep
// observing issued addresses until delivery/refund, even after local cancellation.
fn next_order_status<'a>(current: &str, mapped: Option<&'a str>) -> Option<&'a str> {
    if mapped == Some("awaiting_deposit") && current != "awaiting_deposit" {
        return None; // Do not reopen a cancelled/failed/underpaid order on a stale pending response.
    }
    mapped.filter(|mapped| *mapped != current)
}

fn tx_hashes(details: &Value, key: &str) -> Vec<String> {
    details
        .get(key)
        .and_then(Value::as_array)
        .map(|hashes| {
            hashes
                .iter()
                .filter_map(|entry| {
                    entry
                        .get("hash")
                        .and_then(Value::as_str)
                        .or_else(|| entry.as_str())
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Map the provider's status vocabulary onto the B2B state machine.
fn map_provider_status(provider: &str, raw: &Value, input_amount: &str) -> Option<&'static str> {
    match provider.to_ascii_uppercase().as_str() {
        "PENDING_DEPOSIT" => Some("awaiting_deposit"),
        "KNOWN_DEPOSIT_TX" | "PROCESSING" => Some("processing"),
        "SUCCESS" => {
            let deposited = raw
                .get("swapDetails")
                .and_then(|details| {
                    details
                        .get("depositedAmountFormatted")
                        .or_else(|| details.get("amountInFormatted"))
                })
                .and_then(Value::as_str);
            if deposited.is_some_and(|deposited| decimal_greater(deposited, input_amount)) {
                Some("overpaid")
            } else {
                Some("paid")
            }
        }
        "INCOMPLETE_DEPOSIT" => Some("underpaid"),
        "REFUNDED" => Some("refunded"),
        "FAILED" => Some("failed"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pinned_settlement_requires_the_confirmed_token_recipient_and_atomic_amount() {
        let quote = json!({"quoteRequest":{"destinationAsset":"near-native","recipient":"receiver.near"},
            "quote":{"depositAddress":"fixture-deposit","amountOut":"123456789012345678901234"}});
        let mut status = json!({"quoteResponse":quote.clone(),"swapDetails":{"amountOut":"123456789012345678901234"}});
        assert!(confirms_settlement(&quote, &status, "fixture-deposit"));
        status["swapDetails"]["amountOut"] = json!("123456789012345678901233");
        assert!(!confirms_settlement(&quote, &status, "fixture-deposit"));
        status["swapDetails"]["amountOut"] = json!("123456789012345678901234");
        status["quoteResponse"]["quoteRequest"]["destinationAsset"] = json!("near-wrapped");
        assert!(!confirms_settlement(&quote, &status, "fixture-deposit"));
    }
    #[test]
    fn release_regression_pending_deposits_remain_observable_after_quote_expiry() {
        assert_eq!(
            next_order_status("awaiting_deposit", Some("awaiting_deposit")),
            None
        );
        assert_eq!(
            next_order_status("awaiting_deposit", Some("paid")),
            Some("paid")
        );
        assert_eq!(next_order_status("processing", Some("processing")), None);
    }

    #[test]
    fn release_regression_late_delivery_and_refunds_remain_observable() {
        for current in ["cancelled", "expired", "failed", "underpaid"] {
            assert_eq!(next_order_status(current, Some("awaiting_deposit")), None);
            assert_eq!(next_order_status(current, Some("paid")), Some("paid"));
            assert_eq!(
                next_order_status(current, Some("refunded")),
                Some("refunded")
            );
        }
    }

    #[test]
    fn provider_statuses_follow_the_state_machine() {
        let raw = json!({});
        assert_eq!(
            map_provider_status("PENDING_DEPOSIT", &raw, "10"),
            Some("awaiting_deposit")
        );
        assert_eq!(
            map_provider_status("KNOWN_DEPOSIT_TX", &raw, "10"),
            Some("processing")
        );
        assert_eq!(map_provider_status("SUCCESS", &raw, "10"), Some("paid"));
        assert_eq!(
            map_provider_status("INCOMPLETE_DEPOSIT", &raw, "10"),
            Some("underpaid")
        );
        assert_eq!(
            map_provider_status("REFUNDED", &raw, "10"),
            Some("refunded")
        );
        assert_eq!(map_provider_status("FAILED", &raw, "10"), Some("failed"));
        assert_eq!(map_provider_status("UNKNOWN", &raw, "10"), None);
    }

    #[test]
    fn underpaid_never_becomes_paid() {
        let raw = json!({});
        assert_ne!(
            map_provider_status("INCOMPLETE_DEPOSIT", &raw, "10"),
            Some("paid")
        );
    }

    #[test]
    fn overpayment_is_reported_without_losing_delivery() {
        let raw = json!({"swapDetails": {"depositedAmountFormatted": "11"}});
        assert_eq!(map_provider_status("SUCCESS", &raw, "10"), Some("overpaid"));
    }

    #[test]
    fn tx_hash_extraction_accepts_objects_and_strings() {
        let details = json!({"originChainTxHashes": [{"hash": "0xabc"}, "0xdef"]});
        assert_eq!(
            tx_hashes(&details, "originChainTxHashes"),
            ["0xabc", "0xdef"]
        );
    }
}
