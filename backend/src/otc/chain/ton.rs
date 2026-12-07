//! TON direct settlement readers.
//!
//! The wallet returns the hash of the signed external message. The reader walks
//! the wallet -> jetton wallet -> recipient jetton wallet trace, checks the
//! exact jetton amount and owner pair, and only credits once the trace is older
//! than the finality window on two independent TonAPI endpoints.
use super::{
    super::{
        amount,
        error::{invalid, Result},
        model::{Evidence, Leg},
        wallet, Service,
    },
    number,
};
use base64::Engine;
use chrono::{TimeZone, Utc};
use serde_json::{json, Value};

const FINALITY_SECONDS: i64 = 300;

pub(crate) fn call(leg: &Leg, jetton: &str) -> Value {
    json!({
        "family": "ton",
        "jetton": jetton,
        "from": leg.sender,
        "to": leg.recipient,
        "amount": leg.transfer_amount,
        "decimals": 6,
    })
}

pub(crate) fn canonical_address(address: &str) -> Option<String> {
    if let Some((workchain, hash)) = address.split_once(':') {
        let workchain: i8 = workchain.parse().ok()?;
        if hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        return Some(format!("{workchain}:{}", hash.to_ascii_lowercase()));
    }
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let bytes = URL_SAFE_NO_PAD.decode(address).ok()?;
    if bytes.len() != 36 || !matches!(bytes[0], 0x11 | 0x51) {
        return None;
    }
    Some(format!("{}:{}", bytes[1] as i8, wallet::hex(&bytes[2..34])))
}

fn address(value: &Value) -> Option<&str> {
    value["address"].as_str()
}

fn decoded<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value["decoded_body"].get(key)
}

fn body_amount(value: &Value) -> Option<u128> {
    number(decoded(value, "amount")?).ok()
}

impl Service {
    /// TON has two HTTP dialects for the same chain data. TonAPI serves decoded
    /// traces at the host root; toncenter serves the same facts under `/api/v3`
    /// (and broadcasts under `/api/v2`). Either can back a configured endpoint,
    /// so the settlement paths dispatch per endpoint.
    fn is_toncenter(endpoint: &str) -> bool {
        endpoint.contains("toncenter")
    }

    fn ton_base(endpoint: &str) -> &str {
        endpoint.trim_end_matches('/')
    }

    fn toncents_receipt(tx: &Value) -> bool {
        tx["description"]["aborted"].as_bool() != Some(true)
            && tx["description"]["compute_ph"]["success"].as_bool() != Some(false)
            && tx["description"]["action"]["success"].as_bool() != Some(false)
    }

    async fn toncenter_balance(&self, endpoint: &str, owner: &str) -> Result<u128> {
        let body: Value = self
            .http
            .get(format!("{}/api/v3/accountStates", Self::ton_base(endpoint)))
            .query(&[("address", owner), ("include_boc", "false")])
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let Some(account) = body["accounts"]
            .as_array()
            .and_then(|accounts| accounts.first())
        else {
            return Ok(0);
        };
        number(&account["balance"]).map_err(|_| invalid("TON native balance is malformed"))
    }

    async fn toncenter_seqno(&self, endpoint: &str, owner: &str) -> Result<u32> {
        let body: Value = self
            .http
            .post(format!("{}/api/v3/runGetMethod", Self::ton_base(endpoint)))
            .json(&json!({"address": owner, "method": "seqno", "stack": []}))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        if body["exit_code"].as_i64() != Some(0) {
            return Ok(0);
        }
        let raw = body["stack"][0]["value"].as_str().unwrap_or("0");
        let parsed = match raw.strip_prefix("0x") {
            Some(hex) => u32::from_str_radix(hex, 16),
            None => raw.parse(),
        };
        Ok(parsed.unwrap_or(0))
    }

    async fn toncenter_jetton_wallet(
        &self,
        endpoint: &str,
        owner: &str,
        master: &str,
    ) -> Result<Option<String>> {
        let body: Value = self
            .http
            .get(format!(
                "{}/api/v3/jetton/wallets",
                Self::ton_base(endpoint)
            ))
            .query(&[
                ("owner_address", owner),
                ("jetton_address", master),
                ("limit", "1"),
            ])
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(body["jetton_wallets"]
            .as_array()
            .and_then(|wallets| wallets.first())
            .and_then(|wallet| wallet["address"].as_str())
            .and_then(canonical_address))
    }

