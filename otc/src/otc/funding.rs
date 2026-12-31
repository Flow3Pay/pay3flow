//! Prefunded public offers. The wallet handoff is private until finality.
//! Matching and assigning BOTH verified legs to the worker is one transaction.
use super::{
    error::{invalid, Error, Result},
    model::Evidence,
    public_offers::PublicOfferDraft,
    repo::{self, funding::Funding},
    temp_wallet::{self, Chain, WalletMaterial},
    vault::field,
    Service,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::Utc;
use deadpool_postgres::GenericClient;
use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

#[derive(Deserialize)]
pub(crate) struct FundingRequest {
    pub target_id: Option<Uuid>,
    pub offer: PublicOfferDraft,
    pub qr: Option<QrFunding>,
    pub destination_key: Option<String>,
}

/// These addresses are instructions for a single order, never proof of ownership.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct QrFunding {
    pub deposit: bool,
    #[serde(default)]
    pub ever_address: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FundingAddress {
    pub network: String,
    pub address: String,
    pub signature: Option<String>,
}

pub(super) use pay3flow_wallets::aml::order_address;
fn destination_key(key: Option<&str>) -> Result<VerifyingKey> {
    key.and_then(|k| STANDARD.decode(k).ok())
        .and_then(|bytes| VerifyingKey::from_bytes(&bytes.try_into().ok()?).ok())
        .filter(|key| !key.is_weak())
        .ok_or_else(|| invalid("invalid destination key"))
}

impl Service {
    /// Every handoff gets a fresh address. This is also the replay boundary
    /// for chain observers that locate a transfer without a wallet response.
    async fn reserve_input(&self, db: &(impl GenericClient + Sync)) -> Result<(Uuid, Value)> {
        let (role, chain) = ("ever", Chain::Everscale);
        let material = WalletMaterial::generate(chain)?;
        let address = material.address()?;
        let sealed = temp_wallet::seal(&self.secrets_key, material.seed())?;
        let id = Uuid::new_v4();
        if !repo::temp_wallets::insert(
            db,
            &id,
            None,
            role,
            chain.id(),
            &address,
            material.derivation_index(),
            &sealed.salt,
            &sealed.ciphertext,
            None,
            false,
        )
        .await?
        {
            return Err(Error::Conflict("could not reserve deposit wallet".into()));
        }
        Ok((
            id,
            json!({"role":role,"chain":chain.id(),"address":address,"status":"awaiting_payment"}),
        ))
    }

    pub(crate) async fn fund_offer(
        &self,
        actor: &str,
        key: &str,
        input: FundingRequest,
    ) -> Result<Value> {
        if self.cfg.funding_networks().is_empty() || !self.p2p_available() {
            return Err(Error::Disabled);
        }
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        repo::public_offers::lock_account(&tx, &format!("otc-offers:{actor}")).await?;
        let mut request = json!({"offer":input.offer,"target_id":input.target_id});
        if let Some(key) = &input.destination_key {
            request["destination_key"] = json!(key);
        }
        if let Some(qr) = &input.qr {
            request["qr"] = json!(qr);
        }
        if let Some((id, saved)) = repo::funding::by_key(&tx, actor, key).await? {
            if saved != request {
                return Err(Error::Conflict(
                    "funding key reused with different terms".into(),
                ));
            }
            return repo::funding::view(&tx, actor, id).await;
        }
        if repo::public_offers::offer_by_key(&tx, actor, key)
            .await?
            .is_some()
        {
            return Err(Error::Conflict("publication key is already in use".into()));
        }
        let qr = input.qr.as_ref();
        let external = qr.is_some_and(|q| q.deposit);
        if external && input.offer.payment_walletconnect {
            return Err(invalid("external deposits cannot use WalletConnect"));
        }
        let ever = match qr {
            Some(q) if q.ever_address.is_empty() => String::new(),
            Some(q) => order_address("everscale", &q.ever_address)?,
            None => repo::verified_wallet(&tx, actor, "everscale").await?,
        };
        let mut terms = self.offer_terms(&input.offer, qr.is_some()).await?;
        terms["background"] = json!(true);
        terms["vault_direct"] = json!(self.cfg.intents_vault);
        terms["vault_swap_contract"] = json!(self.cfg.intents_swap_vault);
        let network = terms["stablecoin_network"]
            .as_str()
            .ok_or_else(|| invalid("missing network"))?
            .to_owned();
        if !self.cfg.funding_networks().contains(&network) {
            return Err(Error::RouteUnavailable);
        }
        let buy = terms["direction"] == "buy";
        if qr.is_some() {
            let stable = input.offer.usdt_address.as_str();
            let sender = if buy { stable } else { &ever };
            if !external && sender.is_empty() {
                return Err(invalid("missing connected sender"));
            }
            let mut wallets = Vec::new();
            for (network, address) in [("everscale", ever.as_str()), (network.as_str(), stable)] {
                if !address.is_empty() {
                    let address = order_address(network, address)?;
                    if network != "everscale" {
                        terms["usdt_address"] = json!(address);
                    }
                    wallets.push((network.to_owned(), address));
                }
            }
            repo::aml::scores(&tx, wallets, true).await?;
        } else if buy
            && super::config::evm_chain_id(&network).is_some()
            && !repo::verified_wallet(&tx, actor, "ethereum")
                .await?
                .eq_ignore_ascii_case(terms["usdt_address"].as_str().unwrap_or_default())
        {
            return Err(Error::VerificationRequired("ethereum"));
        }
        let id = Uuid::new_v4();
        let mut funding = Funding {
            id,
            actor: actor.into(),
            ever,
            route: terms.clone(),
            terms,
            target: input.target_id,
        };
        let candidate = if buy || funding.target.is_some() {
            funding.candidate(&tx, false).await?
        } else {
            None
        };
        if funding.target.is_some() && candidate.is_none() {
            return Err(Error::Conflict(
                "selected offer is no longer available or does not match".into(),
            ));
        }
        if buy {
            // A price calculated for one known payee cannot be moved to another.
            funding.target = candidate.as_ref().map(|other| other.id);
        }
        let terms = &mut funding.terms;
        if input.destination_key.is_some()
            || (if buy {
                funding.ever.is_empty()
            } else {
                terms["usdt_address"] == ""
            })
        {
            destination_key(input.destination_key.as_deref())?;
        }
        let execution = self.funding_policy(terms).await?;
        let (kind, wallet_id, wallets, order, budget) = if buy {
            let (deposit, budget) = self
                .vault_deposit(
                    terms,
                    candidate.as_ref().map(|c| &c.terms),
                    id,
                    funding.target,
                    &funding.ever,
                    input.destination_key.as_deref(),
                    execution,
                )
                .await?;
            ("payment", None, json!([]), deposit, budget)
        } else {
            let (id, wallet) = self.reserve_input(&tx).await?;
            let address = field(&wallet, "address")?.to_owned();
            ("payout", Some(id), json!([wallet]), address, 0)
        };
        terms["vault_contract"] = json!(self.vault_account(false)?);
        funding.route = terms.clone();
        let body = &mut funding.route;
        body["vault_order"] = json!(order);
        body["temp_wallets"] = wallets;
        if buy {
            body["vault_budget"] = json!(budget.to_string());
            body["usdt_payer"] = terms["usdt_address"].clone();
            body["payer_network"] = json!(network);
            body["payer_asset_id"] = terms["stablecoin_asset_id"].clone();
            body["fee_payer_actor"] = json!(actor);
            body["ever_payee"] = json!(funding.ever);
        } else {
            body["ever_payer"] = json!(funding.ever);
        }
        if external {
            body["qr_deposit"] = json!(true);
        }
        let leg = self.funding_leg(body, kind, external)?;
        let (call, checkpoint) = self.direct_call(body, kind, &leg, &None).await?;
        let attempt = Uuid::new_v4();
        let mut instructions = json!({"leg":leg,"call":call,"checkpoint":checkpoint,"temp_wallet_id":wallet_id,
            "stablecoin":body["stablecoin"],"attempt_id":attempt,"funding_id":id,"kind":kind,
            "submit_path":format!("/p2p/attempts/{attempt}/reference"),"prepared_at":Utc::now()});
        if qr.is_some() {
            instructions["qr_deposit"] = json!(external);
        }
        // Persist the preimage privately. A buyer's 1Click message commits
        // to these terms without a chargeable transaction for an unpaid order.
        let payee = if buy {
            &funding.ever
        } else {
            field(terms, "usdt_address")?
        };
        body["vault_registration"] = json!({
            "id":order,"order":id,"target":funding.target,"buy":buy,
            "network":network,"symbol":terms["stablecoin"],"net":terms["usdt_units"],
            "ever":terms["ever_units"],"gross":leg.transfer_amount,"budget":budget.to_string(),
            "payer":leg.sender,"payee":payee,"key":input.destination_key
        });
        funding.insert(&tx, key, &request).await?;
        tx.execute(
            "UPDATE otc_temp_wallets SET funding_id=$1 WHERE id=$2",
            &[&id, &wallet_id],
        )
        .await?;
        tx.execute("INSERT INTO otc_p2p_attempts(id,funding_id,kind,payer_actor,chain,instructions,idempotency_key,temp_wallet_id)
          VALUES($1,$2,$3,$4,$5,$6,$7,$8)",&[&attempt,&id,&kind,&actor,&leg.chain,&instructions,&key,&wallet_id]).await?;
        let result = repo::funding::view(&tx, actor, id).await?;
        tx.commit().await?;
        tracing::debug!(%id,%attempt,?funding.target,"otc.offer.funding_prepared");
        Ok(result)
    }

    pub(crate) async fn funding_address(
        &self,
        actor: &str,
        id: Uuid,
        input: FundingAddress,
    ) -> Result<Value> {
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        let (mut funding, attempt, mut instructions) =
            repo::funding::lock_order(&tx, actor, id).await?;
        let network = input.network.as_str();
        if network != "everscale" && funding.terms["stablecoin_network"] != network {
            return Err(invalid("wrong order network"));
        }
        let sender = instructions["leg"]["chain"] == network;
        // NEAR RPC needs the signer ID and TON needs the sending wallet.
        // On other networks the observer reads the payer from the chain.
        if sender && (!matches!(network, "near" | "ton") || instructions["qr_deposit"] != true) {
            return Err(invalid("this sender is determined by the deposit"));
        }
        let address = order_address(network, input.address.trim())?;
        if !sender {
            let key = destination_key(funding.route["vault_registration"]["key"].as_str())?;
            let deposit = field(&funding.route, "vault_order")?;
            let message = format!("pay3flow/otc/v3\n{id}\n{deposit}\n{address}");
            let signature = input
                .signature
                .as_ref()
                .and_then(|s| STANDARD.decode(s).ok())
                .and_then(|bytes| Signature::from_slice(&bytes).ok())
                .ok_or_else(|| invalid("missing destination signature"))?;
            key.verify_strict(message.as_bytes(), &signature)
                .map_err(|_| invalid("invalid destination signature"))?;
            funding.route["destination_signature"] = json!(input.signature);
        }
        funding
            .save_address(&tx, attempt, &mut instructions, network, &address)
            .await?;
        let view = repo::funding::view(&tx, actor, id).await?;
        tx.commit().await?;
        tracing::debug!(%id, network, sender, "otc.offer.address_bound");
        Ok(view)
    }

    pub(super) async fn credit_funding(
        &self,
        attempt: Uuid,
        id: Uuid,
        evidence: &Evidence,
        reference: Option<&str>,
    ) -> Result<()> {
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        let Some((mut funding, mut instructions, expired)) =
            repo::funding::lock_deposit(&tx, id, attempt).await?
        else {
            return Ok(());
        };
        if instructions["qr_deposit"] == true && instructions["leg"]["sender"] == "" {
            let network = &evidence.leg.chain;
            let address = order_address(network, &evidence.leg.sender)?;
            funding
                .save_address(&tx, attempt, &mut instructions, network, &address)
                .await?;
            let reference = reference.ok_or_else(|| invalid("missing deposit reference"))?;
            if !repo::p2p::set_attempt_reference(&tx, &attempt, reference).await? {
                return Err(crate::otc::Error::Conflict(
                    "deposit reference changed".into(),
                ));
            }
        }
        if expired
            && instructions["qr_deposit"] == true
            && funding.terms["direction"] == "sell"
            && evidence.leg.transfer_amount != instructions["leg"]["transfer_amount"]
        {
            let value = super::amount::integer(&evidence.leg.transfer_amount)?;
            if value >= super::amount::integer(field(&instructions["leg"], "transfer_amount")?)? {
                return Err(invalid("unexpected EVER payment"));
            }
            let net = super::temp_settle::ever_refundable(
                super::chain::number(&evidence.raw["balance_delta"])?.min(value),
            )?;
            instructions["leg"]["transfer_amount"] = json!(value.to_string());
            instructions["leg"]["amount"] = json!(net.to_string());
            funding.route["ever_units"] = json!(net.to_string());
        }
        if !evidence.canonical
            || !evidence.finalized
            || !evidence.successful
            || evidence.chain != evidence.leg.chain
            || serde_json::to_value(&evidence.leg)? != instructions["leg"]
        {
            return Err(invalid(
                "deposit evidence does not match the authorized offer",
            ));
        }
        // A confirmed deposit may precede entry of the payout address.
        // Keep it private and tracked until entry, or refund on expiry.
        if !expired && (funding.ever.is_empty() || funding.terms["usdt_address"] == "") {
            repo::p2p::mark_deposit_seen(&tx, &attempt).await?;
            tx.commit().await?;
            return Ok(());
        }
        let wallets = [
            super::aml::key("everscale", &funding.ever),
            super::aml::key(
                funding.terms["stablecoin_network"]
                    .as_str()
                    .unwrap_or_default(),
                funding.terms["usdt_address"].as_str().unwrap_or_default(),
            ),
        ];
        repo::aml::scores(&tx, wallets.into_iter().flatten(), false).await?;
        if let Some(order) = funding.route.get("vault_order").cloned() {
            if order != evidence.leg.recipient {
                return Err(Error::RouteUnavailable);
            }
            let hash = reference.unwrap_or(&evidence.identity);
            if funding.terms["direction"] == "buy" {
                self.check_vault_credit(&funding.route, hash).await?;
                funding.route["vault_terms"] = json!({
                    "network":funding.terms["stablecoin_network"], "symbol":funding.terms["stablecoin"],
                    "deposit":hash, "payer":evidence.leg.sender, "ever_payee":funding.ever,
                    "net":funding.terms["usdt_units"], "ever":funding.terms["ever_units"],
                    "budget":funding.route["vault_budget"], "mirror":null
                });
            } else {
                // Canonical incoming message, independent of the transaction side supplied.
                funding.route["vault_deposit"] = json!(evidence.identity);
            }
            if !expired || funding.terms["direction"] == "buy" {
                let mut command = json!({"op":"register","id":order,"registration":funding.route["vault_registration"]});
                if let Some(signature) = funding.route.get("destination_signature") {
                    command["signature"] = signature.clone();
                    command["payee"] = if funding.terms["direction"] == "buy" {
                        json!(funding.ever)
                    } else {
                        funding.terms["usdt_address"].clone()
                    };
                }
                self.vault_command(command).await?;
            }
            tx.execute(
                "UPDATE otc_offer_funding SET route=$2 WHERE id=$1",
                &[&id, &funding.route],
            )
            .await?;
        }
        funding.lock_pair(&tx).await?;
        repo::p2p::verify_attempt(&tx, &attempt, &serde_json::to_value(evidence)?).await?;
        let target = if expired {
            None
        } else {
            funding.candidate(&tx, true).await?
        };
        tx.execute(
            "INSERT INTO otc_public_offers(id,actor,seller_ever,body,idempotency_key)
            SELECT id,actor,owner_ever,terms,idempotency_key FROM otc_offer_funding WHERE id=$1",
            &[&id],
        )
        .await?;
        let notify = if let Some(other) = target {
            let (sell, buy) = if funding.terms["direction"] == "sell" {
                (&funding, &other)
            } else {
                (&other, &funding)
            };
            Self::match_funded(&tx, sell, buy).await?;
            false
        } else if expired || funding.target.is_some() {
            // The chosen order may be filled or cancelled while the signer is
            // away. Never substitute a similar order or leave this one open.
            repo::public_offers::cancel_offer(&tx, &id, &funding.actor).await?;
            repo::funding::refund(&tx, id).await?;
            false
        } else {
            true
        };
        tx.commit().await?;
        if notify {
            self.notify_offer(id, funding.ever, funding.terms);
        }
        Ok(())
    }

    async fn match_funded(
        db: &(impl GenericClient + Sync),
        sell: &Funding,
        buy: &Funding,
    ) -> Result<()> {
        let trade = Uuid::new_v4();
        let mut body = buy.route.clone();
        body["direction"] = json!("sell");
        body["ever_payer"] = json!(sell.ever);
        body["usdt_payee"] = sell.terms["usdt_address"].clone();
        body["mirror_offer_id"] = json!(buy.id);
        if body.get("vault_order").is_some() {
            body["vault_terms"]["mirror"] = json!({
                "wallet":sell.route["vault_order"], "deposit":sell.route["vault_deposit"],
                "payer":sell.ever, "payee":sell.terms["usdt_address"],
                "network":sell.terms["stablecoin_network"], "net":sell.terms["usdt_units"],
                "ever":sell.terms["ever_units"], "output":buy.route["vault_budget"]
            });
            body["vault_seller"] = sell.route["vault_order"].clone();
        }
        for key in [
            "stablecoin_network",
            "stablecoin_asset_id",
            "stablecoin_contract",
            "usdt_contract",
        ] {
            body[key] = sell.terms[key].clone();
        }
        body["stablecoin_chain_id"] = json!(super::config::evm_chain_id(
            body["stablecoin_network"].as_str().unwrap_or_default()
        ));
        body["temp_wallets"]
            .as_array_mut()
            .ok_or(Error::RouteUnavailable)?
            .push(sell.route["temp_wallets"][0].clone());
        db.execute("INSERT INTO otc_p2p_trades(id,offer_id,mirror_offer_id,owner_actor,taker_actor,body,state,idempotency_key,pay_by,owner_confirmed_at,taker_confirmed_at)
            VALUES($1,$2,$3,$4,$5,$6,'delivery_pending',$7,now(),now(),now())",
            &[&trade,&sell.id,&buy.id,&sell.actor,&buy.actor,&body,&trade.to_string()]).await?;
        repo::p2p::mark_offer_taken(db, &sell.id).await?;
        repo::p2p::mark_offer_taken(db, &buy.id).await?;
        let usd = repo::funding::attach(db, buy.id, trade).await?;
        let ever = repo::funding::attach(db, sell.id, trade)
            .await?
            .ok_or(Error::RouteUnavailable)?;
        repo::temp_wallets::insert_settlement(db, &trade, &usd.unwrap_or(ever)).await?;
        Self::accrue_payment_fee(db, trade, sell.id, &body).await?;
        tracing::info!(%trade,sell=%sell.id,buy=%buy.id,"otc.offer.matched");
        Ok(())
    }
}
