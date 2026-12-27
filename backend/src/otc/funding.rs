//! Prefunded public offers. The wallet handoff is private until finality.
//! Matching and assigning BOTH verified legs to the worker is one transaction.
use super::{
    amount,
    error::{invalid, Error, Result},
    model::Evidence,
    public_offers::PublicOfferDraft,
    repo::{self, funding::Funding},
    temp_wallet::{self, Chain, WalletMaterial},
    Service,
};
use chrono::Utc;
use deadpool_postgres::GenericClient;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

#[derive(Deserialize)]
pub(crate) struct FundingRequest {
    pub target_id: Option<Uuid>,
    pub offer: PublicOfferDraft,
    pub qr: Option<QrFunding>,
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
}

pub(super) fn order_address(network: &str, value: &str) -> Result<String> {
    let (_, address) = super::aml::key(network, value)?;
    if address == format!("0:{}", "0".repeat(64)) || address == format!("0x{}", "0".repeat(40)) {
        return Err(invalid("zero wallet address"));
    }
    Ok(address)
}

impl Service {
    pub(super) async fn create_wallet(
        &self,
        db: &(impl GenericClient + Sync),
        role: &str,
        chain: Chain,
    ) -> Result<(Uuid, String)> {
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
        Ok((id, address))
    }

    /// Called inside the order transaction. An address cannot be handed out
    /// between a worker checking its balance and confirming activation.
    pub(super) async fn reserve_input(
        &self,
        db: &(impl GenericClient + Sync),
        role: &str,
        chain: Chain,
        token: &str,
    ) -> Result<(Uuid, Value)> {
        let (id, address) = if chain == Chain::Everscale {
            self.create_wallet(db, role, chain).await?
        } else {
            let (id, address) =
                match repo::temp_wallets::lock_pool_slot(db, chain.id(), token, role != "usd_out")
                    .await?
                {
                    Some(slot) => {
                        let seed =
                            temp_wallet::open(&self.secrets_key, &slot.salt, &slot.key_ciphertext)?;
                        let key = WalletMaterial::from_seed(
                            chain,
                            &seed[..],
                            slot.derivation_index as u32,
                            false,
                        )?;
                        if key.address()? != slot.address {
                            return Err(invalid(
                                "temporary wallet key does not match deposit address",
                            ));
                        }
                        (slot.id, slot.address)
                    }
                    // EOAs require no activation, even on a cold start.
                    None if super::config::evm_chain_id(chain.id()).is_some() => {
                        self.create_wallet(db, role, chain).await?
                    }
                    None => {
                        return Err(Error::Conflict(format!(
                            "no verified {} wallet available yet; retry the order",
                            chain.id()
                        )))
                    }
                };
            if db.execute("UPDATE otc_temp_wallets SET pool_state='leased',role=$2,pool_token=$3,updated_at=now()
                WHERE id=$1 AND status='active' AND trade_id IS NULL AND funding_id IS NULL
                  AND (pool_state='ready' OR pool_state IS NULL)", &[&id,&role,&token]).await? != 1 {
                return Err(Error::Conflict("temporary wallet is unavailable".into()));
            }
            tracing::debug!(%id,chain=chain.id(),role,"otc.temp.wallet_leased");
            (id, address)
        };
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
        if !self.cfg.temp_wallets || !self.p2p_available() {
            return Err(Error::Disabled);
        }
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        repo::public_offers::lock_account(&tx, &format!("otc-offers:{actor}")).await?;
        let mut request = json!({"offer":input.offer,"target_id":input.target_id});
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
        let network = terms["stablecoin_network"]
            .as_str()
            .ok_or_else(|| invalid("missing network"))?
            .to_owned();
        if !self.cfg.temp_wallet_networks().contains(&network) {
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
            funding.candidate(&tx, buy, false).await?
        } else {
            None
        };
        if funding.target.is_some() && candidate.is_none() {
            return Err(Error::Conflict(
                "selected offer is no longer available or does not match".into(),
            ));
        }
        let cross = buy
            && candidate
                .as_ref()
                .is_some_and(|other| other.terms["stablecoin_network"] != network);
        let (chain, role, kind) = if buy {
            self.temp_treasury_gas_preflight(&network).await?;
            (
                Chain::parse(&network)?,
                if cross { "usd_in" } else { "usd" },
                "payment",
            )
        } else {
            (Chain::Everscale, "ever", "payout")
        };
        let (wallet_id, mut input_wallet) = self
            .reserve_input(
                &tx,
                role,
                chain,
                funding.terms["stablecoin_contract"]
                    .as_str()
                    .ok_or(Error::RouteUnavailable)?,
            )
            .await?;
        let mut wallet_ids = vec![wallet_id];
        let body = &mut funding.route;
        if buy {
            body["usdt_payer"] = funding.terms["usdt_address"].clone();
            body["payer_network"] = json!(network);
            body["payer_asset_id"] = funding.terms["stablecoin_asset_id"].clone();
            body["fee_payer_actor"] = json!(actor);
            body["ever_payee"] = json!(funding.ever);
            input_wallet["token"] = funding.terms["stablecoin_contract"].clone();
            input_wallet["asset_id"] = funding.terms["stablecoin_asset_id"].clone();
            body["temp_wallet"] = input_wallet.clone();
        } else {
            body["ever_payer"] = json!(funding.ever);
        }
        body["temp_wallets"] = json!([input_wallet]);
        if cross {
            // A dry quote is valid for one particular receiver. Even a free
            // standing bid must bind that exact ask if it books a route.
            let seller = candidate.ok_or(Error::RouteUnavailable)?;
            funding.target = Some(seller.id);
            let output = seller.terms["stablecoin_network"]
                .as_str()
                .ok_or(Error::RouteUnavailable)?;
            let payee = seller.terms["usdt_address"]
                .as_str()
                .ok_or(Error::RouteUnavailable)?;
            let (custody_chain, address) = super::wallet::custody_wallet(output, payee)?;
            let custodial = repo::custody::custodial_for(&tx, &custody_chain, &address).await?;
            body["intents_delivery"] = json!(if custodial { "custodial" } else { "direct" });
            body["usdt_payee"] = json!(payee);
            body["stablecoin_network"] = json!(output);
            body["stablecoin_asset_id"] = seller.terms["stablecoin_asset_id"].clone();
            if custodial {
                self.temp_treasury_gas_preflight(output).await?;
                let (out_id, out) = self
                    .reserve_input(
                        &tx,
                        "usd_out",
                        Chain::parse(output)?,
                        seller.terms["stablecoin_contract"]
                            .as_str()
                            .ok_or(Error::RouteUnavailable)?,
                    )
                    .await?;
                wallet_ids.push(out_id);
                body["temp_wallets"] = json!([input_wallet, out]);
            }
            let net = amount::units(&input.offer.usdt_amount, 6)?;
            let (_, required) = self
                .temp_intents_quote(
                    body,
                    &network,
                    input_wallet["address"]
                        .as_str()
                        .ok_or(Error::RouteUnavailable)?,
                    net,
                    true,
                )
                .await?;
            super::p2p_fee::book_intents_cost(&mut body["fee_policy"], required)?;
            funding.terms["fee_policy"] = body["fee_policy"].clone();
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
        funding.insert(&tx, key, &request).await?;
        tx.execute(
            "UPDATE otc_temp_wallets SET funding_id=$1 WHERE id=ANY($2)",
            &[&id, &wallet_ids],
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
        funding.lock_pair(&tx).await?;
        repo::p2p::verify_attempt(&tx, &attempt, &serde_json::to_value(evidence)?).await?;
        let target = if expired {
            None
        } else {
            funding
                .candidate(&tx, funding.route.get("intents_delivery").is_some(), true)
                .await?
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
        repo::funding::attach(db, sell.id, trade).await?;
        repo::temp_wallets::insert_settlement(db, &trade, &usd).await?;
        Self::accrue_payment_fee(db, trade, sell.id, &body).await?;
        tracing::info!(%trade,sell=%sell.id,buy=%buy.id,"otc.offer.matched");
        Ok(())
    }
}