    async fn toncenter_token_balance(
        &self,
        endpoint: &str,
        owner: &str,
        master: &str,
    ) -> Result<u128> {
        let body: Value = self
            .http
            .get(format!(
                "{}/api/v3/jetton/wallets",
                Self::ton_base(endpoint)
            ))
            .query(&[
                ("owner_address", owner),
                ("jetton_address", master),
                ("limit", "1"),
            ])
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let Some(wallet) = body["jetton_wallets"]
            .as_array()
            .and_then(|wallets| wallets.first())
        else {
            return Ok(0);
        };
        number(&wallet["balance"]).map_err(|_| invalid("TON jetton balance is malformed"))
    }

    async fn toncenter_send_boc(&self, endpoint: &str, boc: &str) -> Result<String> {
        let body: Value = self
            .http
            .post(format!("{}/api/v2/sendBoc", Self::ton_base(endpoint)))
            .json(&json!({"boc": boc}))
            .send()
            .await?
            .json()
            .await?;
        if body["ok"].as_bool() != Some(true) {
            tracing::warn!(body=%body, "otc.chain.ton_send_boc_rejected");
            let error = body["error"].as_str().unwrap_or("unknown rejection");
            return Err(invalid(&format!("TON sendBoc rejected: {error}")));
        }
        body["result"]["hash"]
            .as_str()
            .map(str::to_string)
            .filter(|hash| !hash.is_empty())
            .ok_or_else(|| invalid("TON sendBoc response has no message hash"))
    }

    async fn toncenter_transaction(&self, endpoint: &str, hash: &str) -> Result<Option<Value>> {
        let body: Value = self
            .http
            .get(format!(
                "{}/api/v3/transactionsByMessage",
                Self::ton_base(endpoint)
            ))
            .query(&[("msg_hash", hash), ("limit", "1")])
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(body["transactions"]
            .as_array()
            .and_then(|transactions| transactions.first())
            .cloned())
    }

    async fn toncenter_transfers(&self, endpoint: &str, hash: &str) -> Result<Vec<Value>> {
        let body: Value = self
            .http
            .get(format!(
                "{}/api/v3/jetton/transfers",
                Self::ton_base(endpoint)
            ))
            .query(&[("transaction_hash", hash), ("limit", "16")])
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(body["jetton_transfers"]
            .as_array()
            .cloned()
            .unwrap_or_default())
    }

    /// Confirms a jetton transfer through toncenter's indexed transfer list.
    /// That list exposes the owner, destination, amount and abort flag of the
    /// transfer the signed wallet transaction produced, which is exactly what
    /// the authorized leg asserts.
    async fn toncenter_observed(
        &self,
        endpoint: &str,
        reference: &str,
        leg: &Leg,
        master: &str,
    ) -> Result<Option<Evidence>> {
        let Some(tx) = self.toncenter_transaction(endpoint, reference).await? else {
            return Ok(None);
        };
        let sender =
            canonical_address(&leg.sender).ok_or_else(|| invalid("invalid TON sender address"))?;
        let recipient = canonical_address(&leg.recipient)
            .ok_or_else(|| invalid("invalid TON recipient address"))?;
        let expected = amount::integer(&leg.transfer_amount)?;
        let account = tx["account"].as_str().unwrap_or_default();
        if canonical_address(account).as_deref() != Some(sender.as_str()) {
            return Err(invalid("TON handoff is not a signed wallet transaction"));
        }
        let Some(hash) = tx["hash"].as_str() else {
            return Ok(None);
        };
        let transfers = self.toncenter_transfers(endpoint, hash).await?;
        let Some(transfer) = transfers.iter().find(|transfer| {
            let owner = transfer["source"].as_str().unwrap_or_default();
            let destination = transfer["destination"].as_str().unwrap_or_default();
            let amount = number(&transfer["amount"]).ok();
            let master_ok = transfer["jetton_master"]
                .as_str()
                .and_then(canonical_address)
                .is_some_and(|found| canonical_address(master).as_deref() == Some(found.as_str()));
            canonical_address(owner).as_deref() == Some(sender.as_str())
                && canonical_address(destination).as_deref() == Some(recipient.as_str())
                && amount == Some(expected)
                && master_ok
        }) else {
            return Ok(None);
        };
        if transfer["transaction_aborted"].as_bool() == Some(true) {
            return Err(invalid("TON jetton transfer was aborted"));
        }
        let included = tx["now"]
            .as_i64()
            .ok_or_else(|| invalid("TON time is missing"))?;
        let finalized = Utc::now().timestamp() - included >= FINALITY_SECONDS;
        Ok(Some(Evidence {
            chain: "ton".into(),
            identity: hash.to_string(),
            leg: leg.clone(),
            included_at: Utc
                .timestamp_opt(included, 0)
                .single()
                .ok_or_else(|| invalid("invalid TON trace time"))?,
            canonical: true,
            finalized,
            successful: Self::toncents_receipt(&tx),
            raw: json!({
                "provider": "toncenter",
                "wallet_transaction": tx,
                "transfer": transfer,
            }),
        }))
    }

