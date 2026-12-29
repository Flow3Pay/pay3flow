//! Read-only proof of a native TON payment to the quoted recipient.

use std::time::Duration;

use anyhow::{bail, Context, Result};
use reqwest::{Client, Url};
use serde_json::Value;

use crate::route_engine::decimal_to_atomic;
use pay3flow_wallets::canonical_ton_address;

#[derive(Clone)]
pub(super) struct TonProof {
    client: Client,
    origin: Url,
    key: Option<String>,
}

impl TonProof {
    pub fn new(origin: &str, key: Option<String>, test: bool) -> Result<Self> {
        let origin = Url::parse(origin)?;
        let allowed = if test {
            origin.scheme() == "http" && origin.host_str() == Some("127.0.0.1")
        } else {
            origin.scheme() == "https"
        };
        if !allowed
            || origin.path() != "/"
            || origin.query().is_some()
            || origin.fragment().is_some()
            || !origin.username().is_empty()
            || origin.password().is_some()
        {
            bail!("invalid TON proof origin");
        }
        let client = Client::builder()
            .timeout(Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        Ok(Self {
            client,
            origin,
            key,
        })
    }

    pub async fn payout(
        &self,
        hash: &str,
        recipient: &str,
        amount: &str,
    ) -> Result<Option<String>> {
        let recipient = canonical_ton_address(recipient).context("invalid TON recipient")?;
        let amount = decimal_to_atomic(amount, Some(9))?.parse::<u128>()?;
        let response = self
            .read("api/v3/transactions", &[("hash", hash), ("limit", "3")])
            .await?;
        if let Some(hash) = received(&response, &recipient, amount) {
            return Ok(Some(hash));
        }
        let messages = response["transactions"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|tx| tx["out_msgs"].as_array().into_iter().flatten());
        for message in messages
            .filter(|msg| matches_payment(msg, &recipient, amount))
            .take(3)
        {
            let Some(message_hash) = message["hash"].as_str() else {
                continue;
            };
            let response = self
                .read(
                    "api/v3/transactionsByMessage",
                    &[
                        ("msg_hash", message_hash),
                        ("direction", "in"),
                        ("limit", "3"),
                    ],
                )
                .await?;
            if let Some(hash) = received(&response, &recipient, amount) {
                return Ok(Some(hash));
            }
        }
        // Some providers return a message hash directly.
        if response["transactions"]
            .as_array()
            .is_some_and(Vec::is_empty)
        {
            let response = self
                .read(
                    "api/v3/transactionsByMessage",
                    &[("msg_hash", hash), ("direction", "in"), ("limit", "3")],
                )
                .await?;
            return Ok(received(&response, &recipient, amount));
        }
        Ok(None)
    }

    async fn read(&self, path: &str, query: &[(&str, &str)]) -> Result<Value> {
        let mut request = self.client.get(self.origin.join(path)?).query(query);
        if let Some(key) = &self.key {
            request = request.header("X-API-Key", key);
        }
        Ok(request.send().await?.error_for_status()?.json().await?)
    }
}

fn matches_payment(message: &Value, recipient: &str, amount: u128) -> bool {
    message["destination"]
        .as_str()
        .and_then(canonical_ton_address)
        .as_deref()
        == Some(recipient)
        && message["source"]
            .as_str()
            .and_then(canonical_ton_address)
            .is_some()
        && message["bounced"].as_bool() == Some(false)
        && message["value"]
            .as_str()
            .and_then(|value| value.parse::<u128>().ok())
            == Some(amount)
}

fn received(response: &Value, recipient: &str, amount: u128) -> Option<String> {
    response["transactions"].as_array()?.iter().find_map(|tx| {
        let credited = tx["account"]
            .as_str()
            .and_then(canonical_ton_address)
            .as_deref()
            == Some(recipient)
            && tx["emulated"].as_bool() != Some(true)
            && tx["description"]["aborted"].as_bool() == Some(false)
            && matches_payment(&tx["in_msg"], recipient, amount);
        credited
            .then(|| tx["hash"].as_str().map(str::to_owned))
            .flatten()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_a_successful_payment_to_the_bound_account_counts() {
        let recipient = format!("0:{}", "ab".repeat(32));
        let mut response = json!({"transactions":[{
            "hash":"matched",
            "account":recipient,
            "description":{"aborted":false},
            "in_msg":{"destination":recipient,"source":format!("0:{}", "bc".repeat(32)),"value":"2000000000","bounced":false}
        }]});
        assert_eq!(
            received(&response, &recipient, 2_000_000_000).as_deref(),
            Some("matched")
        );
        assert_eq!(received(&response, &recipient, 3_000_000_000), None);
        response["transactions"][0]["in_msg"]["bounced"] = json!(true);
        assert_eq!(received(&response, &recipient, 2_000_000_000), None);
    }
}
