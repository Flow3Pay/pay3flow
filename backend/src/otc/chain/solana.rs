//! Solana direct settlement readers.
//!
//! A transfer is credited only when a finalized transaction contains exactly one
//! `transferChecked` of the booked mint, amount and owner pair. Two independent
//! RPCs must agree on the frozen transaction core.
use super::{
    super::{
        error::{invalid, Result},
        model::{Evidence, Leg},
        Service,
    },
    number,
};
use chrono::{TimeZone, Utc};
use serde_json::{json, Value};
use solana_pubkey::Pubkey;
use spl_associated_token_account_interface::address::get_associated_token_address;
use std::str::FromStr;

pub(crate) fn reference_valid(reference: &str) -> bool {
    bs58::decode(reference)
        .into_vec()
        .is_ok_and(|bytes| bytes.len() == 64)
}

pub(crate) fn call(leg: &Leg, mint: &str) -> Value {
    json!({
        "family": "solana",
        "mint": mint,
        "from": leg.sender,
        "to": leg.recipient,
        "amount": leg.transfer_amount,
        "decimals": 6,
    })
}

fn account_key(value: &Value) -> Option<&str> {
    value.as_str().or_else(|| value["pubkey"].as_str())
}

fn transfer(tx: &Value, leg: &Leg, mint: &str) -> Result<Value> {
    let message = &tx["transaction"]["message"];
    let keys: Vec<&str> = message["accountKeys"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(account_key)
        .collect();
    let post = tx["meta"]["postTokenBalances"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let instructions = message["instructions"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let failed_destination = if !tx["meta"]["err"].is_null() {
        // A failed transaction can roll back creation of the recipient ATA.
        let recipient =
            Pubkey::from_str(&leg.recipient).map_err(|_| invalid("invalid recipient"))?;
        let mint = Pubkey::from_str(mint).map_err(|_| invalid("invalid SPL token mint"))?;
        Some(get_associated_token_address(&recipient, &mint).to_string())
    } else {
        None
    };
    let mut matches = Vec::new();
    for instruction in instructions {
        if instruction["program"].as_str() != Some("spl-token")
            || instruction["parsed"]["type"].as_str() != Some("transferChecked")
        {
            continue;
        }
        let parsed = &instruction["parsed"]["info"];
        if parsed["authority"].as_str() != Some(&leg.sender)
            || parsed["mint"].as_str() != Some(mint)
        {
            continue;
        }
        let amount = parsed["tokenAmount"]["amount"]
            .as_str()
            .or_else(|| parsed["amount"].as_str());
        if amount != Some(&leg.transfer_amount) {
            continue;
        }
        let Some(destination) = parsed["destination"].as_str() else {
            continue;
        };
        let Some(index) = keys.iter().position(|key| *key == destination) else {
            continue;
        };
        let owner = post
            .iter()
            .find(|balance| {
                balance["accountIndex"].as_u64() == Some(index as u64)
                    && balance["mint"].as_str() == Some(mint)
            })
            .and_then(|balance| balance["owner"].as_str());
        if owner != Some(&leg.recipient) && failed_destination.as_deref() != Some(destination) {
            continue;
        }
        matches.push(json!({
            "sender": leg.sender,
            "recipient": leg.recipient,
            "destination": destination,
            "mint": mint,
            "amount": amount,
        }));
    }
    if matches.len() != 1 {
        return Err(invalid(
            "exact SPL transferChecked evidence missing or ambiguous",
        ));
    }
    Ok(matches.remove(0))
}

fn observed(
    tx: &Value,
    slot: u128,
    block_time: i64,
    leg: &Leg,
    mint: &str,
    signature: &str,
) -> Result<Evidence> {
    let transfer = transfer(tx, leg, mint)?;
    let failed = !tx["meta"]["err"].is_null();
    Ok(Evidence {
        chain: "solana".into(),
        identity: signature.to_string(),
        leg: leg.clone(),
        included_at: Utc
            .timestamp_opt(block_time, 0)
            .single()
            .ok_or_else(|| invalid("invalid Solana block time"))?,
        canonical: true,
        finalized: true,
        successful: !failed,
        raw: json!({
            "provider": "solana",
            "slot": slot,
            "block_time": block_time,
            "transaction": tx,
            "transfer": transfer,
        }),
    })
}

fn core(evidence: &Evidence) -> Value {
    json!({
        "identity": evidence.identity,
        "included_at": evidence.included_at,
        "successful": evidence.successful,
        "slot": evidence.raw["slot"],
        "transfer": evidence.raw["transfer"],
    })
}

impl Service {
    pub(crate) async fn solana_read(
        &self,
        endpoint: &str,
        method: &str,
        params: Value,
    ) -> Result<Value> {
        let body: Value = self
            .http
            .post(endpoint)
            .json(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        if body.get("error").is_some() || body.get("result").is_none() {
            tracing::warn!(endpoint, method, params=%params, body=%body, "otc.chain.solana_rpc_failed");
            return Err(invalid("Solana RPC failed"));
        }
        Ok(body["result"].clone())
    }

    /// Reads an SPL token balance from the first RPC that answers, summing the
    /// finalized ATA balances the owner holds for this mint.
    pub(crate) async fn solana_token_balance(
        &self,
        endpoints: &[String],
        owner: &str,
        mint: &str,
    ) -> Result<u128> {
        Pubkey::from_str(owner).map_err(|_| invalid("invalid SPL token owner"))?;
        Pubkey::from_str(mint).map_err(|_| invalid("invalid SPL token mint"))?;
        if endpoints.is_empty() {
            return Err(invalid("no Solana endpoint configured for balance reads"));
        }
        let mut last = None;
        for endpoint in endpoints.iter().take(2) {
            match self
                .solana_read(
                    endpoint,
                    "getTokenAccountsByOwner",
                    json!([owner, {"mint": mint}, {"encoding": "jsonParsed", "commitment": "finalized"}]),
                )
                .await
            {
                Ok(value) => {
                    let mut total = 0u128;
                    let accounts = value["value"].as_array()
                        .ok_or_else(|| invalid("Solana token accounts missing"))?;
                    for account in accounts {
                        let amount = &account["account"]["data"]["parsed"]["info"]["tokenAmount"]["amount"];
                        total = total.checked_add(amount.as_str().and_then(|n| n.parse().ok())
                            .ok_or_else(|| invalid("malformed Solana token balance"))?)
                            .ok_or_else(|| invalid("Solana token balance overflow"))?;
                    }
                    return Ok(total);
                }
                Err(error) => last = Some(error),
            }
        }
        Err(last.unwrap_or_else(|| invalid("Solana balance read failed")))
    }

    /// Broadcasts a serialized Solana transaction. Returns the signature.
    pub(crate) async fn solana_send_transaction(
        &self,
        endpoints: &[String],
        signed_tx: &[u8],
    ) -> Result<String> {
        use base64::Engine;
        let encoded = base64::engine::general_purpose::STANDARD.encode(signed_tx);
        let mut last = None;
        for endpoint in endpoints.iter().take(2) {
            match self
                .solana_read(
                    endpoint,
                    "sendTransaction",
                    json!([encoded, {"encoding": "base64", "preflightCommitment": "finalized"}]),
                )
                .await
            {
                Ok(value) => {
                    if let Some(sig) = value.as_str() {
                        return Ok(sig.to_string());
                    }
                    return Err(invalid("Solana sendTransaction returned no signature"));
                }
                Err(error) => last = Some(error),
            }
        }
        Err(last.unwrap_or_else(|| invalid("Solana broadcast failed")))
    }

    /// Fetches the latest finalized blockhash for signing.
    pub(crate) async fn solana_recent_blockhash(
        &self,
        endpoints: &[String],
    ) -> Result<([u8; 32], u64)> {
        let mut last = None;
        for endpoint in endpoints.iter().take(2) {
            match self
                .solana_read(
                    endpoint,
                    "getLatestBlockhash",
                    json!([{"commitment": "finalized"}]),
                )
                .await
            {
                Ok(value) => {
                    let hash_str = value["value"]["blockhash"]
                        .as_str()
                        .ok_or_else(|| invalid("Solana blockhash missing"))?;
                    let bytes = bs58::decode(hash_str)
                        .into_vec()
                        .map_err(|_| invalid("invalid Solana blockhash"))?;
                    if bytes.len() != 32 {
                        return Err(invalid("Solana blockhash has wrong length"));
                    }
                    let mut arr = [0u8; 32];
                    arr.copy_from_slice(&bytes);
                    let last_valid_height = value["value"]["lastValidBlockHeight"]
                        .as_u64()
                        .ok_or_else(|| invalid("Solana last valid block height is missing"))?;
                    return Ok((arr, last_valid_height));
                }
                Err(error) => last = Some(error),
            }
        }
        Err(last.unwrap_or_else(|| invalid("Solana blockhash fetch failed")))
    }

    /// Reads native SOL balance (in lamports).
    pub(crate) async fn solana_native_balance(
        &self,
        endpoints: &[String],
        owner: &str,
    ) -> Result<u128> {
        let mut last = None;
        for endpoint in endpoints.iter().take(2) {
            match self
                .solana_read(
                    endpoint,
                    "getBalance",
                    json!([owner, {"commitment": "finalized"}]),
                )
                .await
            {
                Ok(value) => {
                    let lamports = value["value"]
                        .as_u64()
                        .ok_or_else(|| invalid("Solana balance missing"))?;
                    return Ok(u128::from(lamports));
                }
                Err(error) => last = Some(error),
            }
        }
        Err(last.unwrap_or_else(|| invalid("Solana native balance read failed")))
    }

    /// Rent-exempt minimum for an account holding `bytes` of data. A deal wallet
    /// pays this rent when it creates the associated token account for a payout
    /// or a NEAR Intents deposit, so gas funding has to price it from the chain
    /// instead of assuming a fixed reserve.
    pub(crate) async fn solana_rent_exempt(
        &self,
        endpoints: &[String],
        bytes: usize,
    ) -> Result<u128> {
        let mut last = None;
        for endpoint in endpoints.iter().take(2) {
            match self
                .solana_read(
                    endpoint,
                    "getMinimumBalanceForRentExemption",
                    json!([bytes]),
                )
                .await
            {
                Ok(value) => {
                    let lamports = value
                        .as_u64()
                        .ok_or_else(|| invalid("Solana rent-exempt minimum is missing"))?;
                    return Ok(u128::from(lamports));
                }
                Err(error) => last = Some(error),
            }
        }
        Err(last.unwrap_or_else(|| invalid("Solana rent-exempt minimum read failed")))
    }

    /// `None` while the signature is unknown or unfinalized, `Some(true)` once
    /// it is confirmed without error, `Some(false)` when it is confirmed but
    /// reverted. Confirmation is read from chain state, never assumed.
    pub(crate) async fn solana_signature_confirmed(
        &self,
        endpoints: &[String],
        signature: &str,
    ) -> Result<Option<bool>> {
        let mut last = None;
        let mut pending = false;
        for endpoint in endpoints.iter().take(2) {
            match self
                .solana_read(
                    endpoint,
                    "getSignatureStatuses",
                    json!([[signature], {"searchTransactionHistory": true}]),
                )
                .await
            {
                Ok(value) => {
                    let status = value["value"]
                        .as_array()
                        .and_then(|statuses| statuses.first())
                        .cloned()
                        .unwrap_or(Value::Null);
                    if status["confirmationStatus"].as_str() == Some("finalized") {
                        if let Some(error) = status.get("err") {
                            return Ok(Some(error.is_null()));
                        }
                    }
                    pending = true;
                }
                Err(error) => last = Some(error),
            }
        }
        if pending {
            return Ok(None);
        }
        Err(last.unwrap_or_else(|| invalid("Solana signature status read failed")))
    }

    pub(crate) async fn solana_transaction_expired(
        &self,
        endpoints: &[String],
        signature: &str,
        last_valid_height: u64,
    ) -> Result<bool> {
        if endpoints.len() < 2 {
            return Err(invalid("two independent Solana endpoints required"));
        }
        for endpoint in endpoints.iter().take(2) {
            // Read the finalized height before checking history. An unknown
            // signature observed before expiry can still land in the meantime.
            let height = self
                .solana_read(
                    endpoint,
                    "getBlockHeight",
                    json!([{"commitment": "finalized"}]),
                )
                .await?;
            if !height
                .as_u64()
                .is_some_and(|height| height > last_valid_height)
            {
                return Ok(false);
            }
            let status = self
                .solana_read(
                    endpoint,
                    "getSignatureStatuses",
                    json!([[signature], {"searchTransactionHistory": true}]),
                )
                .await?;
            if !status["value"]
                .as_array()
                .and_then(|statuses| statuses.first())
                .is_some_and(Value::is_null)
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub(crate) async fn solana_sighting_expiry_height(
        &self,
        endpoints: &[String],
        included_slot: u64,
    ) -> Result<i64> {
        if endpoints.len() < 2 {
            return Err(invalid("two independent Solana endpoints required"));
        }
        let mut height = 0;
        for endpoint in endpoints.iter().take(2) {
            let current = self
                .solana_read(
                    endpoint,
                    "getBlockHeight",
                    json!([{
                        "commitment":"confirmed",
                        "minContextSlot":included_slot,
                    }]),
                )
                .await?;
            height = height.max(
                current
                    .as_i64()
                    .ok_or_else(|| invalid("invalid Solana block height"))?,
            );
        }
        // A normal recent blockhash was already in use at the observed slot.
        // Wait beyond its 150-block processing window before checking absence.
        height
            .checked_add(150)
            .ok_or_else(|| invalid("invalid Solana block height"))
    }

    pub(crate) async fn solana_evidence(
        &self,
        reference: &str,
        leg: &Leg,
        mint: &str,
        endpoints: &[String],
    ) -> Result<Option<Evidence>> {
        if !reference_valid(reference) {
            return Err(invalid("invalid Solana signature"));
        }
        if endpoints.len() < 2 {
            return Err(invalid("two independent Solana endpoints required"));
        }
        if !bs58::decode(mint)
            .into_vec()
            .is_ok_and(|bytes| bytes.len() == 32)
        {
            return Err(invalid("invalid SPL token mint"));
        }
        let mut readings = Vec::new();
        for endpoint in endpoints.iter().take(2) {
            let finalized_tx = self
                .solana_read(
                    endpoint,
                    "getTransaction",
                    json!([reference, {
                        "encoding": "jsonParsed",
                        "commitment": "finalized",
                        "maxSupportedTransactionVersion": 0,
                    }]),
                )
                .await?;
            let finalized = !finalized_tx.is_null();
            let tx = if finalized {
                finalized_tx
            } else {
                self.solana_read(
                    endpoint,
                    "getTransaction",
                    json!([reference, {
                        "encoding": "jsonParsed",
                        "commitment": "confirmed",
                        "maxSupportedTransactionVersion": 0,
                    }]),
                )
                .await?
            };
            if tx.is_null() {
                continue;
            }
            let signature = tx["transaction"]["signatures"][0]
                .as_str()
                .filter(|signature| *signature == reference)
                .ok_or_else(|| invalid("Solana transaction signature mismatch"))?;
            let slot = number(&tx["slot"])?;
            if finalized {
                let finalized_slot = number(
                    &self
                        .solana_read(endpoint, "getSlot", json!([{"commitment":"finalized"}]))
                        .await?,
                )?;
                if slot > finalized_slot {
                    return Err(invalid("Solana finalized slot is behind the receipt"));
                }
            }
            let block_time = tx["blockTime"]
                .as_i64()
                .ok_or_else(|| invalid("Solana block time is missing"))?;
            let mut evidence = observed(&tx, slot, block_time, leg, mint, signature)?;
            evidence.finalized = finalized;
            readings.push(evidence);
        }
        if readings.is_empty() {
            return Ok(None);
        }
        if readings.len() != 2 || core(&readings[0]) != core(&readings[1]) {
            return Err(invalid("independent Solana readings disagree"));
        }
        let mut first = readings.remove(0);
        first.finalized &= readings[0].finalized;
        Ok(Some(first))
    }

    pub(crate) async fn locate_solana(
        &self,
        leg: &Leg,
        instructions: &Value,
        endpoints: &[String],
    ) -> Result<Option<(String, String)>> {
        if endpoints.len() < 2 {
            return Err(invalid("two independent Solana endpoints required"));
        }
        for endpoint in endpoints.iter().take(2) {
            if let Some(deposit) = self.locate_solana_on(endpoint, leg, instructions).await? {
                return Ok(Some(deposit));
            }
        }
        Ok(None)
    }

    async fn locate_solana_on(
        &self,
        endpoint: &str,
        leg: &Leg,
        instructions: &Value,
    ) -> Result<Option<(String, String)>> {
        let discover = leg.sender.is_empty() && instructions["qr_deposit"] == true;
        let mint = instructions["call"]["mint"]
            .as_str()
            .or_else(|| instructions["call"]["contract"].as_str())
            .ok_or_else(|| invalid("deal token is missing"))?;
        let prepared_at = instructions["prepared_at"]
            .as_str()
            .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())
            .map(|value| value.timestamp())
            .unwrap_or(0);
        let mint_pk = Pubkey::from_str(mint).map_err(|_| invalid("invalid SPL token mint"))?;
        let recipient_pk =
            Pubkey::from_str(&leg.recipient).map_err(|_| invalid("invalid recipient"))?;
        let ata = get_associated_token_address(&recipient_pk, &mint_pk);
        let ata_str = ata.to_string();
        let sigs = self
            .solana_read(
                endpoint,
                "getSignaturesForAddress",
                json!([ata_str, {"limit": 20, "commitment": "confirmed"}]),
            )
            .await?;
        let mut references = Vec::new();
        for sig_info in sigs
            .as_array()
            .ok_or_else(|| invalid("missing Solana signatures"))?
        {
            let signature = match sig_info["signature"].as_str() {
                Some(value) if !value.is_empty() => value,
                _ => continue,
            };
            if let Some(block_time) = sig_info["blockTime"].as_i64() {
                if block_time < prepared_at {
                    continue;
                }
            }
            if !sig_info["err"].is_null() {
                continue;
            }
            let tx = self
                .solana_read(
                    endpoint,
                    "getTransaction",
                    json!([signature, {
                        "encoding": "jsonParsed",
                        "commitment": "confirmed",
                        "maxSupportedTransactionVersion": 0,
                    }]),
                )
                .await?;
            if tx.is_null() {
                return Err(invalid(
                    "a recent Solana deposit receipt is not yet readable",
                ));
            }
            let message = &tx["transaction"]["message"];
            let instructions_arr = message["instructions"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            for instruction in instructions_arr {
                if instruction["program"].as_str() != Some("spl-token") {
                    continue;
                }
                if instruction["parsed"]["type"].as_str() != Some("transferChecked") {
                    continue;
                }
                let info = &instruction["parsed"]["info"];
                let Some(sender) = info["authority"].as_str() else {
                    continue;
                };
                if !discover && sender != leg.sender {
                    continue;
                }
                if info["mint"].as_str() != Some(mint) {
                    continue;
                }
                if info["tokenAmount"]["amount"].as_str() != Some(&leg.transfer_amount) {
                    continue;
                }
                if info["destination"] != ata_str || !tx["meta"]["err"].is_null() {
                    continue;
                }
                references.push((signature.to_string(), sender.to_string()));
                break;
            }
        }
        references.sort();
        references.dedup();
        if references.len() > 1 {
            return Err(invalid("multiple Solana deposits match the attempt"));
        }
        Ok(references.pop())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leg() -> Leg {
        Leg {
            chain: "solana".into(),
            amount: "1000000".into(),
            transfer_amount: "1000000".into(),
            sender: "9WzDXwBbmkg8ZTbNMqUxvQRAyrZzDsGYdLVL9zYtAWWM".into(),
            recipient: "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v".into(),
        }
    }

    fn transaction() -> Value {
        let value = leg();
        json!({
            "slot": 42,
            "blockTime": 1_700_000_000,
            "meta": {
                "err": null,
                "postTokenBalances": [{
                    "accountIndex": 2,
                    "mint": "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB",
                    "owner": value.recipient,
                }],
            },
            "transaction": {
                "signatures": ["5".repeat(64)],
                "message": {
                    "accountKeys": [
                        {"pubkey": value.sender},
                        {"pubkey": "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"},
                        {"pubkey": "7YttLkHDoNj9wyDur5P8Qv7h8m8wZk7v8Y5Y5Y5Y5Y5Y"},
                    ],
                    "instructions": [{
                        "program": "spl-token",
                        "parsed": {
                            "type": "transferChecked",
                            "info": {
                                "authority": value.sender,
                                "destination": "7YttLkHDoNj9wyDur5P8Qv7h8m8wZk7v8Y5Y5Y5Y5Y5Y",
                                "mint": "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB",
                                "tokenAmount": {"amount": "1000000", "decimals": 6},
                            },
                        },
                    }],
                },
            },
        })
    }

    #[test]
    fn solana_requires_exactly_one_matching_checked_transfer() {
        let value = leg();
        let tx = transaction();
        assert!(observed(
            &tx,
            42,
            1_700_000_000,
            &value,
            "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB",
            &"5".repeat(64),
        )
        .is_ok());
        let mut wrong = tx.clone();
        wrong["transaction"]["message"]["instructions"][0]["parsed"]["info"]["tokenAmount"]
            ["amount"] = json!("999999");
        assert!(observed(
            &wrong,
            42,
            1_700_000_000,
            &value,
            "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB",
            &"5".repeat(64),
        )
        .is_err());
    }

    #[test]
    fn a_failed_ata_creation_can_still_prove_the_booked_transfer_failed() {
        let value = leg();
        let mint = "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB";
        let ata =
            get_associated_token_address(&value.recipient.parse().unwrap(), &mint.parse().unwrap());
        let mut tx = transaction();
        tx["meta"]["err"] = json!({"InstructionError":[0,"InsufficientFunds"]});
        tx["meta"]["postTokenBalances"] = json!([]);
        tx["transaction"]["message"]["accountKeys"][2]["pubkey"] = json!(ata.to_string());
        tx["transaction"]["message"]["instructions"][0]["parsed"]["info"]["destination"] =
            json!(ata.to_string());
        assert!(
            !observed(&tx, 42, 1_700_000_000, &value, mint, &"5".repeat(64))
                .unwrap()
                .successful
        );
        tx["meta"]["err"] = Value::Null;
        assert!(observed(&tx, 42, 1_700_000_000, &value, mint, &"5".repeat(64)).is_err());
    }

    #[test]
    fn solana_references_are_64_byte_base58_signatures() {
        assert!(reference_valid(&bs58::encode([1u8; 64]).into_string()));
        assert!(!reference_valid(&bs58::encode([1u8; 32]).into_string()));
        assert!(!reference_valid("not-base58"));
    }

    #[test]
    fn solana_call_keeps_the_mint_identity() {
        let value = call(&leg(), "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB");
        assert_eq!(value["family"], "solana");
        assert_eq!(
            value["mint"],
            "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB"
        );
    }
}