    async fn ton_get(&self, endpoint: &str, path: &str) -> Result<Option<Value>> {
        let response = self
            .http
            .get(format!("{}{path}", endpoint.trim_end_matches('/')))
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        Ok(Some(response.error_for_status()?.json().await?))
    }

    /// Reads native TON balance (in nanoton) from the first TonAPI endpoint.
    pub(crate) async fn ton_native_balance(
        &self,
        endpoints: &[String],
        owner: &str,
    ) -> Result<u128> {
        let mut last = None;
        for endpoint in endpoints.iter().take(2) {
            if Self::is_toncenter(endpoint) {
                match self.toncenter_balance(endpoint, owner).await {
                    Ok(balance) => return Ok(balance),
                    Err(error) => {
                        last = Some(error);
                        continue;
                    }
                }
            }
            match self
                .ton_get(endpoint, &format!("/v2/accounts/{}", owner))
                .await
            {
                Ok(Some(account)) => {
                    let balance = number(&account["balance"])
                        .map_err(|_| invalid("TON native balance is malformed"))?;
                    return Ok(balance);
                }
                Ok(None) => return Ok(0),
                Err(error) => last = Some(error),
            }
        }
        Err(last.unwrap_or_else(|| invalid("no TON endpoint configured for native balance")))
    }

    /// Reads a jetton balance from the first TonAPI endpoint that answers.
    /// Falls back to reading the owner's jetton wallet directly when the
    /// account index has not caught up yet.
    /// Broadcasts a serialized TON external message (BoC). Returns the message hash.
    pub(crate) async fn ton_send_boc(&self, endpoints: &[String], boc: &[u8]) -> Result<String> {
        use base64::Engine;
        let encoded = base64::engine::general_purpose::STANDARD.encode(boc);
        let mut last = None;
        for endpoint in endpoints.iter().take(2) {
            if Self::is_toncenter(endpoint) {
                match self.toncenter_send_boc(endpoint, &encoded).await {
                    Ok(hash) => return Ok(hash),
                    Err(error) => {
                        last = Some(error);
                        continue;
                    }
                }
            }
            let url = format!("{}/v2/sendBoc", endpoint.trim_end_matches('/'));
            match self
                .http
                .post(&url)
                .json(&json!({"boc": encoded}))
                .send()
                .await
            {
                Ok(response) if response.status().is_success() => {
                    let body: Value = response.json().await?;
                    if let Some(hash) = body["hash"]
                        .as_str()
                        .or_else(|| body["message_hash"].as_str())
                    {
                        return Ok(hash.to_string());
                    }
                    return Err(invalid("TON sendBoc response has no message hash"));
                }
                Ok(response) => {
                    let status = response.status();
                    let body = response.text().await.unwrap_or_default();
                    last = Some(invalid(&format!(
                        "TON sendBoc rejected with HTTP {status}: {body}"
                    )));
                }
                Err(error) => last = Some(invalid(&format!("TON sendBoc failed: {error}"))),
            }
        }
        Err(last.unwrap_or_else(|| invalid("TON broadcast failed")))
    }

