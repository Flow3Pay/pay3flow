use super::{
    super::{
        error::{invalid, Result},
        model::{Evidence, Leg},
        repo, Service,
    },
    number,
};
use chrono::{TimeZone, Utc};
use serde_json::{json, Value};
const FIELDS:&str="id now status aborted balance_delta total_fees account_addr in_message{id src dst value bounce bounced} credit{credit} compute{success exit_code skipped_reason} action{success result_code} bounce{bounce_type}";
pub(crate) fn receipt(transaction: &Value, leg: &Leg) -> Result<Evidence> {
    let message = &transaction["in_message"];
    if message["src"].as_str() != Some(&leg.sender)
        || message["dst"].as_str() != Some(&leg.recipient)
        || transaction["account_addr"].as_str() != Some(&leg.recipient)
        || number(&message["value"])? != super::super::amount::integer(&leg.transfer_amount)?
    {
        return Err(invalid("EVER receiving message differs from booked leg"));
    }
    let success = message["bounced"] != true
        && transaction["aborted"] != true
        && transaction["bounce"].is_null()
        && transaction["compute"]["success"].as_bool() == Some(true)
        && [Some(0), Some(1)].contains(&transaction["compute"]["exit_code"].as_i64())
        && (transaction["action"].is_null() || transaction["action"]["success"] == true);
    // Net delivery is the actual recipient balance increase, including receiving-chain costs.
    if success
        && number(&transaction["balance_delta"])? != super::super::amount::integer(&leg.amount)?
    {
        return Err(invalid(
            "EVER net delivery differs; receiving-chain costs require review",
        ));
    }
    let identity = message["id"]
        .as_str()
        .ok_or_else(|| invalid("missing EVER message identity"))?;
    let at = Utc
        .timestamp_opt(
            transaction["now"]
                .as_i64()
                .ok_or_else(|| invalid("missing EVER inclusion time"))?,
            0,
        )
        .single()
        .ok_or_else(|| invalid("invalid EVER time"))?;
    Ok(Evidence {
        chain: "everscale".into(),
        identity: identity.into(),
        leg: leg.clone(),
        included_at: at,
        canonical: true,
        finalized: transaction["status"] == 3,
        successful: success,
        raw: transaction.clone(),
    })
}
impl Service {
    /// Account state for any Everscale address, read through the agreeing
    /// GraphQL pair. Callers check `acc_type` themselves because activity means
    /// something different to the desk observer than to a customer's wallet.
    pub(crate) async fn ever_account(&self, address: &str) -> Result<Value> {
        let data = self
            .ever_agree(
                "query($address:String!){accounts(filter:{id:{eq:$address}},limit:1){id balance acc_type}}",
                json!({"address": address}),
            )
            .await?;
        data["accounts"]
            .as_array()
            .and_then(|accounts| accounts.first())
            .cloned()
            .ok_or_else(|| invalid("Everscale wallet account is missing"))
    }
    pub(crate) async fn everscale_evidence(
        &self,
        reference: &str,
        leg: &Leg,
    ) -> Result<Option<Evidence>> {
        if reference.len() != 64 || !reference.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(invalid("invalid EVER transaction hash"));
        }
        let query = format!(
            "query($id:String!){{transactions(filter:{{id:{{eq:$id}}}},limit:1){{{FIELDS}}}}}"
        );
        let data = self.ever_agree(&query, json!({"id":reference})).await?;
        let Some(transaction) = data["transactions"].as_array().and_then(|a| a.first()) else {
            return Ok(None);
        };
        if transaction["account_addr"].as_str() == Some(&leg.recipient) {
            return receipt(transaction, leg).map(Some);
        }
        if transaction["account_addr"].as_str() != Some(&leg.sender) {
            return Err(invalid("EVER reference is not a participant transaction"));
        }
        let messages=self.ever_agree("query($id:String!){transactions(filter:{id:{eq:$id}},limit:1){out_messages{id src dst value bounced}}}",json!({"id":reference})).await?;
        let candidates: Vec<_> = messages["transactions"][0]["out_messages"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|m| {
                m["src"].as_str() == Some(&leg.sender)
                    && m["dst"].as_str() == Some(&leg.recipient)
                    && number(&m["value"]).ok()
                        == super::super::amount::integer(&leg.transfer_amount).ok()
            })
            .collect();
        if candidates.len() != 1 {
            return Err(invalid("EVER outgoing message missing or ambiguous"));
        }
        let message = candidates[0]["id"]
            .as_str()
            .ok_or_else(|| invalid("missing EVER outgoing message ID"))?;
        let query = format!(
            "query($id:String!){{transactions(filter:{{in_msg:{{eq:$id}}}},limit:2){{{FIELDS}}}}}"
        );
        let receiving = self.ever_agree(&query, json!({"id":message})).await?;
        let rows = receiving["transactions"]
            .as_array()
            .ok_or_else(|| invalid("missing EVER receiving transactions"))?;
        if rows.len() > 1 {
            return Err(invalid("ambiguous EVER receiving evidence"));
        }
        rows.first().map(|tx| receipt(tx, leg)).transpose()
    }
    pub(crate) async fn locate_everscale(
        &self,
        leg: &Leg,
        instructions: &Value,
    ) -> Result<Option<(String, String)>> {
        let discover = leg.sender.is_empty() && instructions["qr_deposit"] == true;
        let at = chrono::DateTime::parse_from_rfc3339(
            instructions["prepared_at"]
                .as_str()
                .ok_or_else(|| invalid("missing handoff time"))?,
        )
        .map_err(|_| invalid("invalid handoff time"))?
        .timestamp()
            + 1;
        let query=format!("query($address:String!,$after:Float!){{transactions(filter:{{account_addr:{{eq:$address}},now:{{ge:$after}}}},orderBy:[{{path:\"now\",direction:ASC}}],limit:100){{{FIELDS}}}}}");
        let rows = self
            .ever_agree(&query, json!({"address":leg.recipient,"after":at}))
            .await?;
        let candidates: Vec<_> = rows["transactions"]
            .as_array()
            .ok_or_else(|| invalid("missing EVER transaction list"))?
            .iter()
            .filter(|tx| {
                (discover || tx["in_message"]["src"].as_str() == Some(&leg.sender))
                    && tx["in_message"]["dst"].as_str() == Some(&leg.recipient)
                    && number(&tx["in_message"]["value"]).ok()
                        == super::super::amount::integer(&leg.transfer_amount).ok()
            })
            .collect();
        if candidates.len() == 1 {
            let tx = candidates[0];
            Ok(tx["id"]
                .as_str()
                .zip(tx["in_message"]["src"].as_str())
                .map(|(id, sender)| (id.to_owned(), sender.to_owned())))
        } else {
            Ok(None)
        }
    }
    /// A fresh, expired QR wallet may contain a smaller transfer. Only a
    /// single unambiguous finalized receipt can establish its return address.
    pub(crate) async fn short_ever_deposit(&self, leg: &Leg) -> Result<Option<Evidence>> {
        let query=format!("query($address:String!){{transactions(filter:{{account_addr:{{eq:$address}}}},limit:2){{{FIELDS}}}}}");
        let data = self
            .ever_agree(&query, json!({"address":leg.recipient}))
            .await?;
        let rows = data["transactions"]
            .as_array()
            .ok_or_else(|| invalid("missing EVER transactions"))?;
        let [tx] = rows.as_slice() else {
            return Ok(None);
        };
        let message = &tx["in_message"];
        let sender = message["src"]
            .as_str()
            .ok_or_else(|| invalid("missing QR sender"))?;
        let value = number(&message["value"])?;
        if (!leg.sender.is_empty() && leg.sender != sender)
            || value >= super::super::amount::integer(&leg.transfer_amount)?
        {
            return Ok(None);
        }
        let credit = number(&tx["balance_delta"])?.min(value);
        let amount = super::super::temp_settle::ever_refundable(credit)?;
        let actual = Leg {
            sender: sender.into(),
            amount: amount.to_string(),
            transfer_amount: value.to_string(),
            ..leg.clone()
        };
        let proof = deal_receipt(tx, &actual)?;
        if !proof.finalized || !proof.successful {
            return Err(invalid("short EVER deposit pending finality"));
        }
        Ok(Some(proof))
    }

    pub(crate) async fn everscale_scan(
        &self,
    ) -> Result<(Value, String, chrono::DateTime<Utc>, u64)> {
        let data=self.ever_agree("query{blocks(filter:{workchain_id:{eq:-1}},orderBy:[{path:\"seq_no\",direction:DESC}],limit:1){id seq_no gen_utime global_id}}",json!({})).await?;
        let block = data["blocks"]
            .as_array()
            .and_then(|a| a.first())
            .ok_or_else(|| invalid("missing Everscale masterchain head"))?;
        if block["global_id"].as_i64() != Some(self.cfg.everscale_global_id) {
            return Err(invalid("wrong Everscale network identity"));
        }
        let at = Utc
            .timestamp_opt(
                block["gen_utime"]
                    .as_i64()
                    .ok_or_else(|| invalid("missing masterchain time"))?,
                0,
            )
            .single()
            .ok_or_else(|| invalid("invalid masterchain time"))?;
        let lag = u64::try_from((Utc::now() - at).num_seconds().max(0))
            .map_err(|_| invalid("Everscale lag overflow"))?;
        if lag > self.cfg.everscale_lag_seconds {
            return Err(invalid("Everscale observer exceeds lag limit"));
        }
        let account = self.ever_account(&self.cfg.ever_wallet).await?;
        if account["acc_type"] != 1 {
            return Err(invalid("desk EVER wallet inactive"));
        }
        let seq = block["seq_no"]
            .as_u64()
            .ok_or_else(|| invalid("missing masterchain sequence"))?;
        let client = self.pool.get().await?;
        let previous: Value = repo::chain::everscale_checkpoint(&client).await?;
        let start = previous["next_seq"]
            .as_u64()
            .unwrap_or(seq.saturating_sub(1));
        let end = previous["end_seq"]
            .as_u64()
            .unwrap_or((start + 16).min(seq + 1));
        let mut cursor = previous["cursor"].as_str().map(str::to_string);
        let mut pages = 0;
        loop {
            let query="query($start:Int!,$end:Int!,$after:String){blockchain{transactions(master_seq_no_range:{start:$start,end:$end},workchain:0,archive:true,first:100,after:$after){edges{cursor node{id now}}pageInfo{endCursor hasNextPage}}}}";
            let page = self
                .ever_agree(query, json!({"start":start,"end":end,"after":cursor}))
                .await?;
            let info = &page["blockchain"]["transactions"]["pageInfo"];
            if info["hasNextPage"] == false {
                cursor = None;
                break;
            }
            let next = info["endCursor"]
                .as_str()
                .ok_or_else(|| invalid("missing Everscale pagination cursor"))?;
            if cursor.as_deref() == Some(next) {
                return Err(invalid("Everscale pagination stalled"));
            }
            cursor = Some(next.into());
            pages += 1;
            if pages >= 10 {
                break;
            }
        }
        let next_seq = if cursor.is_none() { end } else { start };
        if next_seq <= seq {
            repo::chain::save_everscale_checkpoint(&client,&json!({"next_seq":next_seq,"cursor":cursor,"end_seq":if cursor.is_some(){Some(end)}else{None}})).await?;
            return Err(invalid("Everscale complete scan has not reached head"));
        }
        Ok((
            json!({"next_seq":next_seq,"cursor":cursor,"hash":block["id"],"timestamp":at}),
            number(&account["balance"])?.to_string(),
            at,
            lag,
        ))
    }
    /// P2P counterparties choose their own fee top-up, so the recipient balance
    /// increase may exceed the booked amount; anything less indicates a real shortfall.
    pub(crate) async fn everscale_deal_evidence(
        &self,
        reference: &str,
        leg: &Leg,
    ) -> Result<Option<Evidence>> {
        if reference.len() != 64 || !reference.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(invalid("invalid EVER transaction hash"));
        }
        let query = format!(
            "query($id:String!){{transactions(filter:{{id:{{eq:$id}}}},limit:1){{{FIELDS}}}}}"
        );
        let data = self.ever_agree(&query, json!({"id":reference})).await?;
        let Some(transaction) = data["transactions"].as_array().and_then(|a| a.first()) else {
            return Ok(None);
        };
        if transaction["account_addr"].as_str() == Some(&leg.recipient) {
            return deal_receipt(transaction, leg).map(Some);
        }
        if transaction["account_addr"].as_str() != Some(&leg.sender) {
            return Err(invalid("EVER reference is not a participant transaction"));
        }
        let messages=self.ever_agree("query($id:String!){transactions(filter:{id:{eq:$id}},limit:1){out_messages{id src dst value bounced}}}",json!({"id":reference})).await?;
        let candidates: Vec<_> = messages["transactions"][0]["out_messages"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|m| {
                m["src"].as_str() == Some(&leg.sender)
                    && m["dst"].as_str() == Some(&leg.recipient)
                    && number(&m["value"]).ok()
                        == super::super::amount::integer(&leg.transfer_amount).ok()
            })
            .collect();
        if candidates.len() != 1 {
            return Err(invalid("EVER outgoing message missing or ambiguous"));
        }
        let message = candidates[0]["id"]
            .as_str()
            .ok_or_else(|| invalid("missing EVER outgoing message ID"))?;
        let query = format!(
            "query($id:String!){{transactions(filter:{{in_msg:{{eq:$id}}}},limit:2){{{FIELDS}}}}}"
        );
        let receiving = self.ever_agree(&query, json!({"id":message})).await?;
        let rows = receiving["transactions"]
            .as_array()
            .ok_or_else(|| invalid("missing EVER receiving transactions"))?;
        if rows.len() > 1 {
            return Err(invalid("ambiguous EVER receiving evidence"));
        }
        rows.first().map(|tx| deal_receipt(tx, leg)).transpose()
    }
}
fn deal_receipt(transaction: &Value, leg: &Leg) -> Result<Evidence> {
    let message = &transaction["in_message"];
    if message["src"].as_str() != Some(&leg.sender)
        || message["dst"].as_str() != Some(&leg.recipient)
        || transaction["account_addr"].as_str() != Some(&leg.recipient)
        || number(&message["value"])? != super::super::amount::integer(&leg.transfer_amount)?
    {
        return Err(invalid("EVER receiving message differs from booked leg"));
    }
    // A deal's `ever` temporary wallet holds no code until its first outgoing
    // message, so its deposit skips the compute phase (reason 0, no state). The
    // credit is still real and the balance delta proves it.
    let skipped = transaction["compute"]["skipped_reason"].as_i64() == Some(0)
        && transaction["compute"]["success"].is_null();
    // A skipped compute still reports the transaction as aborted, so the abort
    // flag alone cannot condemn a deposit whose value was credited.
    let success = message["bounced"] != true
        && transaction["bounce"].is_null()
        && (transaction["aborted"] != true || skipped)
        && (transaction["compute"]["success"].as_bool() == Some(true) || skipped)
        && (skipped || [Some(0), Some(1)].contains(&transaction["compute"]["exit_code"].as_i64()))
        && (transaction["action"].is_null() || transaction["action"]["success"] == true);
    if success
        && number(&transaction["balance_delta"])? < super::super::amount::integer(&leg.amount)?
    {
        return Err(invalid("EVER net delivery is below the booked amount"));
    }
    let identity = message["id"]
        .as_str()
        .ok_or_else(|| invalid("missing EVER message identity"))?;
    let at = Utc
        .timestamp_opt(
            transaction["now"]
                .as_i64()
                .ok_or_else(|| invalid("missing EVER inclusion time"))?,
            0,
        )
        .single()
        .ok_or_else(|| invalid("invalid EVER time"))?;
    Ok(Evidence {
        chain: "everscale".into(),
        identity: identity.into(),
        leg: leg.clone(),
        included_at: at,
        canonical: true,
        finalized: transaction["status"] == 3,
        successful: success,
        raw: transaction.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::deal_receipt;
    use crate::otc::model::Leg;
    use serde_json::{json, Value};

    fn leg() -> Leg {
        Leg {
            chain: "everscale".into(),
            amount: "10000000000".into(),
            transfer_amount: "10050000000".into(),
            sender: format!("0:{}", "11".repeat(32)),
            recipient: format!("0:{}", "22".repeat(32)),
        }
    }

    /// A deposit into a temporary wallet that holds no code yet: the compute
    /// phase is skipped, but the value is credited and the booked net arrives.
    fn credit() -> Value {
        let leg = leg();
        json!({
            "id": "receiving-tx",
            "now": 1600,
            "status": 3,
            "account_addr": leg.recipient,
            "aborted": true,
            "balance_delta": "10049998000",
            "total_fees": "2000",
            "in_message": {
                "id": "receiving-message",
                "src": leg.sender,
                "dst": leg.recipient,
                "value": leg.transfer_amount,
                "bounced": false
            },
            "compute": {"success": null, "exit_code": null, "skipped_reason": 0},
            "action": null,
            "bounce": null
        })
    }

    #[test]
    fn a_deposit_to_an_undeployed_temp_wallet_is_still_delivered() {
        let leg = leg();
        let evidence = deal_receipt(&credit(), &leg).unwrap();
        assert!(evidence.successful);
        assert!(evidence.finalized);
    }

    #[test]
    fn a_skipped_compute_does_not_excuse_a_bounce_or_a_shortfall() {
        let leg = leg();
        let mut bounced = credit();
        bounced["in_message"]["bounce"] = json!(true);
        bounced["balance_delta"] = json!("0");
        bounced["bounce"] = json!({"bounce_type": 2});
        assert!(!deal_receipt(&bounced, &leg).unwrap().successful);
        let mut short = credit();
        short["balance_delta"] = json!("9999999999");
        assert!(deal_receipt(&short, &leg).is_err());
    }
}
