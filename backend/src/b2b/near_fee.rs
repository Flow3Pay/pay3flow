//! Reconcile 1Click fees against verifier transfer events tied to the swap intent.

use std::{collections::HashSet, time::Duration};

use anyhow::{bail, Context, Result};
use reqwest::{Client, Url};
use serde_json::{json, Value};

use crate::route_engine::atomic_to_decimal;

#[derive(Clone)]
pub(super) struct NearFees {
    http: Client,
    url: Url,
    key: Option<String>,
}

impl NearFees {
    pub fn new(origin: &str, key: Option<String>, test: bool) -> Result<Self> {
        let url = Url::parse(origin)?;
        let allowed = if test {
            url.scheme() == "http" && url.host_str() == Some("127.0.0.1")
        } else {
            url.scheme() == "https"
        };
        if !allowed
            || url.path() != "/"
            || url.query().is_some()
            || url.fragment().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            bail!("invalid B2B NEAR fee index origin");
        }
        let http = Client::builder()
            .timeout(Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        Ok(Self { http, url, key })
    }

    pub async fn read(&self, status: &Value, quote: &Value) -> Result<Option<(String, String)>> {
        let Some(fee) = quote.pointer("/quoteRequest/appFees/0") else {
            return Ok(None);
        };
        let recipient = fee["recipient"]
            .as_str()
            .context("missing quoted 1Click fee recipient")?;
        let token = quote["quoteRequest"]["originAsset"]
            .as_str()
            .context("missing fee asset")?;
        let details = &status["swapDetails"];
        let hashes = hash_list(&details["nearTxHashes"]);
        let intents = hash_list(&details["intentHashes"]);
        if hashes.is_empty() || intents.is_empty() {
            return Ok(None);
        }
        let mut request = self
            .http
            .post(self.url.join("v0/transactions")?)
            .json(&json!({"tx_hashes": hashes}));
        if let Some(key) = &self.key {
            request = request.bearer_auth(key);
        }
        let result: Value = request.send().await?.error_for_status()?.json().await?;
        let units = credited(&result, &hashes, &intents, recipient, token)?;
        if units == 0 {
            return Ok(None);
        }
        Ok(Some((
            recipient.into(),
            atomic_to_decimal(&units.to_string(), 6)?,
        )))
    }
}

fn hash_list(value: &Value) -> HashSet<&str> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .take(20)
        .collect()
}

fn credited(
    response: &Value,
    hashes: &HashSet<&str>,
    intents: &HashSet<&str>,
    recipient: &str,
    token: &str,
) -> Result<u128> {
    let transactions = response["transactions"]
        .as_array()
        .context("missing indexed NEAR transactions")?;
    let mut receipts = HashSet::new();
    let mut units = 0u128;
    for tx in transactions {
        if !tx["transaction"]["hash"]
            .as_str()
            .is_some_and(|hash| hashes.contains(hash))
        {
            continue;
        }
        for receipt in tx["receipts"].as_array().into_iter().flatten() {
            let hash = &receipt["receipt"];
            let outcome = &receipt["execution_outcome"]["outcome"];
            if hash["receiver_id"] != "intents.near"
                || outcome["status"]["SuccessValue"].is_null()
                || !hash["receipt_id"]
                    .as_str()
                    .is_some_and(|id| receipts.insert(id))
            {
                continue;
            }
            let events = outcome["logs"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|log| {
                    serde_json::from_str::<Value>(log.as_str()?.strip_prefix("EVENT_JSON:")?).ok()
                });
            for event in
                events.filter(|event| event["standard"] == "dip4" && event["event"] == "transfer")
            {
                for data in event["data"].as_array().into_iter().flatten() {
                    if data["receiver_id"] != recipient
                        || !data["intent_hash"]
                            .as_str()
                            .is_some_and(|hash| intents.contains(hash))
                    {
                        continue;
                    }
                    if let Some(amount) = data["tokens"][token].as_str() {
                        units = units
                            .checked_add(amount.parse()?)
                            .context("NEAR fee overflow")?;
                    }
                }
            }
        }
    }
    Ok(units)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn credits_only_a_verified_intent_for_the_listed_recipient_and_token() {
        let response = json!({"transactions":[{
            "transaction":{"hash":"tx"},
            "receipts":[{
                "receipt":{"receipt_id":"receipt","receiver_id":"intents.near"},
                "execution_outcome":{"outcome":{"status":{"SuccessValue":""},"logs":[
                    format!("EVENT_JSON:{}",json!({"standard":"dip4","event":"transfer","data":[
                        {"receiver_id":"fees.near","intent_hash":"swap","tokens":{"USDT":"250000"}},
                        {"receiver_id":"fees.near","intent_hash":"other","tokens":{"USDT":"500000"}},
                        {"receiver_id":"someone.near","intent_hash":"swap","tokens":{"USDT":"1000000"}}
                    ]}))
                ]}}
            }]
        }]});
        let hashes = HashSet::from(["tx"]);
        let intents = HashSet::from(["swap"]);
        assert_eq!(
            credited(&response, &hashes, &intents, "fees.near", "USDT").unwrap(),
            250000
        );
    }
}