    /// Reads the wallet seqno for an account.
    pub(crate) async fn ton_seqno(&self, endpoints: &[String], owner: &str) -> Result<u32> {
        let mut last = None;
        for endpoint in endpoints.iter().take(2) {
            if Self::is_toncenter(endpoint) {
                match self.toncenter_seqno(endpoint, owner).await {
                    Ok(seqno) => return Ok(seqno),
                    Err(error) => {
                        last = Some(error);
                        continue;
                    }
                }
            }
            match self
                .ton_get(endpoint, &format!("/v2/accounts/{}", owner))
                .await
            {
                Ok(Some(account)) => {
                    let seqno = account["seqno"].as_u64().unwrap_or(0) as u32;
                    return Ok(seqno);
                }
                Ok(None) => return Ok(0),
                Err(error) => last = Some(error),
            }
        }
        Err(last.unwrap_or_else(|| invalid("TON seqno read failed")))
    }

    pub(crate) async fn ton_token_balance(
        &self,
        endpoints: &[String],
        owner: &str,
        master: &str,
    ) -> Result<u128> {
        let expected = canonical_address(master).ok_or_else(|| invalid("invalid jetton master"))?;
        let mut last = None;
        for endpoint in endpoints.iter().take(2) {
            if Self::is_toncenter(endpoint) {
                match self.toncenter_token_balance(endpoint, owner, master).await {
                    Ok(balance) => return Ok(balance),
                    Err(error) => {
                        last = Some(error);
                        continue;
                    }
                }
            }
            match self
                .ton_get(endpoint, &format!("/v2/accounts/{owner}/jettons"))
                .await
            {
                Ok(Some(body)) => {
                    let entry = body["balances"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .find(|balance| {
                            address(&balance["jetton"])
                                .and_then(canonical_address)
                                .as_deref()
                                == Some(expected.as_str())
                        });
                    let Some(entry) = entry else {
                        return Ok(0);
                    };
                    if let Some(balance) = number(&entry["balance"]).ok() {
                        return Ok(balance);
                    }
                    let Some(wallet) = address(&entry["wallet_address"]) else {
                        return Ok(0);
                    };
                    match self
                        .ton_get(endpoint, &format!("/v2/accounts/{wallet}"))
                        .await
                    {
                        Ok(Some(account)) => {
                            return number(&account["balance"])
                                .map_err(|_| invalid("TON jetton wallet balance is malformed"))
                        }
                        Ok(None) => return Ok(0),
                        Err(error) => last = Some(error),
                    }
                }
                Ok(None) => return Ok(0),
                Err(error) => last = Some(error),
            }
        }
        Err(last.unwrap_or_else(|| invalid("no TON endpoint configured for balance reads")))
    }

    async fn ton_transaction(&self, endpoint: &str, hash: &str) -> Result<Option<Value>> {
        self.ton_get(
            endpoint,
            &format!("/v2/blockchain/messages/{hash}/transaction"),
        )
        .await
    }

    fn ton_address_value(value: &Value) -> Option<&str> {
        value.as_str().or_else(|| value["address"].as_str())
    }

    fn tonapi_receipt(transaction: &Value) -> bool {
        transaction["success"]
            .as_bool()
            .or_else(|| {
                transaction["description"]["aborted"]
                    .as_bool()
                    .map(|aborted| !aborted)
            })
            .unwrap_or(true)
    }

    /// Recent transactions of one account, in both endpoint dialects.
    async fn toncenter_account_transactions(
        &self,
        endpoint: &str,
        owner: &str,
    ) -> Result<Vec<Value>> {
        let body: Value = self
            .http
            .get(format!("{}/api/v3/transactions", Self::ton_base(endpoint)))
            .query(&[("account", owner), ("limit", "32")])
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(body["transactions"].as_array().cloned().unwrap_or_default())
    }

    async fn tonapi_account_transactions(&self, endpoint: &str, owner: &str) -> Result<Vec<Value>> {
        let Some(body) = self
            .ton_get(
                endpoint,
                &format!("/v2/accounts/{owner}/transactions?limit=32"),
            )
            .await?
        else {
            return Ok(Vec::new());
        };
        Ok(body["transactions"].as_array().cloned().unwrap_or_default())
    }

    fn ton_transaction_carries(transaction: &Value, hash: &str) -> bool {
        transaction["in_msg"]["hash"].as_str() == Some(hash)
            || transaction["out_msgs"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|message| message["hash"].as_str() == Some(hash))
    }

    /// `None` while the message is not indexed yet, otherwise whether the
    /// wallet transaction that carried it succeeded. External messages are also
    /// matched against the sending wallet's own history, because some indexers
    /// do not serve them by message hash.
    pub(crate) async fn ton_message_confirmed(
        &self,
        endpoints: &[String],
        hash: &str,
        owner: &str,
    ) -> Result<Option<bool>> {
        let mut last = None;
        let mut answered = false;
        for endpoint in endpoints.iter().take(2) {
            if Self::is_toncenter(endpoint) {
                match self.toncenter_transaction(endpoint, hash).await {
                    Ok(Some(transaction)) => return Ok(Some(Self::toncents_receipt(&transaction))),
                    Ok(None) => answered = true,
                    Err(error) => last = Some(error),
                }
                match self.toncenter_account_transactions(endpoint, owner).await {
                    Ok(transactions) => {
                        answered = true;
                        if let Some(transaction) = transactions
                            .iter()
                            .find(|transaction| Self::ton_transaction_carries(transaction, hash))
                        {
                            return Ok(Some(Self::toncents_receipt(transaction)));
                        }
                    }
                    Err(error) => last = Some(error),
                }
                continue;
            }
            match self.ton_transaction(endpoint, hash).await {
                Ok(Some(transaction)) => return Ok(Some(Self::tonapi_receipt(&transaction))),
                Ok(None) => answered = true,
                Err(error) => last = Some(error),
            }
            match self.tonapi_account_transactions(endpoint, owner).await {
                Ok(transactions) => {
                    answered = true;
                    if let Some(transaction) = transactions
                        .iter()
                        .find(|transaction| Self::ton_transaction_carries(transaction, hash))
                    {
                        return Ok(Some(Self::tonapi_receipt(transaction)));
                    }
                }
                Err(error) => last = Some(error),
            }
        }
        if answered {
            return Ok(None);
        }
        Err(last.unwrap_or_else(|| invalid("TON message status read failed")))
    }

    /// A jetton transfer of at least `amount` to `recipient` in the account's
    /// recent history. This is the on-chain fact a payout asserts, so a
    /// confirmed payout can finalize even when the RPC cannot resolve the
    /// external message by its hash.
    pub(crate) async fn ton_jetton_payout_seen(
        &self,
        endpoints: &[String],
        owner: &str,
        recipient: &str,
        amount: u128,
    ) -> Result<bool> {
        let recipient = canonical_address(recipient)
            .ok_or_else(|| invalid("invalid TON payout recipient address"))?;
        let mut last = None;
        for endpoint in endpoints.iter().take(2) {
            let history = if Self::is_toncenter(endpoint) {
                self.toncenter_account_transactions(endpoint, owner).await
            } else {
                self.tonapi_account_transactions(endpoint, owner).await
            };
            match history {
                Ok(transactions) => {
                    let seen = transactions.iter().any(|transaction| {
                        Self::ton_outgoing(transaction, "jetton_transfer").is_some_and(|message| {
                            Self::ton_address_value(&message["decoded_body"]["destination"])
                                .and_then(canonical_address)
                                .as_deref()
                                == Some(recipient.as_str())
                                && body_amount(message).is_some_and(|value| value >= amount)
                        })
                    });
                    if seen {
                        return Ok(true);
                    }
                }
                Err(error) => last = Some(error),
            }
        }
        match last {
            Some(error) => Err(error),
            None => Ok(false),
        }
    }

    pub(crate) async fn ton_jetton_wallet(
        &self,
        endpoint: &str,
        owner: &str,
        master: &str,
    ) -> Result<Option<String>> {
        if Self::is_toncenter(endpoint) {
            return self.toncenter_jetton_wallet(endpoint, owner, master).await;
        }
        let Some(body) = self
            .ton_get(endpoint, &format!("/v2/accounts/{owner}/jettons"))
            .await?
        else {
            return Ok(None);
        };
        let expected = canonical_address(master).ok_or_else(|| invalid("invalid jetton master"))?;
        let wallet = body["balances"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|balance| {
                address(&balance["jetton"])
                    .and_then(canonical_address)
                    .as_deref()
                    == Some(expected.as_str())
            })
            .and_then(|balance| address(&balance["wallet_address"]))
            .and_then(canonical_address);
        Ok(wallet)
    }

    fn ton_outgoing<'a>(tx: &'a Value, op: &str) -> Option<&'a Value> {
        tx["out_msgs"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|message| message["decoded_op_name"].as_str() == Some(op))
    }

    async fn ton_observed(
        &self,
        endpoint: &str,
        reference: &str,
        leg: &Leg,
        master: &str,
    ) -> Result<Option<Evidence>> {
        if Self::is_toncenter(endpoint) {
            return self
                .toncenter_observed(endpoint, reference, leg, master)
                .await;
        }
        let Some(sender_wallet) = self
            .ton_jetton_wallet(endpoint, &leg.sender, master)
            .await?
        else {
            return Ok(None);
        };
        let Some(wallet_tx) = self.ton_transaction(endpoint, reference).await? else {
            return Ok(None);
        };
        let sender =
            canonical_address(&leg.sender).ok_or_else(|| invalid("invalid TON sender address"))?;
        let recipient = canonical_address(&leg.recipient)
            .ok_or_else(|| invalid("invalid TON recipient address"))?;
        let expected = amount::integer(&leg.transfer_amount)?;

        if canonical_address(address(&wallet_tx["account"]).unwrap_or_default()).as_deref()
            != Some(sender.as_str())
            || wallet_tx["in_msg"]["msg_type"].as_str() != Some("ext_in_msg")
        {
            return Err(invalid("TON handoff is not a signed wallet transaction"));
        }
        let Some(transfer) = Self::ton_outgoing(&wallet_tx, "jetton_transfer") else {
            return Ok(None);
        };
        if address(&transfer["decoded_body"]["destination"])
            .and_then(canonical_address)
            .as_deref()
            != Some(recipient.as_str())
            || body_amount(transfer) != Some(expected)
        {
            return Err(invalid(
                "TON jetton transfer differs from the authorized leg",
            ));
        }
        let Some(transfer_hash) = transfer["hash"].as_str() else {
            return Ok(None);
        };
        let Some(transfer_tx) = self.ton_transaction(endpoint, transfer_hash).await? else {
            return Ok(None);
        };
        if canonical_address(address(&transfer_tx["account"]).unwrap_or_default()).as_deref()
            != Some(sender_wallet.as_str())
            || transfer_tx["in_msg"]["decoded_op_name"].as_str() != Some("jetton_transfer")
            || address(&transfer_tx["in_msg"]["decoded_body"]["destination"])
                .and_then(canonical_address)
                .as_deref()
                != Some(recipient.as_str())
            || body_amount(&transfer_tx["in_msg"]) != Some(expected)
        {
            return Err(invalid(
                "TON jetton wallet transaction differs from the authorized leg",
            ));
        }
        let Some(internal) = Self::ton_outgoing(&transfer_tx, "jetton_internal_transfer") else {
            return Ok(None);
        };
        if address(&internal["decoded_body"]["from"])
            .and_then(canonical_address)
            .as_deref()
            != Some(sender_wallet.as_str())
            || body_amount(internal) != Some(expected)
        {
            return Err(invalid(
                "TON internal jetton transfer differs from the authorized leg",
            ));
        }
        let Some(internal_hash) = internal["hash"].as_str() else {
            return Ok(None);
        };
        let Some(recipient_tx) = self.ton_transaction(endpoint, internal_hash).await? else {
            return Ok(None);
        };
        let Some(recipient_wallet) = self
            .ton_jetton_wallet(endpoint, &leg.recipient, master)
            .await?
        else {
            return Ok(None);
        };
        if canonical_address(address(&recipient_tx["account"]).unwrap_or_default()).as_deref()
            != Some(recipient_wallet.as_str())
            || recipient_tx["in_msg"]["decoded_op_name"].as_str()
                != Some("jetton_internal_transfer")
            || body_amount(&recipient_tx["in_msg"]) != Some(expected)
        {
            return Err(invalid(
                "TON recipient jetton transaction differs from the authorized leg",
            ));
        }

        let times: Vec<i64> = [&wallet_tx, &transfer_tx, &recipient_tx]
            .iter()
            .map(|tx| {
                tx["utime"]
                    .as_i64()
                    .ok_or_else(|| invalid("TON time is missing"))
            })
            .collect::<Result<_>>()?;
        let included = *times
            .iter()
            .min()
            .ok_or_else(|| invalid("TON trace is empty"))?;
        let finalized = times
            .iter()
            .max()
            .is_some_and(|last| Utc::now().timestamp() - *last >= FINALITY_SECONDS);
        let successful = wallet_tx["success"].as_bool() == Some(true)
            && wallet_tx["aborted"].as_bool() != Some(true)
            && transfer_tx["success"].as_bool() == Some(true)
            && recipient_tx["success"].as_bool() == Some(true);
        Ok(Some(Evidence {
            chain: "ton".into(),
            identity: wallet_tx["hash"].as_str().unwrap_or(reference).to_string(),
            leg: leg.clone(),
            included_at: Utc
                .timestamp_opt(included, 0)
                .single()
                .ok_or_else(|| invalid("invalid TON trace time"))?,
            canonical: true,
            finalized,
            successful,
            raw: json!({
                "provider": "ton",
                "wallet_transaction": wallet_tx,
                "transfer_transaction": transfer_tx,
                "recipient_transaction": recipient_tx,
            }),
        }))
    }

    pub(crate) async fn ton_evidence(
        &self,
        reference: &str,
        leg: &Leg,
        master: &str,
        endpoints: &[String],
    ) -> Result<Option<Evidence>> {
        if wallet::unhex(reference)?.len() != 32 {
            return Err(invalid("invalid TON message reference"));
        }
        if endpoints.len() < 2 {
            return Err(invalid("two independent TON endpoints required"));
        }
        if crate::route_execution::validate_otc_wallet_address("ton", master).is_err() {
            return Err(invalid("invalid jetton master"));
        }
        let mut readings = Vec::new();
        for endpoint in endpoints.iter().take(2) {
            let Some(evidence) = self.ton_observed(endpoint, reference, leg, master).await? else {
                return Ok(None);
            };
            readings.push(evidence);
        }
        let first = readings.remove(0);
        // TonAPI reports hashes as hex and toncenter as base64, so the two
        // readings are compared on the facts both of them derive from chain
        // state: when the transfer landed and whether it succeeded. Each
        // provider already checks the amount and destination against the leg.
        let core = |evidence: &Evidence| {
            json!({
                "included_at": evidence.included_at,
                "finalized": evidence.finalized,
                "successful": evidence.successful,
                "amount": evidence.leg.transfer_amount,
                "recipient": evidence.leg.recipient,
            })
        };
        if readings.iter().any(|reading| core(reading) != core(&first)) {
            return Err(invalid("independent TON readings disagree"));
        }
        Ok(Some(first))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ton_addresses_compare_in_raw_form() {
        let raw = "0:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        assert_eq!(canonical_address(raw).as_deref(), Some(raw));
        let friendly = "UQAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAJKZ";
        assert_eq!(
            canonical_address(friendly).as_deref(),
            Some("0:0000000000000000000000000000000000000000000000000000000000000000")
        );
    }

    #[test]
    fn ton_body_amounts_are_quantum_strings() {
        let message = json!({"decoded_body": {"amount": "1000000"}});
        assert_eq!(body_amount(&message), Some(1_000_000));
        assert_eq!(body_amount(&json!({"decoded_body": {}})), None);
    }
}
