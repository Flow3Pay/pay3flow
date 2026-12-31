//! Direct peer-to-peer settlement of public offers.
//! Two independent handoff-signed transfers (stablecoin first, then EVER); deliberately
//! bypasses the desk/RFQ, inventory and federation machinery.
use super::{
    amount,
    error::{invalid, Error, Result},
    model::{Direction, Evidence, Leg},
    repo, wallet, Service,
};
use crate::route_engine::{Amount, Asset, NearQuoteRequest};
use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use tokio_postgres::Row;
use uuid::Uuid;

/// An accepted deal stays open for 24 hours from acceptance. Unpaid deals are
/// expired and returned to the book; a deal that already started is closed
/// once this deadline passes.
const DEAL_LIFETIME_HOURS: i64 = 24;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DealPrepareRequest {
    pub kind: String,
    #[serde(default)]
    pub source_asset: Option<String>,
    #[serde(default)]
    pub source_asset_id: Option<String>,
    #[serde(default)]
    pub source_amount: Option<String>,
    #[serde(default)]
    pub source_address: Option<String>,
    #[serde(default)]
    pub slippage_bps: Option<u32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AcceptOfferRequest {
    #[serde(default)]
    pub stablecoin_network: Option<String>,
    #[serde(default)]
    pub stablecoin_asset_id: Option<String>,
    #[serde(default)]
    pub stablecoin_address: Option<String>,
    /// Source the stablecoin payer intends to spend, in `SYMBOL@network` form.
    /// A sell offer lets the taker pick any network that can reach the seller,
    /// and the choice has to survive a page reload so the deal does not fall
    /// back to a direct transfer on the seller's network.
    #[serde(default)]
    pub payment_source: Option<String>,
    #[serde(default)]
    pub payment_source_asset_id: Option<String>,
    #[serde(default)]
    pub payment_walletconnect: bool,
    /// EVER address that receives the taker's payout. The taker of a sell offer
    /// never signs the EVER leg, so an address is enough to accept without an
    /// EVER Wallet session; a verified EVER wallet stays the fallback.
    #[serde(default)]
    pub taker_ever: Option<String>,
}

impl From<&str> for DealPrepareRequest {
    fn from(kind: &str) -> Self {
        Self {
            kind: kind.to_string(),
            source_asset: None,
            source_asset_id: None,
            source_amount: None,
            source_address: None,
            slippage_bps: None,
        }
    }
}

fn accepted_destination(
    direction: Direction,
    offer_terms: &Value,
    default_address: Option<&str>,
    destination: AcceptOfferRequest,
) -> Result<(String, Option<String>, String)> {
    if direction == Direction::Sell
        && (destination.stablecoin_network.is_some()
            || destination.stablecoin_asset_id.is_some()
            || destination.stablecoin_address.is_some())
    {
        return Err(invalid(
            "sell offer receiving terms are fixed when the offer is published",
        ));
    }
    let network = if direction == Direction::Sell {
        offer_terms["stablecoin_network"]
            .as_str()
            .unwrap_or("ethereum")
    } else {
        destination
            .stablecoin_network
            .as_deref()
            .unwrap_or("ethereum")
    };
    let network = crate::route_engine::canonical_network_id(network);
    let asset_id = if direction == Direction::Sell {
        offer_terms["stablecoin_asset_id"]
            .as_str()
            .map(str::to_string)
    } else {
        destination.stablecoin_asset_id
    };
    let address = if direction == Direction::Buy {
        destination
            .stablecoin_address
            .as_deref()
            .or(default_address.filter(|_| network == "ethereum"))
            .ok_or_else(|| invalid("stablecoin receiving address is required for this network"))?
            .trim()
            .to_string()
    } else {
        offer_terms["usdt_address"]
            .as_str()
            .ok_or_else(|| invalid("offer terms are malformed"))?
            .trim()
            .to_string()
    };
    crate::route_execution::validate_otc_wallet_address(&network, &address)
        .map_err(|_| invalid("invalid stablecoin receiving address"))?;
    if network == "ethereum" && address == format!("0x{}", "0".repeat(40)) {
        return Err(invalid("Ethereum wallet address must be nonzero"));
    }
    if network != "ethereum" && asset_id.as_deref().is_none_or(str::is_empty) {
        return Err(invalid("stablecoin asset identity is required"));
    }
    if asset_id.as_deref().is_some_and(str::is_empty) {
        return Err(invalid("stablecoin asset identity is required"));
    }
    Ok((network, asset_id, address))
}

/// The source network a stablecoin payer picked when accepting a sell offer.
/// Returning `None` keeps the historical Ethereum default for older clients.
fn accepted_payer_source(
    destination: &AcceptOfferRequest,
    stablecoin: &super::public_offers::Stablecoin,
) -> Result<Option<(String, Option<String>)>> {
    let Some(source) = destination.payment_source.as_deref() else {
        return Ok(None);
    };
    let asset = Asset::parse(source).map_err(|_| invalid("unsupported payment source"))?;
    if !asset.symbol.eq_ignore_ascii_case(stablecoin.symbol()) {
        return Err(invalid("payment source must use the deal stablecoin"));
    }
    let network = asset
        .location
        .as_deref()
        .ok_or_else(|| invalid("payment source must include its network"))?;
    if !crate::route_execution::supports_otc_wallet_network(network) {
        return Err(invalid("payment source network has no OTC wallet executor"));
    }
    let asset_id = destination
        .payment_source_asset_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    if network != "ethereum" && asset_id.is_none() {
        return Err(invalid("payment source asset identity is required"));
    }
    Ok(Some((network.to_string(), asset_id)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DealSubmitRequest {
    pub reference: String,
}

impl Service {
    pub(crate) fn p2p_direct_network_available(&self, network: &str) -> bool {
        if crate::route_engine::canonical_network_id(network) == "tron" {
            return false;
        }
        if super::config::evm_chain_id(network).is_some() {
            self.cfg
                .p2p_evm_rpcs(network)
                .is_some_and(|endpoints| endpoints.len() >= 2)
        } else {
            self.cfg.p2p_chain_endpoints(network).is_some()
        }
    }
    /// Reads always follow the network the deal was booked on. If an operator
    /// repoints the peer contour mid-deal, the chain check fails and the attempt
    /// stays unresolved instead of confirming a transfer on another network.
    fn p2p_net(&self, body: &Value) -> Result<super::chain::EvmNet> {
        let network = body["stablecoin_network"].as_str().unwrap_or("ethereum");
        let chain_id = super::config::evm_chain_id(network)
            .filter(|expected| {
                body["stablecoin_chain_id"]
                    .as_u64()
                    .or_else(|| body["ethereum_chain_id"].as_u64())
                    .is_none_or(|configured| configured == *expected)
            })
            .ok_or_else(|| invalid("deal network is not an OTC EVM network"))?;
        let rpcs = self
            .cfg
            .p2p_evm_rpcs(network)
            .filter(|endpoints| endpoints.len() >= 2)
            .ok_or_else(|| invalid("two independent OTC EVM endpoints are required"))?;
        let usdt = body
            .get("stablecoin_contract")
            .or_else(|| body.get("usdt_contract"))
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("deal token is missing"))?
            .to_string();
        Ok(super::chain::EvmNet {
            rpcs: rpcs.to_vec(),
            chain_id,
            usdt,
        })
    }
    pub(crate) async fn accept_offer(
        &self,
        actor: &str,
        offer_id: Uuid,
        key: &str,
        request: AcceptOfferRequest,
    ) -> Result<Value> {
        self.accept_offer_with_destination(actor, offer_id, key, request)
            .await
    }

    pub(crate) async fn accept_offer_with_destination(
        &self,
        actor: &str,
        offer_id: Uuid,
        key: &str,
        destination: AcceptOfferRequest,
    ) -> Result<Value> {
        if !self.p2p_available() {
            return Err(Error::Disabled);
        }
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        repo::p2p::lock_offer(&tx, &format!("otc-p2p-offer:{offer_id}")).await?;
        if let Some(row) = repo::p2p::trade_by_actor_key(&tx, actor, key).await? {
            if row.get::<_, Uuid>("offer_id") != offer_id {
                return Err(Error::Conflict(
                    "acceptance key reused for another offer".into(),
                ));
            }
            let result = deal_view(&tx, &row, actor).await?;
            tx.commit().await?;
            return Ok(result);
        }
        if self.cfg.temp_wallets || self.cfg.intents_vault.is_some() {
            return Err(Error::Conflict(
                "create a funded mirror for this offer".into(),
            ));
        }
        self.create_legacy_trade(tx, actor, offer_id, key, destination)
            .await
    }

    // Kept separate from admission so the recovery tests can seed a historic
    // trade without allowing the drain worker to accept new orders.
    pub(super) async fn create_legacy_trade(
        &self,
        tx: deadpool_postgres::Transaction<'_>,
        actor: &str,
        offer_id: Uuid,
        key: &str,
        destination: AcceptOfferRequest,
    ) -> Result<Value> {
        let offer = repo::p2p::lock_public_offer(&tx, &offer_id)
            .await?
            .ok_or(Error::NotFound)?;
        let owner: String = offer.get("actor");
        if owner == actor {
            return Err(Error::Conflict("cannot accept your own offer".into()));
        }
        if offer.get::<_, String>("state") != "open"
            || offer.get::<_, DateTime<Utc>>("expires_at") <= Utc::now()
        {
            return Err(Error::Conflict("offer is no longer open".into()));
        }
        let terms: Value = offer.get("body");
        if terms["background"] == true {
            return Err(Error::Conflict(
                "create a funded mirror for this offer".into(),
            ));
        }
        let seller_ever: String = offer.get("seller_ever");
        let usdt_address = terms["usdt_address"]
            .as_str()
            .ok_or_else(|| invalid("offer terms are malformed"))?
            .to_string();
        let stablecoin = super::public_offers::Stablecoin::from_terms(&terms)?;
        let token_contract = terms
            .get("stablecoin_contract")
            .or_else(|| terms.get("usdt_contract"))
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("offer terms are malformed"))?;
        let usdt_basis = amount::integer(
            terms["usdt_units"]
                .as_str()
                .ok_or_else(|| invalid("offer terms are malformed"))?,
        )?;
        let direction: Direction = serde_json::from_value(terms["direction"].clone())?;
        let fee_policy = super::p2p_fee::at_acceptance(
            usdt_basis,
            stablecoin.symbol(),
            (direction == Direction::Buy).then_some(&terms["fee_policy"]),
            destination.payment_walletconnect,
            self.cfg.connection_fee_units()?,
        );
        let fee_payer_actor = if direction == Direction::Sell {
            actor
        } else {
            owner.as_str()
        };
        let offer_network = terms["stablecoin_network"].as_str().unwrap_or("ethereum");
        if crate::route_engine::canonical_network_id(offer_network) == "tron" {
            return Err(Error::Conflict(
                "TRON is no longer available for new OTC deals".into(),
            ));
        }
        // Offers published before the limits changed can still be small. Refuse
        // them at acceptance rather than letting the swap fail at the provider.
        let leg = match direction {
            Direction::Buy => super::config::StablecoinLeg::Incoming,
            Direction::Sell => super::config::StablecoinLeg::Outgoing,
        };
        let minimum = super::config::required_stablecoin_units(
            self.cfg.min_stablecoin_units()?,
            offer_network,
            leg,
        );
        if usdt_basis < minimum {
            return Err(invalid(&format!(
                "offer stablecoin amount {} is below the {} settlement minimum {}",
                amount::decimal(usdt_basis, 6),
                offer_network,
                amount::decimal(minimum, 6)
            )));
        }
        if self.cfg.p2p_chain() != 1
            || terms["ethereum_chain_id"] != json!(1)
            || (offer_network == "ethereum" && token_contract != stablecoin.contract())
        {
            return Err(Error::Conflict(
                "offer was published for a different payment network".into(),
            ));
        }
        let taker_ever = match direction {
            Direction::Buy => repo::verified_wallet(&tx, actor, "everscale").await?,
            Direction::Sell => match destination
                .taker_ever
                .as_deref()
                .map(str::trim)
                .filter(|address| !address.is_empty())
            {
                Some(address) => super::wallet::address("everscale", address)
                    .map_err(|_| invalid("invalid EVER receiving address"))?,
                None => repo::verified_wallet(&tx, actor, "everscale").await?,
            },
        };
        let payer_source = accepted_payer_source(&destination, &stablecoin)?;
        let (payer_network, payer_asset_id) = if direction == Direction::Buy {
            (
                offer_network.to_string(),
                terms["stablecoin_asset_id"].as_str().map(str::to_string),
            )
        } else {
            payer_source.unwrap_or_else(|| {
                // Older clients accepted without naming a source; keep the
                // original Ethereum default so they keep working.
                ("ethereum".to_string(), None)
            })
        };
        let default_usdt_payee = if direction == Direction::Buy
            && destination.stablecoin_address.is_none()
            && crate::route_engine::canonical_network_id(
                destination
                    .stablecoin_network
                    .as_deref()
                    .unwrap_or("ethereum"),
            ) == "ethereum"
        {
            Some(repo::verified_wallet(&tx, actor, "ethereum").await?)
        } else {
            None
        };
        let (output_network, mut output_asset_id, usdt_payee) = accepted_destination(
            direction,
            &terms,
            default_usdt_payee.as_deref(),
            destination,
        )?;
        let (usdt_payer, ever_payer, ever_payee) = match direction {
            Direction::Buy => (Some(usdt_address), taker_ever, seller_ever),
            Direction::Sell => {
                let payer = if super::config::evm_chain_id(&payer_network).is_some() {
                    Some(repo::verified_wallet(&tx, actor, "ethereum").await?)
                } else {
                    // The handoff binds the signing address on the booked network.
                    None
                };
                (payer, seller_ever, taker_ever)
            }
        };
        ensure_no_tron_route(&payer_network, &output_network)?;
        let mut output_contract = token_contract.to_string();
        let mut fee_usdt_contract = if output_network == "ethereum" {
            Some(self.cfg.p2p_usdt().to_string())
        } else {
            None
        };
        let mut fee_usdt_asset_id = None;
        let output_chain_id = super::config::evm_chain_id(&output_network);
        if output_network != "ethereum"
            || output_asset_id.is_some()
            || (payer_network == output_network && payer_asset_id.is_some())
        {
            let provider = self.near_intents.as_ref().ok_or(Error::RouteUnavailable)?;
            let output_asset = Asset::new(stablecoin.symbol(), Some(&output_network))
                .map_err(|_| invalid("unsupported stablecoin receiving network"))?;
            let token_result = match output_asset_id.as_deref() {
                Some(asset_id) => provider.token_for_asset_id(&output_asset, asset_id).await,
                None => provider.token_for_asset(&output_asset).await,
            };
            let token = token_result
                .map_err(|_| invalid("stablecoin is unavailable on the selected network"))?;
            if !token.symbol.eq_ignore_ascii_case(stablecoin.symbol())
                || token.decimals != Some(6)
                || (output_network == "ethereum"
                    && token
                        .contract_address
                        .as_deref()
                        .is_none_or(|address| !address.eq_ignore_ascii_case(stablecoin.contract())))
            {
                return Err(invalid("selected network token does not match the deal"));
            }
            if payer_network == output_network
                && payer_asset_id
                    .as_deref()
                    .is_some_and(|asset_id| asset_id != token.asset_id)
            {
                return Err(invalid(
                    "the same-network payment must use the booked stablecoin contract",
                ));
            }
            output_asset_id = Some(token.asset_id.clone());
            if let Some(contract) = token
                .contract_address
                .as_deref()
                .filter(|contract| !contract.trim().is_empty())
            {
                output_contract = contract.to_string();
            }
            let fee_asset = Asset::new("USDT", Some(&output_network))?;
            let fee_token = provider
                .unique_token_for_asset(&fee_asset)
                .await
                .map_err(|_| Error::RouteUnavailable)?;
            if fee_token.decimals != Some(6) {
                return Err(Error::RouteUnavailable);
            }
            fee_usdt_contract = fee_token
                .contract_address
                .as_deref()
                .filter(|contract| !contract.trim().is_empty())
                .map(str::to_string);
            fee_usdt_asset_id = Some(fee_token.asset_id);
            if fee_usdt_contract.is_none() {
                return Err(Error::RouteUnavailable);
            }
        }
        if usdt_payer.as_deref() == Some(usdt_payee.as_str()) || ever_payer == ever_payee {
            return Err(Error::Conflict(
                "offer uses the same wallet as your verified accounts".into(),
            ));
        }
        let pay_by = Utc::now() + Duration::hours(DEAL_LIFETIME_HOURS);
        // Cross-network Intents delivery is direct unless the payout wallet has
        // opted into custody. The decision is frozen into the trade body so a
        // later preference change cannot re-route an accepted deal.
        let cross_network = payer_network != output_network;
        let direct_delivery = if cross_network {
            let (custody_network, custody_address) =
                super::wallet::custody_wallet(&output_network, &usdt_payee)
                    .unwrap_or((output_network.clone(), usdt_payee.clone()));
            !repo::custody::custodial_for(&tx, &custody_network, &custody_address).await?
        } else {
            false
        };
        let temp_plan = if self.cfg.temp_wallets
            && self.p2p_direct_network_available(&payer_network)
            && (payer_network == output_network || self.near_intents.is_some())
        {
            super::temp_wallet::plan(&payer_network, &output_network, direct_delivery)?
        } else {
            None
        };
        if let Some(wallets) = &temp_plan {
            for (_, chain) in wallets {
                if *chain != super::temp_wallet::Chain::Everscale {
                    self.temp_treasury_gas_preflight(chain.id()).await?;
                }
            }
        }
        // Same-network payouts are signed directly from the temporary wallet, so
        // Accept no longer requires the treasury to front the stablecoin net.
        // Treasury gas is still preflighted above.
        let routed_source = if cross_network && (direction == Direction::Buy || temp_plan.is_some())
        {
            let provider = self.near_intents.as_ref().ok_or(Error::RouteUnavailable)?;
            let source_asset = Asset::new(stablecoin.symbol(), Some(&payer_network))
                .map_err(|_| invalid("unsupported stablecoin paying network"))?;
            let token_result = match payer_asset_id.as_deref() {
                Some(asset_id) => provider.token_for_asset_id(&source_asset, asset_id).await,
                None => provider.token_for_asset(&source_asset).await,
            };
            let token = token_result.map_err(|_| Error::RouteUnavailable)?;
            if token.decimals != Some(6) || !token.symbol.eq_ignore_ascii_case(stablecoin.symbol())
            {
                return Err(invalid(
                    "selected paying network token does not match the deal",
                ));
            }
            let contract = token
                .contract_address
                .filter(|contract| !contract.trim().is_empty())
                .ok_or(Error::RouteUnavailable)?;
            let output_asset = Asset::new(stablecoin.symbol(), Some(&output_network))
                .map_err(|_| invalid("unsupported stablecoin receiving network"))?;
            if (payer_network == "ethereum"
                && !contract.eq_ignore_ascii_case(stablecoin.contract()))
                || !provider.route_available(&source_asset, &output_asset).await
            {
                return Err(Error::RouteUnavailable);
            }
            Some((contract, Some(token.asset_id)))
        } else {
            None
        };
        let temp_token = if temp_plan.is_none() {
            None
        } else if cross_network {
            routed_source
        } else {
            Some((output_contract.clone(), payer_asset_id.clone()))
        };
        let mut body = json!({
            "direction": direction,
            "stablecoin": stablecoin.symbol(),
            "ever_amount": terms["ever_amount"], "usdt_amount": terms["usdt_amount"],
            "ever_units": terms["ever_units"], "usdt_units": terms["usdt_units"],
            "usdt_payer": usdt_payer, "usdt_payee": usdt_payee,
            "stablecoin_network": output_network,
            "stablecoin_asset_id": output_asset_id,
            "payer_network": payer_network, "payer_asset_id": payer_asset_id,
            "ever_payer": ever_payer, "ever_payee": ever_payee,
            "fee_payer_actor": fee_payer_actor,
            "usdt_contract": output_contract,
            "stablecoin_contract": output_contract,
            "fee_usdt_contract": fee_usdt_contract,
            "fee_usdt_asset_id": fee_usdt_asset_id,
            "stablecoin_chain_id": output_chain_id,
            "ethereum_chain_id": 1,
            "ever_network_id": 42,
            "fee_policy": fee_policy,
        });
        if cross_network {
            body["intents_delivery"] = json!(if direct_delivery {
                "direct"
            } else {
                "custodial"
            });
        }
        let id = Uuid::new_v4();
        let temp_wallet = match (temp_plan, temp_token) {
            (Some(plan), Some((token, asset_id))) => {
                let mut wallets = Vec::with_capacity(plan.len());
                for (role, chain) in plan {
                    let pooled = if matches!(
                        role,
                        super::temp_wallet::Role::Usd | super::temp_wallet::Role::UsdIn
                    ) {
                        repo::temp_wallets::lock_pool_slot(&tx, chain.id()).await?
                    } else {
                        None
                    };
                    let (material, sealed, address, wallet_id) = if let Some(slot) = pooled {
                        let seed = super::temp_wallet::open(
                            &self.secrets_key,
                            &slot.salt,
                            &slot.key_ciphertext,
                        )?;
                        let derivation_index = u32::try_from(slot.derivation_index)
                            .map_err(|_| invalid("temporary wallet derivation index is invalid"))?;
                        let material = super::temp_wallet::WalletMaterial::from_seed(
                            chain,
                            &seed[..],
                            derivation_index,
                            false,
                        )?;
                        (material, None, slot.address, Some(slot.id))
                    } else {
                        let material = super::temp_wallet::WalletMaterial::generate(chain)?;
                        let sealed = super::temp_wallet::seal(&self.secrets_key, material.seed())?;
                        let address = material.address()?;
                        (material, Some(sealed), address, None)
                    };
                    let mut wallet = json!({
                        "role": role.as_str(),
                        "chain": chain.id(),
                        "address": address,
                        "status": "awaiting_payment",
                    });
                    if matches!(
                        role,
                        super::temp_wallet::Role::Usd | super::temp_wallet::Role::UsdIn
                    ) {
                        wallet["token"] = json!(token);
                        wallet["asset_id"] = json!(asset_id);
                    }
                    wallets.push((role, chain, address, sealed, material, wallet, wallet_id));
                }
                let primary = wallets
                    .iter()
                    .find(|entry| {
                        matches!(
                            entry.0,
                            super::temp_wallet::Role::Usd | super::temp_wallet::Role::UsdIn
                        )
                    })
                    .ok_or_else(|| invalid("temporary wallet plan has no USD wallet"))?;
                body["temp_wallet"] = primary.5.clone();
                body["temp_wallets"] = json!(wallets
                    .iter()
                    .map(|entry| entry.5.clone())
                    .collect::<Vec<_>>());
                if cross_network {
                    // A catalog match does not guarantee delivery on the destination chain.
                    let net = amount::integer(
                        body["fee_policy"]["net_units"]
                            .as_str()
                            .ok_or_else(|| invalid("deal fee terms are malformed"))?,
                    )?;
                    let (_, required) = self
                        .temp_intents_quote(&body, primary.1.id(), &primary.2, net, true)
                        .await?;
                    super::p2p_fee::book_intents_cost(&mut body["fee_policy"], required)?;
                    tracing::debug!(trade=%id, net, required, gross=?body["fee_policy"]["gross_units"], "otc.p2p.intents_deposit_booked");
                }
                Some(wallets)
            }
            _ => None,
        };
        repo::p2p::mark_offer_taken(&tx, &offer_id).await?;
        repo::p2p::insert_trade(&tx, &id, &offer_id, &owner, actor, &body, key, &pay_by).await?;
        if let Some(wallets) = temp_wallet {
            let mut primary = None;
            for (role, chain, address, sealed, material, _, pooled_id) in wallets {
                let wallet_id = if let Some(wallet_id) = pooled_id {
                    repo::temp_wallets::attach_pool_slot(&tx, &wallet_id, &id, role.as_str())
                        .await?;
                    wallet_id
                } else {
                    let wallet_id = Uuid::new_v4();
                    let sealed = sealed.ok_or_else(|| {
                        invalid("new temporary wallet is missing encrypted key material")
                    })?;
                    repo::temp_wallets::insert(
                        &tx,
                        &wallet_id,
                        Some(&id),
                        role.as_str(),
                        chain.id(),
                        &address,
                        material.derivation_index(),
                        &sealed.salt,
                        &sealed.ciphertext,
                        None,
                        false,
                    )
                    .await?;
                    wallet_id
                };
                if matches!(
                    role,
                    super::temp_wallet::Role::Usd | super::temp_wallet::Role::UsdIn
                ) {
                    primary = Some(wallet_id);
                }
            }
            let wallet_id =
                primary.ok_or_else(|| invalid("temporary wallet plan has no USD wallet"))?;
            repo::temp_wallets::insert_settlement(&tx, &id, &wallet_id).await?;
        }
        tracing::info!(trade=%id, offer=%offer_id, taker=actor, "otc.p2p.accepted");
        let row = repo::p2p::trade_by_id(&tx, &id).await?;
        let result = deal_view(&tx, &row, actor).await?;
        tx.commit().await?;
        Ok(result)
    }
    pub(crate) async fn p2p_trades(&self, actor: &str) -> Result<Value> {
        let client = self.pool.get().await?;
        let rows = repo::p2p::trades_by_actor(&client, actor).await?;
        let ids = rows
            .iter()
            .map(|row| row.get::<_, Uuid>("id"))
            .collect::<Vec<_>>();
        let attempts = self.p2p_attempts(&ids).await?;
        let mut deals = Vec::with_capacity(rows.len());
        for row in &rows {
            let id: Uuid = row.get("id");
            let mut deal = deal_view_with(
                &client,
                row,
                actor,
                attempts
                    .iter()
                    .filter(|(trade, _)| *trade == id)
                    .map(|(_, attempt)| attempt.clone())
                    .collect(),
            )
            .await?;
            deal["fee_collected"] = json!(repo::p2p::fee_collected(&client, &id)
                .await
                .unwrap_or(false));
            deals.push(deal);
        }
        Ok(json!({"deals": deals}))
    }
    pub(crate) async fn p2p_deal(&self, actor: &str, id: Uuid) -> Result<Value> {
        let client = self.pool.get().await?;
        let row = repo::p2p::trade_by_actor(&client, &id, actor)
            .await?
            .ok_or(Error::NotFound)?;
        let attempts = self.p2p_attempts(&[id]).await?;
        let mut deal = deal_view_with(
            &client,
            &row,
            actor,
            attempts
                .iter()
                .map(|(_, attempt)| attempt.clone())
                .collect(),
        )
        .await?;
        deal["fee_collected"] = json!(repo::p2p::fee_collected(&client, &id)
            .await
            .unwrap_or(false));
        Ok(
            json!({"deal": deal, "attempts": attempts.into_iter().map(|(_, attempt)| attempt).collect::<Vec<_>>()}),
        )
    }
    pub(crate) async fn p2p_confirm(&self, actor: &str, id: Uuid) -> Result<Value> {
        if !self.p2p_available() {
            return Err(Error::Disabled);
        }
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        let row = repo::p2p::lock_trade_by_actor(&tx, &id, actor)
            .await?
            .ok_or(Error::NotFound)?;
        let state: String = row.get("state");
        if state == "delivery_pending" {
            if let Some(temp_state) = repo::temp_wallets::settlement_state(&tx, &id).await? {
                if !matches!(temp_state.as_str(), "settled" | "fee_retained") {
                    return Err(Error::Conflict(
                        "the temporary wallet payout is still processing".into(),
                    ));
                }
            }
        }
        if state == "payment_pending" || state == "delivery_pending" {
            let owner: String = row.get("owner_actor");
            let row = if owner == actor {
                repo::p2p::confirm_by_owner(&tx, &id).await?
            } else {
                repo::p2p::confirm_by_taker(&tx, &id).await?
            };
            let deal = deal_view(&tx, &row, actor).await?;
            tx.commit().await?;
            tracing::info!(trade=%id, actor, "otc.p2p.confirmed");
            Ok(deal)
        } else {
            let deal = deal_view(&tx, &row, actor).await?;
            tx.commit().await?;
            Ok(deal)
        }
    }
    async fn p2p_attempts(&self, ids: &[Uuid]) -> Result<Vec<(Uuid, Value)>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let client = self.pool.get().await?;
        // Failed transfers are listed too: a leg that the chain rejected is something the
        // trader has to see and retry, not a silent reset back to "send".
        repo::p2p::attempts_by_trades(&client, ids).await
    }
    pub(super) fn deal_leg(&self, body: &Value, kind: &str) -> Result<Leg> {
        self.funding_leg(body, kind, false)
    }

    pub(super) fn funding_leg(&self, body: &Value, kind: &str, external: bool) -> Result<Leg> {
        let text = |key: &str| body[key].as_str().unwrap_or_default().to_string();
        let (chain, amount, sender, recipient) = match kind {
            "payment" => {
                let temp = body["temp_wallet"]["address"]
                    .as_str()
                    .or_else(|| body["vault_order"].as_str());
                (
                    body["temp_wallet"]["chain"]
                        .as_str()
                        .or_else(|| body["stablecoin_network"].as_str())
                        .unwrap_or("ethereum"),
                    if temp.is_some() {
                        // Escrow receives the gross amount including fees.
                        body["fee_policy"]["gross_units"]
                            .as_str()
                            .map(str::to_string)
                            .unwrap_or_else(|| text("usdt_units"))
                    } else {
                        body["fee_policy"]["net_units"]
                            .as_str()
                            .unwrap_or_else(|| body["usdt_units"].as_str().unwrap_or_default())
                            .to_string()
                    },
                    text("usdt_payer"),
                    temp.map(str::to_string)
                        .unwrap_or_else(|| text("usdt_payee")),
                )
            }
            "payout" => (
                "everscale",
                text("ever_units"),
                text("ever_payer"),
                Self::temp_ever_address(body).unwrap_or_else(|| text("ever_payee")),
            ),
            _ => return Err(invalid("invalid transfer kind")),
        };
        if (!external && sender.is_empty()) || recipient.is_empty() || sender == recipient {
            return Err(invalid("deal legs require distinct wallets"));
        }
        let transfer_amount = if chain == "everscale" {
            amount::integer(&amount)?
                .checked_add(amount::units(&self.cfg.p2p_ever_fee_reserve, 9)?)
                .ok_or_else(|| invalid("EVER network cost overflow"))?
                .to_string()
        } else {
            amount.clone()
        };
        Ok(Leg {
            chain: chain.into(),
            amount,
            transfer_amount,
            sender,
            recipient,
        })
    }
    /// The deal's `ever` temporary wallet, when Accept reserved one. The EVER
    /// payer deposits there and the worker forwards it after the USD net is
    /// delivered; without a reserved row the legacy direct payout applies.
    fn temp_ever_address(body: &Value) -> Option<String> {
        body.get("temp_wallets")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .find(|wallet| wallet["role"] == json!("ever"))
            .and_then(|wallet| wallet["address"].as_str())
            .map(str::to_string)
    }

    /// Whether the accrued service fee can be transferred as plain USDT on the
    /// network the payer already used, without a provider route.
    async fn p2p_fee_pays_directly(&self, actor: &str, id: Uuid) -> Result<bool> {
        let client = self.pool.get().await?;
        let body = match repo::p2p::trade_body_by_actor(&client, &id, actor).await {
            Ok(body) => body,
            Err(Error::NotFound) => return Ok(false),
            Err(error) => return Err(error),
        };
        let payment = repo::p2p::verified_payment_instructions(&client, &id).await?;
        Ok(self.fee_collection(&body, &payment).is_some())
    }
    /// Network and token contract for a fee transfer that skips the bridge.
    ///
    /// The fee is plain USDT, so collecting it on the payer's own network keeps
    /// the exact amount and stays clear of the provider's minimum swap size,
    /// which is far above a 3% fee on a small deal. A payer who did not send
    /// USDT themselves (for example a USDC payment) still needs the route.
    fn fee_collection(&self, body: &Value, payment: &Value) -> Option<(String, String)> {
        let network = fee_source_network(payment)?;
        if !self.p2p_direct_network_available(&network)
            || !self.cfg.fee_recipients.contains_key(&network)
        {
            return None;
        }
        let deal_network = body["stablecoin_network"].as_str().unwrap_or("ethereum");
        // The contract must be the exact token the payer already moved, so a
        // same-ticker lookalike can never be forwarded as the service fee.
        let contract = payment_token_contract(payment)
            .map(str::to_string)
            .or_else(|| {
                (network == deal_network)
                    .then(|| body["fee_usdt_contract"].as_str().map(str::to_string))
                    .flatten()
            })
            .or_else(|| (network == "ethereum").then(|| self.cfg.p2p_usdt().to_string()))?;
        Some((network, contract))
    }
    pub(crate) async fn p2p_prepare(
        &self,
        actor: &str,
        id: Uuid,
        key: &str,
        request: impl Into<DealPrepareRequest>,
    ) -> Result<Value> {
        let request = request.into();
        let _ = request.source_amount.as_deref();
        if request.kind == "fee" {
            let client = self.pool.get().await?;
            if repo::p2p::trade_body_by_actor(&client, &id, actor)
                .await
                .is_ok_and(|body| body.get("temp_wallet").is_some())
            {
                return Err(Error::Conflict(
                    "the service fee is withheld on the temporary wallet".into(),
                ));
            }
        }
        if request.kind == "near-intents-fee" {
            return self.p2p_prepare_near_intents_fee(actor, id, key).await;
        }
        if request.kind == "near-intents" {
            let source_asset = request
                .source_asset
                .as_deref()
                .ok_or_else(|| invalid("source asset is required"))?;
            let source_address = request
                .source_address
                .as_deref()
                .ok_or_else(|| invalid("source address is required"))?;
            return self
                .p2p_prepare_near_intents(
                    actor,
                    id,
                    key,
                    source_asset,
                    request.source_asset_id.as_deref(),
                    source_address,
                    request.slippage_bps.unwrap_or(100),
                )
                .await;
        }
        // The service fee is plain USDT, so it is sent on the network the payer
        // already used. Bridging a 3% fee costs a route and hits the provider's
        // minimum swap size on small deals; only a payer who did not send USDT
        // themselves still needs the routed fee.
        if request.kind == "fee" && !self.p2p_fee_pays_directly(actor, id).await? {
            return self.p2p_prepare_near_intents_fee(actor, id, key).await;
        }
        let kind = request.kind.as_str();
        if !self.p2p_available() {
            return Err(Error::Disabled);
        }
        if !["payment", "payout", "fee"].contains(&kind) {
            return Err(invalid("invalid transfer kind"));
        }
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        let row = repo::p2p::lock_trade_by_actor(&tx, &id, actor)
            .await?
            .ok_or(Error::NotFound)?;
        let mut body: Value = row.get("body");
        if kind == "payment" {
            let expected_payer = match body["direction"].as_str() {
                Some("sell") => row.get::<_, String>("taker_actor"),
                Some("buy") => row.get::<_, String>("owner_actor"),
                _ => return Err(invalid("deal direction is malformed")),
            };
            if actor != expected_payer {
                return Err(Error::Unauthorized);
            }
        }
        if let Some((existing_id, existing_state, existing_instructions)) =
            repo::p2p::attempt_by_key(&tx, &id, kind, key).await?
        {
            let mut result = deal_view(&tx, &row, actor).await?;
            result["attempt"] = json!({
                "id": existing_id,
                "state": existing_state,
                "instructions": existing_instructions,
            });
            tx.commit().await?;
            return Ok(result);
        }
        let state: String = row.get("state");
        let pay_by: DateTime<Utc> = row.get("pay_by");
        // A temporary-wallet payment is signed on the payer's own network, even
        // when the deal's stablecoin settles on a different destination chain.
        let network = body["temp_wallet"]["chain"]
            .as_str()
            .or_else(|| {
                body.get("temp_wallet")
                    .and_then(|_| body["payer_network"].as_str())
            })
            .or_else(|| body["stablecoin_network"].as_str())
            .unwrap_or("ethereum")
            .to_string();
        let mut payer_changed = false;
        // A non-EVM direct payment is signed by the booked wallet itself; the
        // transfer evidence, not an Ethereum login wallet, proves control.
        let direct_non_evm_payment = kind == "payment"
            && super::config::evm_chain_id(&network).is_none()
            && self.p2p_direct_network_available(&network);
        if kind == "payment"
            && super::config::evm_chain_id(&network).is_none()
            && !direct_non_evm_payment
        {
            return Err(Error::Conflict(
                "this payment requires a supported conversion route".into(),
            ));
        }
        if direct_non_evm_payment {
            let booked = body["usdt_payer"].as_str().unwrap_or_default();
            let needs_binding = body["direction"] == "sell"
                && body["payer_wallet_bound"].as_bool() != Some(true)
                && (booked.is_empty() || super::wallet::address("ethereum", booked).is_ok());
            if needs_binding {
                let address = request
                    .source_address
                    .as_deref()
                    .ok_or_else(|| invalid("connect the payment wallet on the booked network"))?;
                let (_, address) = super::wallet::custody_wallet(&network, address)?;
                let same_payee = body["usdt_payee"]
                    .as_str()
                    .and_then(|payee| super::wallet::custody_wallet(&network, payee).ok())
                    .is_some_and(|(_, payee)| payee == address);
                if body["stablecoin_network"].as_str() == Some(network.as_str()) && same_payee {
                    return Err(Error::Conflict(
                        "the payer and payee must use different wallets".into(),
                    ));
                }
                body["usdt_payer"] = json!(address);
                body["payer_wallet_bound"] = json!(true);
                payer_changed = true;
            } else {
                let booked = super::wallet::custody_wallet(&network, booked)?.1;
                if let Some(requested) = &request.source_address {
                    if super::wallet::custody_wallet(&network, requested)?.1 != booked {
                        return Err(Error::Conflict(
                            "the connected wallet differs from the booked payer".into(),
                        ));
                    }
                }
            }
        }
        // Wallet freshness proves the signing party controls the booked sender
        // address. A non-EVM direct payment is proven by its signed transfer, so
        // it does not require an Ethereum login wallet.
        let verified = if kind == "payout" {
            self.wallet(actor, "everscale").await?
        } else if direct_non_evm_payment || kind == "fee" {
            // The fee leg sender follows the verified payment leg below; a
            // non-EVM payer may not have an Ethereum login wallet.
            body["usdt_payer"].as_str().unwrap_or_default().to_string()
        } else {
            self.wallet(actor, "ethereum").await?
        };
        if kind == "payment"
            && !direct_non_evm_payment
            && !self.p2p_direct_network_available(&network)
        {
            return Err(Error::Conflict(
                "this payment requires a supported conversion route".into(),
            ));
        }
        if kind != "fee" {
            let payer_field = if kind == "payment" {
                "usdt_payer"
            } else {
                "ever_payer"
            };
            if body[payer_field] != json!(verified) && !direct_non_evm_payment {
                return Err(Error::Unauthorized);
            }
        }
        let fee_collected = repo::p2p::fee_collected(&tx, &id).await?;
        let allowed = match state.as_str() {
            "payment_pending" => {
                kind == "payment"
                    && Utc::now() <= pay_by
                    && (body["usdt_payer"] == json!(verified) || direct_non_evm_payment)
            }
            // The stablecoin leg is already verified and the counterparty has paid.
            // Refusing a late EVER delivery would strand those funds, so the
            // nominal payout deadline is advisory once the deal is here.
            "delivery_pending" => {
                (kind == "payout"
                    && (fee_collected
                        || body.get("temp_wallet").is_some()
                        || body.get("temp_wallets").is_some()))
                    || (kind == "fee" && body["fee_payer_actor"] == json!(actor))
            }
            "completed" => kind == "fee",
            _ => false,
        };
        if !allowed {
            let message = match state.as_str() {
                "payment_pending" if kind == "payout" => {
                    "the EVER transfer becomes available after the stablecoin payment is verified"
                }
                "payment_pending" => "the stablecoin payment window has expired",
                "delivery_pending" if kind == "payout" && !fee_collected => {
                    "the service fee must be verified before EVER payout"
                }
                "delivery_pending" => "the EVER transfer is unavailable for this deal",
                "completed" if kind != "fee" => "this deal is already closed",
                "cancelled" | "expired" => "this deal is already closed",
                _ => "transfer is unavailable in the current deal state",
            };
            return Err(Error::Conflict(message.into()));
        }
        let mut fee_token: Option<(String, String)> = None;
        let leg = if kind == "fee" {
            let (fee_units, fee_payer, fee_asset, fee_precision) =
                repo::p2p::lock_accrued_fee_units_first(&tx, &id).await?;
            if fee_payer != actor {
                return Err(Error::Unauthorized);
            }
            if fee_asset != "USDT" || fee_precision != 6 {
                return Err(invalid(
                    "service fee must be denominated in six-decimal USDT",
                ));
            }
            let payment_instructions = repo::p2p::verified_payment_instructions(&tx, &id).await?;
            let (fee_network, contract) = self
                .fee_collection(&body, &payment_instructions)
                .ok_or_else(|| {
                    Error::Conflict("this service fee requires a supported conversion route".into())
                })?;
            let recipient = self
                .cfg
                .fee_recipients
                .get(fee_network.as_str())
                .ok_or_else(|| {
                    Error::Conflict(
                        "service-fee recipient is not configured for this network".into(),
                    )
                })?;
            crate::route_execution::validate_otc_wallet_address(&fee_network, recipient)
                .map_err(|_| invalid("invalid service-fee recipient for the payment network"))?;
            let fee_sender = payment_instructions["leg"]["sender"]
                .as_str()
                .unwrap_or(verified.as_str());
            fee_token = Some((fee_network.clone(), contract));
            fee_leg(&fee_network, &fee_units, fee_sender, recipient)?
        } else {
            self.deal_leg(&body, kind)?
        };
        if repo::p2p::unresolved_attempt(&tx, &id, kind).await? {
            return Err(Error::Conflict(
                "this deal leg already has an unresolved attempt".into(),
            ));
        }
        let (call, checkpoint) = self.direct_call(&body, kind, &leg, &fee_token).await?;
        // The fixed Ethereum USDT contract already matches the fee asset.
        // Legacy direct deals may lack a provider asset ID.
        let fixed_ethereum_usdt = leg.chain == "ethereum"
            && call["to"]
                .as_str()
                .is_some_and(|token| token.eq_ignore_ascii_case(super::config::USDT));
        let fee_preflight = if kind == "payment"
            && body.get("temp_wallet").is_none()
            && !fixed_ethereum_usdt
        {
            let source_network = body["stablecoin_network"].as_str().unwrap_or("ethereum");
            let source_symbol = body["stablecoin"].as_str().unwrap_or("USDT");
            let source_asset = Asset::new(source_symbol, Some(source_network))?;
            let fee_asset = Asset::new("USDT", Some(source_network))?;
            let provider = self.near_intents.as_ref().ok_or(Error::Disabled)?;
            let source_asset_id = body["stablecoin_asset_id"]
                .as_str()
                .ok_or_else(|| invalid("payment source asset id is missing"))?;
            let source_token = provider
                .token_for_asset_id(&source_asset, source_asset_id)
                .await
                .map_err(|_| invalid("payment source asset is no longer available"))?;
            let fee_token = provider
                .unique_token_for_asset(&fee_asset)
                .await
                .map_err(|_| Error::RouteUnavailable)?;
            let direct_fee_transfer = direct_fee_transfer_supported(
                &source_asset,
                &fee_asset,
                source_network,
                self.p2p_direct_network_available(source_network),
                source_token.asset_id == fee_token.asset_id,
            );
            if direct_fee_transfer {
                None
            } else {
                let recipient = self.cfg.fee_recipients.get(source_network).ok_or_else(|| {
                    Error::Conflict(
                        "service-fee recipient is not configured for the deal network".into(),
                    )
                })?;
                crate::route_execution::validate_otc_wallet_address(source_network, recipient)
                    .map_err(|_| invalid("invalid service-fee recipient for the deal network"))?;
                if fee_token.decimals != Some(6)
                    || !provider.route_available(&source_asset, &fee_asset).await
                {
                    return Err(Error::RouteUnavailable);
                }
                let fee_units = amount::integer(
                    body["fee_policy"]["fee_units"]
                        .as_str()
                        .ok_or_else(|| invalid("deal fee terms are malformed"))?,
                )?;
                let quote = provider
                    .dry_executable_quote(NearQuoteRequest {
                        from: source_asset.clone(),
                        to: fee_asset.clone(),
                        origin_asset_id: Some(source_token.asset_id.clone()),
                        destination_asset_id: Some(fee_token.asset_id.clone()),
                        amount: Amount::new(amount::decimal(fee_units, 6), fee_asset.clone())?,
                        recipient: recipient.to_string(),
                        refund_to: leg.sender.clone(),
                        slippage_bps: 0,
                        app_fees: Vec::new(),
                        dry: true,
                    })
                    .await
                    .map_err(|error| {
                        tracing::warn!(trade=%id, error=%error, "OTC fee route preflight failed");
                        route_floor_conflict(&error, "the service fee", fee_units)
                    })?;
                let source_decimals = source_token.decimals.ok_or(Error::RouteUnavailable)?;
                if !fee_preflight_matches(
                    &quote.output.value,
                    &quote.input.value,
                    fee_units,
                    u32::from(source_decimals),
                ) {
                    return Err(Error::RouteUnavailable);
                }
                Some(json!({
                    "source_asset": source_asset,
                    "source_asset_id": source_token.asset_id,
                    "source_amount": quote.input.value,
                    "destination_asset": fee_asset,
                    "expected_output": quote.output.value,
                    "expected_fee": quote.fee.as_ref().map(|route_fee| json!({
                        "asset": route_fee.asset.to_string(),
                        "amount": route_fee.value,
                    })),
                }))
            }
        } else {
            None
        };
        let fee_source_address = (kind == "payment").then(|| leg.sender.clone());
        let fee_source_network = body["stablecoin_network"].as_str().unwrap_or("ethereum");
        // Link a custodial payment to the wallet row that will hold the deposit,
        // so staff can find the address, its ciphertext row and settlement state
        // from the attempt alone (spec §6.1 step 12).
        let temp_wallet_id = if kind == "payment" {
            repo::temp_wallets::for_trade(&tx, &id)
                .await?
                .into_iter()
                .find(|wallet| {
                    wallet.chain == leg.chain && matches!(wallet.role.as_str(), "usd" | "usd_in")
                })
                .map(|wallet| wallet.id)
        } else {
            None
        };
        let attempt = Uuid::new_v4();
        let instructions = json!({
            "leg": leg, "call": call, "checkpoint": checkpoint,
            "temp_wallet_id": temp_wallet_id,
            "stablecoin": if kind == "fee" { json!("USDT") } else { body.get("stablecoin").cloned().unwrap_or(json!("USDT")) },
            "fee_source_asset": if kind == "payment" { Some(format!("{}@{fee_source_network}", body["stablecoin"].as_str().unwrap_or("USDT"))) } else { None },
            "fee_source_asset_id": if kind == "payment" { body.get("stablecoin_asset_id").cloned() } else { None },
            "fee_source_address": fee_source_address,
            "fee_network": fee_token.as_ref().map(|(network, _)| network.clone()),
            "fee_preflight": fee_preflight,
            "attempt_id": attempt, "trade_id": id, "kind": kind,
            "submit_path": format!("/p2p/attempts/{attempt}/reference"),
            "prepared_at": Utc::now(),
        });
        if payer_changed {
            tx.execute(
                "UPDATE otc_p2p_trades SET body=$2, updated_at=now() WHERE id=$1",
                &[&id, &body],
            )
            .await?;
        }
        repo::p2p::insert_attempt(
            &tx,
            &attempt,
            &id,
            kind,
            actor,
            &leg.chain,
            &instructions,
            key,
            temp_wallet_id.as_ref(),
        )
        .await?;
        tracing::info!(trade=%id, attempt=%attempt, kind, actor, "otc.p2p.handoff");
        let row = repo::p2p::trade_by_id(&tx, &id).await?;
        let mut result = deal_view(&tx, &row, actor).await?;
        result["attempt"] =
            json!({"id": attempt, "state": "prepared", "instructions": instructions});
        tx.commit().await?;
        Ok(result)
    }
    pub(super) async fn direct_call(
        &self,
        body: &Value,
        kind: &str,
        leg: &Leg,
        fee_token: &Option<(String, String)>,
    ) -> Result<(Value, Value)> {
        let evm_net = if kind == "payout" || super::config::evm_chain_id(&leg.chain).is_none() {
            None
        } else if kind == "payment" {
            match body.get("temp_wallet") {
                Some(temp) => {
                    let chain = temp["chain"].as_str().unwrap_or(leg.chain.as_str());
                    let chain_id = super::config::evm_chain_id(chain).ok_or_else(|| {
                        invalid("temporary wallet network is not an OTC EVM network")
                    })?;
                    let rpcs = self
                        .cfg
                        .p2p_evm_rpcs(chain)
                        .filter(|endpoints| endpoints.len() >= 2)
                        .ok_or_else(|| invalid("two independent OTC EVM endpoints are required"))?;
                    let token = temp["token"]
                        .as_str()
                        .ok_or_else(|| invalid("temporary wallet token is missing"))?;
                    Some(super::chain::EvmNet {
                        rpcs: rpcs.to_vec(),
                        chain_id,
                        usdt: token.to_string(),
                    })
                }
                None => Some(self.p2p_net(body)?),
            }
        } else if let Some((fee_network, contract)) = fee_token {
            // The fee is collected on the payer's own EVM network, which is not
            // necessarily the network the deal settles on.
            let chain_id = super::config::evm_chain_id(fee_network)
                .ok_or_else(|| invalid("service fee network is not an OTC EVM network"))?;
            let rpcs = self
                .cfg
                .p2p_evm_rpcs(fee_network)
                .filter(|endpoints| endpoints.len() >= 2)
                .ok_or_else(|| invalid("two independent OTC EVM endpoints are required"))?;
            Some(super::chain::EvmNet {
                rpcs: rpcs.to_vec(),
                chain_id,
                usdt: contract.clone(),
            })
        } else {
            Some(self.p2p_net(body)?)
        };
        let call = match (kind, &evm_net) {
            ("payout", _) => {
                // A deal's `ever` temporary wallet has no deployed code until its
                // first outgoing message, so a bounceable deposit would be
                // returned to the payer and the deal could never be funded.
                // Direct payouts to a customer wallet stay bounceable.
                let bounceable =
                    Self::temp_ever_address(body).is_none_or(|temp| temp != leg.recipient);
                json!({"family":"everscale","sender":leg.sender,"recipient":leg.recipient,"amount":leg.transfer_amount,"bounce":bounceable})
            }
            (_, Some(net)) => {
                if super::chain::number(&self.evm_agree(net, "eth_chainId", json!([])).await?)?
                    != u128::from(net.chain_id)
                {
                    return Err(invalid("wrong EVM network"));
                }
                let nonce = if leg.sender.is_empty() || body["qr_deposit"] == true {
                    None
                } else {
                    Some(format!(
                        "0x{:x}",
                        self.evm_pending_nonce(net, &leg.sender).await?
                    ))
                };
                let data = super::chain::ethereum::transfer_data(leg)?;
                json!({"family":"evm","chain_id":net.chain_id,"from":leg.sender,"to":net.usdt,"data":data,"value":"0x0","nonce":nonce})
            }
            (_, None) => {
                let token = if let Some((_, contract)) = fee_token {
                    contract.as_str()
                } else if kind == "payment" {
                    // A direct payment to a temporary wallet moves the token the
                    // wallet actually receives on the payer's chain, which is not
                    // necessarily the deal's settlement stablecoin contract.
                    body.get("temp_wallet")
                        .and_then(|wallet| wallet.get("token"))
                        .and_then(Value::as_str)
                        .or_else(|| {
                            body.get("stablecoin_contract")
                                .or_else(|| body.get("usdt_contract"))
                                .and_then(Value::as_str)
                        })
                        .ok_or_else(|| invalid("deal token is missing"))?
                } else {
                    body.get("stablecoin_contract")
                        .or_else(|| body.get("usdt_contract"))
                        .and_then(Value::as_str)
                        .ok_or_else(|| invalid("deal token is missing"))?
                };
                match leg.chain.as_str() {
                    "tron" => super::chain::tron::call(leg, token),
                    "ton" => super::chain::ton::call(leg, token),
                    "solana" => super::chain::solana::call(leg, token),
                    "near" => super::chain::near::call(leg, token),
                    _ => {
                        return Err(Error::Conflict(
                            "direct settlement is not configured for this network".into(),
                        ));
                    }
                }
            }
        };
        let checkpoint = match &evm_net {
            Some(net) => {
                json!({"block": format!("0x{:x}", self.evm_finalized_height(net).await?)})
            }
            None => Value::Null,
        };
        Ok((call, checkpoint))
    }
    async fn p2p_prepare_near_intents(
        &self,
        actor: &str,
        id: Uuid,
        key: &str,
        source_asset: &str,
        source_asset_id: Option<&str>,
        source_address: &str,
        slippage_bps: u32,
    ) -> Result<Value> {
        if !self.p2p_available() {
            return Err(Error::Disabled);
        }
        if key.trim().is_empty() || key.len() > 128 {
            return Err(invalid("Idempotency-Key required (1–128 characters)"));
        }
        let from = Asset::parse(source_asset).map_err(|_| invalid("unsupported source asset"))?;
        let network = from
            .location
            .as_deref()
            .ok_or_else(|| invalid("source asset must include its network"))?;
        if !crate::route_execution::supports_otc_wallet_network(network) {
            return Err(invalid("source network has no OTC wallet executor"));
        }
        crate::route_execution::validate_otc_wallet_address(network, source_address)
            .map_err(|_| invalid("invalid source wallet address"))?;
        let mut client = self.pool.get().await?;
        let body = repo::p2p::trade_body_by_actor(&client, &id, actor).await?;
        let stablecoin = super::public_offers::Stablecoin::from_terms(&body)?;
        let output_network = body["stablecoin_network"].as_str().unwrap_or("ethereum");
        let to = Asset::new(stablecoin.symbol(), Some(output_network))?;
        if from == to {
            if !self.p2p_direct_network_available(network) {
                return Err(Error::Conflict(
                    "direct payment is not configured for this receiving network".into(),
                ));
            }
        }
        let tx = client.transaction().await?;
        let row = repo::p2p::lock_trade_by_actor(&tx, &id, actor)
            .await?
            .ok_or(Error::NotFound)?;
        let state: String = row.get("state");
        let body: Value = row.get("body");
        let owner: String = row.get("owner_actor");
        let taker: String = row.get("taker_actor");
        let pay_by: DateTime<Utc> = row.get("pay_by");
        let expected_payer = match body["direction"].as_str() {
            Some("sell") => taker,
            Some("buy") => owner,
            _ => return Err(invalid("deal direction is malformed")),
        };
        if actor != expected_payer {
            return Err(Error::Unauthorized);
        }
        if let Some((existing_id, existing_state, existing_instructions)) =
            repo::p2p::payment_attempt_by_key(&tx, &id, key).await?
        {
            let mut result = deal_view(&tx, &row, actor).await?;
            result["attempt"] = json!({
                "id": existing_id,
                "state": existing_state,
                "instructions": existing_instructions,
            });
            tx.commit().await?;
            return Ok(result);
        }
        if body["temp_wallet"]["address"].is_string() {
            return Err(Error::Conflict(
                "this deal must be paid to its booked temporary wallet".into(),
            ));
        }
        if state != "payment_pending" || Utc::now() > pay_by {
            return Err(Error::Conflict("stablecoin payment is unavailable".into()));
        }
        if repo::p2p::unresolved_payment_attempt(&tx, &id).await? {
            return Err(Error::Conflict(
                "this deal leg already has an unresolved attempt".into(),
            ));
        }
        let provider = self.near_intents.as_ref().ok_or(Error::Disabled)?;
        let source_asset_id = source_asset_id
            .filter(|asset_id| !asset_id.trim().is_empty())
            .ok_or_else(|| invalid("source asset id is required"))?;
        let source_token = provider
            .token_for_asset_id(&from, source_asset_id)
            .await
            .map_err(|_| invalid("selected payment asset is no longer available"))?;
        if !source_token.symbol.eq_ignore_ascii_case(&from.symbol) {
            return Err(invalid(
                "selected payment token does not match the source asset",
            ));
        }
        if !matches!(
            source_token.symbol.to_ascii_uppercase().as_str(),
            "USDT" | "USDC"
        ) {
            return Err(invalid("only USDT and USDC can fund an OTC deal"));
        }
        let decimals = source_token
            .decimals
            .ok_or_else(|| invalid("source token precision is unavailable"))?;
        let token_contract = source_token
            .contract_address
            .clone()
            .filter(|contract| !contract.trim().is_empty())
            .ok_or_else(|| invalid("source token wallet transfer is unavailable"))?;
        let destination_token_result = match body["stablecoin_asset_id"].as_str() {
            Some(asset_id) => provider.token_for_asset_id(&to, asset_id).await,
            None => provider.unique_token_for_asset(&to).await,
        };
        let destination_token = destination_token_result.map_err(|error| {
            tracing::warn!(trade=%id, error=%error, "OTC destination token is unavailable");
            Error::RouteUnavailable
        })?;
        if !destination_token
            .symbol
            .eq_ignore_ascii_case(stablecoin.symbol())
            || destination_token.decimals != Some(6)
            || (output_network == "ethereum"
                && destination_token
                    .contract_address
                    .as_deref()
                    .is_none_or(|address| !address.eq_ignore_ascii_case(stablecoin.contract())))
        {
            return Err(invalid("destination token precision is unsupported"));
        }
        let fee_asset = Asset::new("USDT", Some(output_network))?;
        let direct_payment = if super::config::evm_chain_id(network).is_some() {
            is_direct_evm_asset_match(
                &from,
                &to,
                &source_token.asset_id,
                &destination_token.asset_id,
            ) && self.p2p_direct_network_available(network)
        } else {
            from == to
                && source_token.asset_id == destination_token.asset_id
                && self.p2p_direct_network_available(network)
        };
        if from == to && !direct_payment {
            return Err(invalid(
                "source and destination token identities do not match",
            ));
        }
        if direct_payment {
            if super::config::evm_chain_id(network).is_some()
                && !source_address
                    .eq_ignore_ascii_case(body["usdt_payer"].as_str().unwrap_or_default())
            {
                return Err(Error::Conflict(
                    "the connected wallet differs from the booked payer".into(),
                ));
            }
            tx.rollback().await?;
            drop(client);
            let request = DealPrepareRequest {
                source_address: Some(source_address.to_string()),
                .."payment".into()
            };
            return Box::pin(self.p2p_prepare(actor, id, key, request)).await;
        }
        let fee_units = amount::integer(
            body["fee_policy"]["fee_units"]
                .as_str()
                .ok_or_else(|| invalid("deal fee terms are malformed"))?,
        )?;
        let fee_amount = amount::decimal(fee_units, 6);
        // A USDT payment already carries the fee asset. Collect it on the payer's
        // network later; do not preflight a 1Click bridge to the deal network —
        // a 3% fee is normally below the provider floor and blocks the deal.
        let collect_fee_on_payment_network = fee_collectible_on_payment_network(
            &from,
            network,
            self.p2p_direct_network_available(network),
            self.cfg.fee_recipients.contains_key(network),
            !token_contract.trim().is_empty(),
        );
        let fee_preflight = if collect_fee_on_payment_network {
            let fee_recipient = self.cfg.fee_recipients.get(network).ok_or_else(|| {
                Error::Conflict(
                    "service-fee recipient is not configured for the payment network".into(),
                )
            })?;
            crate::route_execution::validate_otc_wallet_address(network, fee_recipient)
                .map_err(|_| invalid("invalid service-fee recipient for the payment network"))?;
            None
        } else {
            let fee_recipient = self.cfg.fee_recipients.get(output_network).ok_or_else(|| {
                Error::Conflict(
                    "service-fee recipient is not configured for the deal network".into(),
                )
            })?;
            crate::route_execution::validate_otc_wallet_address(output_network, fee_recipient)
                .map_err(|_| invalid("invalid service-fee recipient for the deal network"))?;
            let fee_token = provider
                .unique_token_for_asset(&fee_asset)
                .await
                .map_err(|_| Error::RouteUnavailable)?;
            let direct_fee_transfer = direct_fee_transfer_supported(
                &from,
                &fee_asset,
                output_network,
                self.p2p_direct_network_available(output_network),
                source_token.asset_id == fee_token.asset_id,
            );
            if direct_fee_transfer {
                None
            } else if fee_token.decimals != Some(6)
                || fee_token
                    .contract_address
                    .as_deref()
                    .is_none_or(|address| address.trim().is_empty())
                || !provider.route_available(&from, &fee_asset).await
            {
                return Err(Error::RouteUnavailable);
            } else {
                let quote = provider
                    .dry_executable_quote(NearQuoteRequest {
                        from: from.clone(),
                        to: fee_asset.clone(),
                        origin_asset_id: Some(source_token.asset_id.clone()),
                        destination_asset_id: Some(fee_token.asset_id.clone()),
                        amount: Amount::new(fee_amount.clone(), fee_asset.clone())?,
                        recipient: fee_recipient.to_string(),
                        refund_to: source_address.to_string(),
                        slippage_bps: 0,
                        app_fees: Vec::new(),
                        dry: true,
                    })
                    .await
                    .map_err(|error| {
                        tracing::warn!(trade=%id, error=%error, "OTC fee route preflight failed");
                        route_floor_conflict(&error, "the service fee", fee_units)
                    })?;
                if !fee_preflight_matches(
                    &quote.output.value,
                    &quote.input.value,
                    fee_units,
                    u32::from(decimals),
                ) {
                    return Err(Error::RouteUnavailable);
                }
                Some(json!({
                    "source_asset": from,
                    "source_asset_id": source_token.asset_id,
                    "source_amount": quote.input.value,
                    "destination_asset": fee_asset,
                    "expected_output": quote.output.value,
                    "expected_fee": quote.fee.as_ref().map(|route_fee| json!({
                        "asset": route_fee.asset.to_string(),
                        "amount": route_fee.value,
                    })),
                }))
            }
        };
        if network == "ethereum" {
            let expected_contract = if source_token.symbol.eq_ignore_ascii_case("USDT") {
                super::config::USDT
            } else if source_token.symbol.eq_ignore_ascii_case("USDC") {
                super::config::USDC
            } else {
                return Err(invalid("only USDT and USDC can fund an OTC deal"));
            };
            if source_token
                .contract_address
                .as_deref()
                .is_none_or(|address| !address.eq_ignore_ascii_case(expected_contract))
            {
                return Err(invalid("unsupported Ethereum stablecoin contract"));
            }
        }
        let recipient = body["usdt_payee"]
            .as_str()
            .ok_or_else(|| invalid("deal recipient is missing"))?;
        let refund_to = source_address;
        let net_units = body["fee_policy"]["net_units"]
            .as_str()
            .or_else(|| body["usdt_units"].as_str())
            .ok_or_else(|| invalid("deal fee terms are malformed"))?;
        let net_units = amount::integer(net_units)?;
        let net_amount = amount::decimal(net_units, 6);
        let amount = Amount::new(net_amount.clone(), to.clone())?;
        let quote = provider
            .executable_quote(NearQuoteRequest {
                from: from.clone(),
                to: to.clone(),
                origin_asset_id: Some(source_token.asset_id.clone()),
                destination_asset_id: Some(destination_token.asset_id.clone()),
                amount,
                recipient: recipient.to_string(),
                refund_to: refund_to.to_string(),
                slippage_bps: slippage_bps.min(10_000),
                app_fees: Vec::new(),
                dry: false,
            })
            .await
            .map_err(|error| {
                tracing::warn!(trade=%id, error=%error, "OTC payment route quote failed");
                route_floor_conflict(&error, "the payment amount", net_units)
            })?;
        let deposit_address = quote
            .deposit_address
            .as_deref()
            .filter(|address| !address.trim().is_empty())
            .ok_or_else(|| invalid("Cross-network payment is temporarily unavailable"))?;
        let expires_at = quote
            .expires_at
            .unwrap_or_else(|| Utc::now() + Duration::minutes(3));
        if expires_at <= Utc::now() {
            return Err(Error::Conflict(
                "The payment quote has expired; request a new quote".into(),
            ));
        }
        let required_units = amount::integer(&net_units.to_string())?;
        let quoted_units = amount::units(&quote.output.value, 6)?;
        if quoted_units != required_units {
            return Err(Error::Conflict(
                "The route quote must match the exact deal amount".into(),
            ));
        }
        let deposit_memo = intents_memo(&quote.raw)?;
        if deposit_memo.is_some() && !matches!(network, "near" | "solana" | "ton") {
            return Err(invalid(
                "This payment requires a wallet instruction that is not supported on the selected network",
            ));
        }
        let source_amount = quote.input.value.clone();
        let leg = super::model::Leg {
            chain: network.to_string(),
            amount: amount::units(&source_amount, u32::from(decimals))?.to_string(),
            transfer_amount: amount::units(&source_amount, u32::from(decimals))?.to_string(),
            sender: source_address.to_string(),
            recipient: deposit_address.to_string(),
        };
        let attempt = Uuid::new_v4();
        let instructions = json!({
            "leg": leg,
            "stablecoin": stablecoin.symbol(),
            "source_asset": from,
            "source_network": network,
            "source_asset_id": source_token.asset_id,
            "source_decimals": decimals,
            "token_contract": token_contract,
            "source_amount": source_amount,
            "source_address": source_address,
            "destination_asset": to,
            "destination_asset_id": destination_token.asset_id,
            "destination_decimals": 6,
            "recipient": recipient,
            "refund_to": refund_to,
            "expected_output": quote.output.value,
            "expected_fee": quote.fee.as_ref().map(|fee| json!({
                "asset": fee.asset.to_string(),
                "amount": fee.value,
            })),
            "slippage_bps": slippage_bps.min(10_000),
            "minimum_output": net_amount,
            "fee_preflight": fee_preflight,
            "deposit_address": deposit_address,
            "deposit_memo": deposit_memo,
            "quote_id": quote.quote_id,
            "quote_expires_at": expires_at,
            "quote": quote.raw,
            "attempt_id": attempt,
            "trade_id": id,
            "submit_path": format!("/p2p/attempts/{attempt}/reference"),
        });

        repo::p2p::insert_near_payment_attempt(&tx, &attempt, &id, actor, &instructions, key)
            .await?;
        let trade = repo::p2p::trade_by_id(&tx, &id).await?;
        let mut result = deal_view(&tx, &trade, actor).await?;
        result["attempt"] =
            json!({"id": attempt, "state": "prepared", "instructions": instructions});
        tx.commit().await?;
        Ok(result)
    }
    async fn p2p_prepare_near_intents_fee(
        &self,
        actor: &str,
        id: Uuid,
        key: &str,
    ) -> Result<Value> {
        if !self.p2p_available() {
            return Err(Error::Disabled);
        }
        if key.trim().is_empty() || key.len() > 128 {
            return Err(invalid("Idempotency-Key required (1–128 characters)"));
        }
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        let row = repo::p2p::lock_trade_by_actor(&tx, &id, actor)
            .await?
            .ok_or(Error::NotFound)?;
        let state: String = row.get("state");
        let body: Value = row.get("body");
        if !matches!(state.as_str(), "delivery_pending" | "completed") {
            return Err(Error::Conflict(
                "the service fee is unavailable in the current deal state".into(),
            ));
        }
        if body["fee_payer_actor"] != json!(actor) {
            return Err(Error::Unauthorized);
        }
        if let Some((existing_id, existing_state, existing_instructions)) =
            repo::p2p::fee_attempt_by_key(&tx, &id, key).await?
        {
            let mut result = deal_view(&tx, &row, actor).await?;
            result["attempt"] = json!({
                "id": existing_id,
                "state": existing_state,
                "instructions": existing_instructions,
            });
            tx.commit().await?;
            return Ok(result);
        }
        let (fee_payer, fee_units, fee_asset, fee_precision) =
            match repo::p2p::lock_accrued_fee_payer_first(&tx, &id).await? {
                Some(fee) => fee,
                None => {
                    return Err(Error::Conflict(
                        "there is no outstanding service fee for this deal".into(),
                    ));
                }
            };
        if fee_payer != actor || fee_asset != "USDT" || fee_precision != 6 {
            return Err(Error::Unauthorized);
        }
        let payment_instructions = repo::p2p::verified_payment_instructions(&tx, &id).await?;
        let source_asset = payment_instructions["source_asset"]
            .as_str()
            .or_else(|| payment_instructions["fee_source_asset"].as_str())
            .ok_or_else(|| invalid("payment source asset is missing"))?;
        let source_asset_id = payment_instructions["source_asset_id"]
            .as_str()
            .or_else(|| payment_instructions["fee_source_asset_id"].as_str());
        let source_address = payment_instructions["source_address"]
            .as_str()
            .or_else(|| payment_instructions["fee_source_address"].as_str())
            .or_else(|| payment_instructions["leg"]["sender"].as_str())
            .ok_or_else(|| invalid("payment source address is missing"))?;
        let from = Asset::parse(source_asset).map_err(|_| invalid("unsupported source asset"))?;
        let network = from
            .location
            .as_deref()
            .ok_or_else(|| invalid("source asset must include its network"))?;
        crate::route_execution::validate_otc_wallet_address(network, source_address)
            .map_err(|_| invalid("invalid source wallet address"))?;
        let output_network = body["stablecoin_network"].as_str().unwrap_or("ethereum");
        let recipient = self.cfg.fee_recipients.get(output_network).ok_or_else(|| {
            Error::Conflict("service-fee recipient is not configured for the deal network".into())
        })?;
        crate::route_execution::validate_otc_wallet_address(output_network, recipient)
            .map_err(|_| invalid("invalid service-fee recipient for the deal network"))?;
        let to = Asset::new("USDT", Some(output_network))?;
        if from == to {
            return Err(Error::Conflict(
                "a direct fee transfer is required when the source and fee token match".into(),
            ));
        }
        let provider = self.near_intents.as_ref().ok_or(Error::Disabled)?;
        let source_token_result = match source_asset_id {
            Some(asset_id) => provider.token_for_asset_id(&from, asset_id).await,
            None => provider.token_for_asset(&from).await,
        };
        let source_token = source_token_result
            .map_err(|_| invalid("payment source asset is no longer available"))?;
        let token_contract = source_token
            .contract_address
            .clone()
            .filter(|contract| !contract.trim().is_empty())
            .ok_or_else(|| invalid("payment source wallet transfer is unavailable"))?;
        let decimals = source_token
            .decimals
            .ok_or_else(|| invalid("source token precision is unavailable"))?;
        if !source_token.symbol.eq_ignore_ascii_case(&from.symbol)
            || !provider.route_available(&from, &to).await
        {
            return Err(Error::RouteUnavailable);
        }
        let destination_token = provider
            .unique_token_for_asset(&to)
            .await
            .map_err(|_| Error::RouteUnavailable)?;
        if destination_token.decimals != Some(6)
            || destination_token
                .contract_address
                .as_deref()
                .is_none_or(|address| address.trim().is_empty())
        {
            return Err(Error::RouteUnavailable);
        }
        let fee_units = amount::integer(&fee_units)?;
        let fee_amount = amount::decimal(fee_units, 6);
        let quote = provider
            .executable_quote(NearQuoteRequest {
                from: from.clone(),
                to: to.clone(),
                origin_asset_id: Some(source_token.asset_id.clone()),
                destination_asset_id: Some(destination_token.asset_id.clone()),
                amount: Amount::new(fee_amount.clone(), to.clone())?,
                recipient: recipient.to_string(),
                refund_to: source_address.to_string(),
                slippage_bps: 0,
                app_fees: Vec::new(),
                dry: false,
            })
            .await
            .map_err(|error| {
                tracing::warn!(trade=%id, error=%error, "OTC fee route quote failed");
                route_floor_conflict(&error, "the service fee", fee_units)
            })?;
        if amount::units(&quote.output.value, 6)? != fee_units {
            return Err(Error::Conflict(
                "the fee route must deliver the exact service-fee amount".into(),
            ));
        }
        let deposit_address = quote
            .deposit_address
            .as_deref()
            .filter(|address| !address.trim().is_empty())
            .ok_or_else(|| invalid("service-fee route is temporarily unavailable"))?;
        let expires_at = quote
            .expires_at
            .unwrap_or_else(|| Utc::now() + Duration::minutes(3));
        if expires_at <= Utc::now() {
            return Err(Error::Conflict(
                "The fee quote has expired; request a new quote".into(),
            ));
        }
        let source_amount = quote.input.value.clone();
        let deposit_memo = intents_memo(&quote.raw)?;
        if deposit_memo.is_some() && !matches!(network, "near" | "solana" | "ton") {
            return Err(invalid(
                "This service-fee route requires a memo that is not supported on the selected network",
            ));
        }
        let leg = super::model::Leg {
            chain: network.to_string(),
            amount: amount::units(&source_amount, u32::from(decimals))?.to_string(),
            transfer_amount: amount::units(&source_amount, u32::from(decimals))?.to_string(),
            sender: source_address.to_string(),
            recipient: deposit_address.to_string(),
        };
        if repo::p2p::unresolved_fee_attempt(&tx, &id).await? {
            return Err(Error::Conflict(
                "this service-fee leg already has an unresolved attempt".into(),
            ));
        }
        let attempt = Uuid::new_v4();
        let instructions = json!({
            "leg": leg,
            "kind": "fee",
            "stablecoin": "USDT",
            "source_asset": from,
            "source_network": network,
            "source_asset_id": source_token.asset_id,
            "source_decimals": decimals,
            "token_contract": token_contract,
            "source_amount": source_amount,
            "source_address": source_address,
            "destination_asset": to,
            "destination_asset_id": destination_token.asset_id,
            "destination_decimals": 6,
            "recipient": recipient,
            "refund_to": source_address,
            "expected_output": quote.output.value,
            "expected_fee": quote.fee.as_ref().map(|route_fee| json!({
                "asset": route_fee.asset.to_string(),
                "amount": route_fee.value,
            })),
            "minimum_output": fee_amount,
            "deposit_address": deposit_address,
            "deposit_memo": deposit_memo,
            "quote_expires_at": expires_at,
            "quote": quote.raw,
            "attempt_id": attempt,
            "trade_id": id,
            "submit_path": format!("/p2p/attempts/{attempt}/reference"),
        });
        repo::p2p::insert_near_fee_attempt(&tx, &attempt, &id, actor, &instructions, key).await?;
        let mut result = deal_view(&tx, &row, actor).await?;
        result["attempt"] =
            json!({"id": attempt, "state": "prepared", "instructions": instructions});
        tx.commit().await?;
        Ok(result)
    }
    pub(crate) async fn p2p_solana_expiry(
        &self,
        actor: &str,
        attempt: Uuid,
        reference: &str,
        last_valid_block_height: u64,
    ) -> Result<bool> {
        {
            let client = self.pool.get().await?;
            if !repo::p2p::payer_has_solana_attempt(&client, &attempt, actor).await? {
                return Err(Error::NotFound);
            }
        }
        if last_valid_block_height == 0 || !super::chain::solana::reference_valid(reference) {
            return Err(invalid("invalid Solana transaction or expiry height"));
        }
        let endpoints = self.cfg.p2p_chain_endpoints("solana").unwrap_or_default();
        self.solana_transaction_expired(endpoints, reference, last_valid_block_height)
            .await
    }

    pub(crate) async fn p2p_reserve_solana_broadcast(
        &self,
        actor: &str,
        attempt: Uuid,
        reference: &str,
        last_valid_block_height: u64,
    ) -> Result<bool> {
        let prior = {
            let client = self.pool.get().await?;
            if !repo::p2p::payer_has_solana_attempt(&client, &attempt, actor).await? {
                return Err(Error::NotFound);
            }
            repo::p2p::solana_broadcast_reservation(&client, &attempt).await?
        };
        let height = i64::try_from(last_valid_block_height)
            .map_err(|_| invalid("invalid Solana expiry height"))?;
        if height == 0 || !super::chain::solana::reference_valid(reference) {
            return Err(invalid("invalid Solana transaction or expiry height"));
        }
        let (previous, previous_height) = prior;
        if let Some((old_reference, old_height)) = previous.as_deref().zip(previous_height) {
            if old_reference != reference {
                let endpoints = self.cfg.p2p_chain_endpoints("solana").unwrap_or_default();
                let old_height = u64::try_from(old_height)
                    .map_err(|_| invalid("invalid reserved Solana expiry height"))?;
                if !self
                    .solana_transaction_expired(endpoints, old_reference, old_height)
                    .await?
                {
                    return Ok(false);
                }
            }
        }
        let client = self.pool.get().await?;
        repo::p2p::reserve_solana_broadcast(
            &client,
            &attempt,
            reference,
            height,
            previous.as_deref(),
        )
        .await
    }

    pub(crate) async fn p2p_submit(
        &self,
        actor: &str,
        attempt: Uuid,
        reference: &str,
    ) -> Result<Value> {
        let client = self.pool.get().await?;
        let (trade_id, kind, mut existing, chain, owner, taker, instructions) =
            repo::p2p::attempt_submit_context(&client, &attempt)
                .await?
                .ok_or(Error::NotFound)?;
        if actor != owner && actor != taker {
            return Err(Error::NotFound);
        }
        if instructions["qr_deposit"] == true && instructions["leg"]["sender"] == "" {
            return Err(invalid("awaiting deposit sender"));
        }
        if chain == "near-intents" {
            if !valid_near_intents_reference(
                instructions["source_network"].as_str().unwrap_or_default(),
                reference,
            ) {
                return Err(invalid("invalid NEAR Intents transaction reference"));
            }
        } else if chain == "solana" {
            if !super::chain::solana::reference_valid(reference) {
                return Err(invalid("invalid Solana transaction reference"));
            }
        } else if chain == "near" {
            if !super::chain::near::reference_valid(reference) {
                return Err(invalid("invalid NEAR transaction reference"));
            }
        } else {
            let bytes = wallet::unhex(reference)?;
            if bytes.len() != 32
                || (super::config::evm_chain_id(&chain).is_some() && !reference.starts_with("0x"))
            {
                return Err(invalid("invalid chain reference"));
            }
        }
        let mut saved = false;
        for _ in 0..2 {
            if let Some(previous) = existing.as_deref().filter(|saved| *saved != reference) {
                // The wallet and observer can report two transaction hashes
                // for the same canonical EVER delivery.
                let same_transfer = if chain == "everscale" {
                    let leg: Leg = serde_json::from_value(instructions["leg"].clone())?;
                    match (
                        self.everscale_deal_evidence(previous, &leg).await,
                        self.everscale_deal_evidence(reference, &leg).await,
                    ) {
                        (Ok(Some(before)), Ok(Some(after))) => before.identity == after.identity,
                        _ => false,
                    }
                } else {
                    false
                };
                if !same_transfer
                    && repo::p2p::attempt_state(&client, &attempt)
                        .await?
                        .as_deref()
                        != Some("failed")
                {
                    return Err(Error::Conflict("original reference is immutable".into()));
                }
            }
            if repo::p2p::submit_attempt(&client, &attempt, reference, existing.as_deref()).await? {
                saved = true;
                break;
            }
            existing = repo::p2p::attempt_submit_context(&client, &attempt)
                .await?
                .ok_or(Error::NotFound)?
                .2;
        }
        if !saved {
            return Err(Error::Conflict("original reference is immutable".into()));
        }
        if chain == "near-intents" {
            if let Some(provider) = &self.near_intents {
                if let Err(error) = provider
                    .submit_deposit_tx_with_memo(
                        reference,
                        instructions["deposit_address"].as_str().unwrap_or_default(),
                        instructions["deposit_memo"].as_str(),
                    )
                    .await
                {
                    tracing::warn!(attempt=%attempt, error=%error, "NEAR Intents deposit notification failed");
                    return Err(Error::RouteUnavailable);
                }
            }
        }
        tracing::info!(trade=%trade_id, kind, "otc.p2p.reference");
        Ok(json!({"tracked": true}))
    }
    pub(crate) async fn p2p_cancel(&self, actor: &str, id: Uuid) -> Result<Value> {
        if !self.p2p_available() {
            return Err(Error::Disabled);
        }
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        let row = repo::p2p::lock_trade(&tx, &id).await?;
        let owner: String = row.get("owner_actor");
        let taker: String = row.get("taker_actor");
        let state: String = row.get("state");
        let offer_id: Uuid = row.get("offer_id");
        if actor != owner && actor != taker {
            return Err(Error::NotFound);
        }
        if state != "payment_pending" || repo::p2p::open_payment_attempt(&tx, &id).await? {
            return Err(Error::Conflict(
                "deal can only be cancelled before the stablecoin leg is sent".into(),
            ));
        }
        repo::p2p::cancel_trade(&tx, &id).await?;
        repo::p2p::reopen_offer(&tx, &offer_id).await?;
        let row = repo::p2p::trade_by_id(&tx, &id).await?;
        let result = deal_view(&tx, &row, actor).await?;
        tracing::info!(trade=%id, actor, "otc.p2p.cancelled");
        tx.commit().await?;
        Ok(result)
    }
    pub(crate) async fn p2p_tick(&self) -> Result<()> {
        let client = self.pool.get().await?;
        let (polled_at, rows) = repo::p2p::attempts_to_poll(&client).await?;
        let mut checked = Vec::with_capacity(rows.len());
        for row in rows {
            let (attempt, id) = (row.0, row.1);
            if let Err(error) = self.poll_p2p_attempt(&client, row).await {
                tracing::warn!(trade=%id, %attempt, %error, "otc.p2p.poll_failed");
            } else {
                checked.push(attempt);
            }
        }
        repo::p2p::mark_attempts_checked(&client, polled_at, &checked).await?;
        drop(client);
        if self.cfg.temp_wallets || self.cfg.intents_vault.is_some() {
            let mut client = self.pool.get().await?;
            let tx = client.transaction().await?;
            repo::funding::expire(&tx).await?;
            tx.commit().await?;
        }
        if self.cfg.intents_vault.is_some() {
            self.ever_settlement_tick().await?;
        }
        if let Err(error) = self.temp_settlement_tick().await {
            tracing::warn!(error=%error, "otc.p2p.temp_settlement_failed");
        }
        let client = self.pool.get().await?;
        // Unpaid deals expire; the offer may return to the book.
        let stale = repo::p2p::stale_trades(&client).await?;
        for (id, offer_id) in stale {
            if repo::p2p::expire_trade(&client, &id).await? {
                repo::p2p::reopen_offer(&client, &offer_id).await?;
                tracing::info!(trade=%id, "otc.p2p.payment_expired");
            }
        }
        // A deal is only valid for its lifetime. A delivery that is still open
        // when the deadline passes is closed so it stops asking for action.
        for id in repo::p2p::expired_delivery_trades(&client).await? {
            if repo::p2p::expire_delivery_trade(&client, &id).await? {
                tracing::info!(trade=%id, "otc.p2p.deal_expired");
            }
        }
        for id in repo::p2p::overdue_trades(&client).await? {
            tracing::warn!(trade=%id, "otc.p2p.delivery_overdue");
        }
        Ok(())
    }

    async fn poll_p2p_attempt(
        &self,
        client: &deadpool_postgres::Client,
        (attempt, id, kind, chain, instructions, mut reference): repo::p2p::PollAttempt,
    ) -> Result<()> {
        let mut leg: Leg = serde_json::from_value(instructions["leg"].clone())?;
        if chain == "near-intents" {
            let provider = self.near_intents.as_ref().ok_or(Error::RouteUnavailable)?;
            let deposit_address = instructions["deposit_address"]
                .as_str()
                .ok_or_else(|| invalid("NEAR Intents deposit address is missing"))?;
            let deposit_memo = instructions["deposit_memo"].as_str();
            let status = match provider
                .status_with_memo(deposit_address, deposit_memo)
                .await
            {
                Ok(status) => status,
                Err(error) => {
                    tracing::debug!(trade=%id, attempt=%attempt, error=%error, "NEAR Intents status poll failed");
                    return Err(Error::RouteUnavailable);
                }
            };
            let Some(minimum_units) = instructions["minimum_output"]
                .as_str()
                .and_then(|value| amount::units(value, 6).ok())
            else {
                return Err(invalid("NEAR Intents minimum output is malformed"));
            };
            let mut outcome = near_status_outcome(&status, minimum_units);
            if matches!(outcome, NearStatusOutcome::Success(_)) {
                let booked = instructions["recipient"].as_str().unwrap_or_default();
                let network = instructions["destination_asset"]
                    .as_str()
                    .and_then(|asset| asset.split_once('@'))
                    .map(|(_, network)| network)
                    .unwrap_or_default();
                if booked.is_empty()
                    || check_intents_delivery(booked, network, &status.raw).is_err()
                {
                    // Preserve the deposit for review and continue polling.
                    outcome = NearStatusOutcome::Pending;
                }
            }
            match outcome {
                NearStatusOutcome::Success(output_units) => {
                    let identity = reference
                        .clone()
                        .or_else(|| {
                            crate::route_engine::first_string(
                                &status.raw,
                                &["destinationTxHash", "destination_tx_hash", "txHash"],
                            )
                        })
                        .unwrap_or_else(|| {
                            instructions["quote_id"]
                                .as_str()
                                .unwrap_or_default()
                                .to_string()
                        });
                    let evidence = Evidence {
                        chain: "near-intents".into(),
                        identity,
                        leg,
                        included_at: Utc::now(),
                        canonical: true,
                        finalized: true,
                        successful: true,
                        raw: json!({
                            "provider": "near-intents",
                            "status": status.raw,
                            "submitted_reference": reference,
                            "actual_output_units": output_units.to_string(),
                            "minimum_output_units": minimum_units.to_string(),
                        }),
                    };
                    self.credit_p2p(attempt, id, &kind, &evidence).await?;
                }
                NearStatusOutcome::Refunded => {
                    repo::p2p::fail_polled_attempt(
                            client,
                            &attempt,
                            &json!({"provider":"near-intents","status":status.raw,"outcome":"refunded"}),
                        )
                        .await?;
                }
                NearStatusOutcome::Failed => {
                    repo::p2p::fail_polled_attempt(
                        client,
                        &attempt,
                        &json!({"provider":"near-intents","status":status.raw,"outcome":"failed"}),
                    )
                    .await?;
                }
                NearStatusOutcome::Pending => {
                    if status.status.eq_ignore_ascii_case("SUCCESS") {
                        tracing::warn!(trade=%id, attempt=%attempt, "NEAR Intents success does not verify the booked amount and recipient");
                    }
                    // A funded quote cannot expire as an unpaid deal,
                    // even if a later status read is unavailable.
                    let phase = status.status.to_ascii_uppercase();
                    let funded = matches!(
                        phase.as_str(),
                        "PROCESSING" | "INCOMPLETE_DEPOSIT" | "SUCCESS"
                    );
                    repo::p2p::confirm_polled_attempt(
                        client,
                        &attempt,
                        &json!({"provider":"near-intents","status":status.raw}),
                        funded.then_some(phase.as_str()),
                    )
                    .await?;
                }
            }
            return Ok(());
        }
        // Read the leg back on the network the handoff was built for.
        let is_evm_chain = super::config::evm_chain_id(&chain).is_some();
        let evm_net = || super::chain::EvmNet {
            rpcs: self.cfg.p2p_evm_rpcs(&chain).unwrap_or_default().to_vec(),
            chain_id: instructions["call"]["chain_id"]
                .as_u64()
                .or_else(|| super::config::evm_chain_id(&chain))
                .unwrap_or_else(|| self.cfg.p2p_chain()),
            usdt: instructions["call"]["to"]
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| self.cfg.p2p_usdt().to_string()),
        };
        // A 1Click short payment never becomes an escrow credit. Track the
        // provider's return to the pre-registered origin even after expiry.
        // NEAR also needs the origin hash when a wallet closes before submit.
        if kind == "payment"
            && (instructions["qr_deposit"] == true || (chain == "near" && reference.is_none()))
            && instructions.get("funding_id").is_some()
        {
            let status = self
                .near_intents
                .as_ref()
                .ok_or(Error::Disabled)?
                .status(&leg.recipient)
                .await?;
            let quote = &status.raw["quoteResponse"];
            if quote["quote"]["depositAddress"].as_str().is_none_or(|a| {
                a != leg.recipient
                    && !(a.starts_with("0x") && a.eq_ignore_ascii_case(&leg.recipient))
            }) || quote["quoteRequest"]["refundTo"] != leg.sender
                || quote["quoteRequest"]["refundType"] != "ORIGIN_CHAIN"
            {
                return Err(Error::RouteUnavailable);
            }
            if status.status == "REFUNDED" {
                return repo::p2p::fail_polled_attempt(
                    client,
                    &attempt,
                    &json!({"outcome":"refunded","provider":"near-intents","status":status.raw}),
                )
                .await;
            }
            if status.status == "INCOMPLETE_DEPOSIT" {
                return repo::p2p::confirm_polled_attempt(
                    client,
                    &attempt,
                    &json!({"provider":"near-intents","status":status.raw}),
                    Some("INCOMPLETE_DEPOSIT"),
                )
                .await;
            }
            if chain == "near" && reference.is_none() && status.status == "SUCCESS" {
                if let Some(hash) =
                    status.raw["swapDetails"]["originChainTxHashes"][0]["hash"].as_str()
                {
                    if !repo::p2p::set_attempt_reference(client, &attempt, hash).await? {
                        return Err(Error::RouteUnavailable);
                    }
                    reference = Some(hash.to_owned());
                }
            }
        }
        let mut reference_persisted = true;
        if reference.is_none() {
            let located = if is_evm_chain {
                self.locate_ethereum(&leg, &instructions, &evm_net())
                    .await?
            } else if chain == "everscale" {
                let found = self.locate_everscale(&leg, &instructions).await?;
                if found.is_none()
                    && instructions["qr_deposit"] == true
                    && instructions.get("funding_id").is_some()
                    && client
                        .query_opt(
                            "SELECT id FROM otc_offer_funding WHERE id=$1 AND expires_at<=now()",
                            &[&id],
                        )
                        .await?
                        .is_some()
                {
                    if let Some(proof) = self.short_ever_deposit(&leg).await? {
                        let hash = proof.raw["id"].as_str().ok_or(Error::RouteUnavailable)?;
                        return self.credit_funding(attempt, id, &proof, Some(hash)).await;
                    }
                }
                found
            } else if chain == "solana" {
                let eps = self
                    .cfg
                    .p2p_chain_endpoints(&chain)
                    .unwrap_or_default()
                    .to_vec();
                self.locate_solana(&leg, &instructions, &eps).await?
            } else {
                None
            };
            if let Some((found, sender)) = located {
                if matches!(chain.as_str(), "solana" | "everscale")
                    && instructions.get("funding_id").is_none()
                    && repo::p2p::has_competing_attempt(client, &attempt, &chain, &instructions)
                        .await?
                {
                    return Err(Error::Conflict(
                        "multiple deals require an explicit transfer reference".into(),
                    ));
                }
                if instructions["qr_deposit"] == true && leg.sender.is_empty() {
                    // Discovery is a hint. Only a successful independent receipt
                    // check can persist the actual sender and refund address.
                    leg.sender = sender;
                    reference_persisted = false;
                } else if !repo::p2p::set_attempt_reference(client, &attempt, &found).await? {
                    // A concurrent submit or observer owns the current reference.
                    return Err(Error::RouteUnavailable);
                }
                reference = Some(found);
            }
        }
        let Some(reference) = reference else {
            return Ok(());
        };
        let result = if chain == "ethereum" {
            let nonce = instructions["call"]["nonce"]
                .as_str()
                .and_then(|n| u128::from_str_radix(n.trim_start_matches("0x"), 16).ok());
            self.ethereum_evidence(&reference, &leg, nonce, &evm_net())
                .await
        } else if is_evm_chain {
            let nonce = instructions["call"]["nonce"]
                .as_str()
                .and_then(|n| u128::from_str_radix(n.trim_start_matches("0x"), 16).ok());
            let mut result = self
                .ethereum_evidence(&reference, &leg, nonce, &evm_net())
                .await;
            if let Ok(Some(evidence)) = &mut result {
                evidence.chain = chain.clone();
            }
            result
        } else if chain == "everscale" {
            self.everscale_deal_evidence(&reference, &leg).await
        } else {
            let endpoints = self
                .cfg
                .p2p_chain_endpoints(&chain)
                .unwrap_or_default()
                .to_vec();
            let token = instructions["call"]["contract"]
                .as_str()
                .or_else(|| instructions["call"]["mint"].as_str())
                .or_else(|| instructions["call"]["jetton"].as_str())
                .ok_or_else(|| invalid("deal token is missing"))?;
            match chain.as_str() {
                "tron" => {
                    self.tron_evidence(&reference, &leg, token, &endpoints)
                        .await
                }
                "ton" => self.ton_evidence(&reference, &leg, token, &endpoints).await,
                "solana" => {
                    self.solana_evidence(&reference, &leg, token, &endpoints)
                        .await
                }
                "near" => {
                    self.near_evidence(&reference, &leg, token, &endpoints)
                        .await
                }
                _ => Err(invalid("unsupported deal network")),
            }
        };
        match result {
            Ok(Some(evidence)) if evidence.finalized && evidence.successful => {
                let credit = if instructions.get("funding_id").is_some() {
                    self.credit_funding(attempt, id, &evidence, Some(&reference))
                        .await
                } else {
                    self.credit_p2p(attempt, id, &kind, &evidence).await
                };
                if matches!(&credit, Err(Error::Database(error)) if matches!(error.as_db_error()
                    .and_then(|db| db.constraint()), Some("otc_solana_evidence_once" | "otc_ever_evidence_once")))
                {
                    repo::p2p::reject_consumed_reference(client, &attempt, &reference).await?;
                    tracing::warn!(trade=%id, attempt=%attempt, "otc.p2p.duplicate_chain_evidence");
                } else {
                    credit?;
                }
            }
            Ok(Some(evidence)) if evidence.finalized => {
                if chain == "solana" {
                    repo::p2p::fail_solana_reference(
                        client,
                        &attempt,
                        &reference,
                        "solana_transfer_failed",
                    )
                    .await?;
                } else {
                    repo::p2p::fail_attempt(
                        client,
                        &attempt,
                        reference_persisted.then_some(reference.as_str()),
                    )
                    .await?;
                }
                tracing::warn!(trade=%id, attempt=%attempt, "otc.p2p.transfer_failed");
            }
            Ok(Some(evidence)) if evidence.successful => {
                // The exact authorized transfer is in a block but the chain
                // has not finalized it: the recipient already holds the
                // funds, so record the sighting before the wait for
                // finality instead of leaving it ambiguous.
                if chain == "solana" {
                    if instructions["qr_deposit"] == true && instructions["leg"]["sender"] == "" {
                        // Keep checking until we can persist the discovered sender.
                        return Err(Error::RouteUnavailable);
                    }
                    let first_instruction =
                        &evidence.raw["transaction"]["transaction"]["message"]["instructions"][0];
                    let durable_nonce = matches!(
                        first_instruction["parsed"]["type"].as_str(),
                        Some("advanceNonce" | "advanceNonceAccount")
                    ) || (first_instruction["programId"]
                        == "11111111111111111111111111111111"
                        && first_instruction["parsed"].is_null());
                    let limit = if !durable_nonce
                        && repo::p2p::solana_sighting_expiry(client, &attempt, &reference)
                            .await?
                            .is_none()
                    {
                        let slot = evidence.raw["slot"]
                            .as_u64()
                            .ok_or_else(|| invalid("invalid Solana slot"))?;
                        Some(
                            self.solana_sighting_expiry_height(
                                self.cfg.p2p_chain_endpoints(&chain).unwrap_or_default(),
                                slot,
                            )
                            .await?,
                        )
                    } else {
                        None
                    };
                    repo::p2p::mark_solana_sighting(client, &attempt, &reference, limit).await?;
                } else {
                    repo::p2p::mark_deposit_seen(client, &attempt).await?;
                }
                tracing::debug!(trade=%id, attempt=%attempt, "otc.p2p.deposit_seen");
            }
            Ok(Some(evidence)) if evidence.chain == "solana" => {
                // A failed observation can change before finality. Leave the
                // attempt unchecked so the expiry sweep cannot close it yet.
                return Err(Error::RouteUnavailable);
            }
            Ok(None) if chain == "solana" => {
                if let Some(height) =
                    repo::p2p::solana_sighting_expiry(client, &attempt, &reference).await?
                {
                    let endpoints = self.cfg.p2p_chain_endpoints(&chain).unwrap_or_default();
                    if self
                        .solana_transaction_expired(
                            endpoints,
                            &reference,
                            u64::try_from(height)
                                .map_err(|_| invalid("invalid Solana expiry height"))?,
                        )
                        .await?
                    {
                        repo::p2p::fail_solana_reference(
                            client,
                            &attempt,
                            &reference,
                            "solana_confirmed_transfer_disappeared",
                        )
                        .await?;
                    }
                }
            }
            Ok(_) => {}
            Err(error) => {
                // A reader disagreement or a transient RPC fault says nothing about the
                // transfer itself; keeping the attempt open is what prevents a resend.
                tracing::warn!(trade=%id, attempt=%attempt, error=%error, "otc.p2p.evidence_unreadable");
                repo::p2p::keep_confirming(client, &attempt).await?;
                return Err(error);
            }
        }
        Ok(())
    }

    pub(super) async fn accrue_payment_fee(
        tx: &(impl deadpool_postgres::GenericClient + Sync),
        id: Uuid,
        offer_id: Uuid,
        body: &Value,
    ) -> Result<()> {
        let basis = amount::integer(
            body["usdt_units"]
                .as_str()
                .ok_or_else(|| invalid("deal terms are malformed"))?,
        )?;
        let policy = body
            .get("fee_policy")
            .filter(|policy| policy.is_object())
            .cloned()
            .unwrap_or_else(|| {
                let stablecoin = super::public_offers::Stablecoin::from_terms(body)
                    .map(|stablecoin| stablecoin.symbol())
                    .unwrap_or("USDT");
                super::p2p_fee::fee_policy(basis, stablecoin, 0)
            });
        let fee_asset = policy
            .get("asset")
            .and_then(Value::as_str)
            .filter(|asset| matches!(*asset, "USDT" | "USDC"))
            .ok_or_else(|| invalid("deal fee asset is malformed"))?;
        let basis_asset = policy
            .get("basis_asset")
            .and_then(Value::as_str)
            .unwrap_or(fee_asset);
        let payer_actor = body
            .get("fee_payer_actor")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("stablecoin fee payer is missing"))?;
        let text = |key: &str| -> Result<String> {
            Ok(policy
                .get(key)
                .and_then(Value::as_str)
                .ok_or_else(|| invalid("deal fee terms are malformed"))?
                .to_string())
        };
        repo::p2p::insert_fee(
            tx,
            &id,
            &offer_id,
            fee_asset,
            basis_asset,
            &text("basis_units")?,
            &text("fee_units")?,
            &text("net_units")?,
            &text("rate")?,
            &text("version")?,
            payer_actor,
        )
        .await?;
        Ok(())
    }

    pub(crate) async fn credit_p2p(
        &self,
        attempt: Uuid,
        id: Uuid,
        kind: &str,
        evidence: &Evidence,
    ) -> Result<()> {
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        let row = repo::p2p::lock_trade(&tx, &id).await?;
        let state: String = row.get("state");
        let offer_id: Uuid = row.get("offer_id");
        let body: Value = row.get("body");
        if kind == "fee" {
            if !matches!(state.as_str(), "delivery_pending" | "completed") {
                tx.commit().await?;
                return Ok(());
            }
            let fee = repo::p2p::lock_accrued_fee_payer_first(&tx, &id).await?;
            let Some(fee) = fee else {
                tx.commit().await?;
                return Ok(());
            };
            let (source_payer, instructions, attempt_chain) =
                repo::p2p::lock_fee_attempt(&tx, &attempt, &id).await?;
            let expected_leg: Leg = serde_json::from_value(instructions["leg"].clone())?;
            let fee_units: String = fee.1;
            let expected_network = body["stablecoin_network"].as_str().unwrap_or("ethereum");
            // The recorded instructions are the authorization for this leg. An
            // operator may change a fee destination while a transfer is already
            // on its way, and the attempt would otherwise never verify.
            let exact_output = attempt_chain == "near-intents"
                && evidence.chain == "near-intents"
                && evidence.raw["actual_output_units"].as_str() == Some(fee_units.as_str())
                && instructions["destination_asset"] == json!(format!("USDT@{expected_network}"));
            // A direct fee is collected on the network the payer used, which is
            // not always the network the deal settles on.
            let direct_network = instructions["fee_network"]
                .as_str()
                .unwrap_or(expected_network);
            let direct_transfer = attempt_chain == direct_network
                && evidence.chain == direct_network
                && expected_leg.amount == fee_units
                && expected_leg.chain == direct_network;
            if source_payer != fee.0
                || fee.2 != "USDT"
                || fee.3 != 6
                || evidence.leg != expected_leg
                || !(exact_output || direct_transfer)
                || !evidence.canonical
                || !evidence.finalized
                || !evidence.successful
            {
                return Err(invalid(
                    "fee transfer evidence does not match the outstanding fee",
                ));
            }
            if !repo::p2p::verify_fee_attempt(&tx, &attempt, &serde_json::to_value(evidence)?)
                .await?
            {
                return Ok(());
            }
            repo::p2p::collect_fee(&tx, &id).await?;
            tracing::info!(trade=%id, attempt=%attempt, "otc.p2p.fee_collected");
            tx.commit().await?;
            return Ok(());
        }
        let expected = if kind == "payment" {
            "payment_pending"
        } else {
            "delivery_pending"
        };
        if state != expected {
            tx.commit().await?;
            return Ok(());
        }
        repo::p2p::verify_attempt(&tx, &attempt, &serde_json::to_value(evidence)?).await?;
        let (next, payout_by) = if kind == "payment" {
            let deal_deadline =
                row.get::<_, DateTime<Utc>>("created_at") + Duration::hours(DEAL_LIFETIME_HOURS);
            (
                "delivery_pending",
                Some(
                    (Utc::now() + Duration::seconds(i64::from(self.cfg.payout_seconds)))
                        .min(deal_deadline),
                ),
            )
        } else {
            // A payout routed through the deal's `ever` temp wallet is not final
            // delivery: the EVER worker forwards it to `ever_payee` and only
            // then advances the trade to completed.
            let routed_to_temp = Self::temp_ever_address(&body)
                .is_some_and(|address| address == evidence.leg.recipient);
            (
                if routed_to_temp {
                    "delivery_pending"
                } else {
                    "completed"
                },
                row.get::<_, Option<DateTime<Utc>>>("payout_by"),
            )
        };
        repo::p2p::advance_trade(&tx, &id, next, &payout_by).await?;
        if kind == "payout" && next == "completed" {
            // Legacy direct payout: no EVER worker is involved, so retire the
            // reserved row here.
            repo::temp_wallets::delete_role(&tx, &id, "ever").await?;
        }
        if kind == "payment" {
            // Accrue the fee once payment is verified, before the seller can
            // release EVER. This lets the fee be collected before payout.
            Self::accrue_payment_fee(&tx, id, offer_id, &body).await?;
        }
        if next == "completed" {
            repo::p2p::settle_offer(&tx, &offer_id).await?;
        }
        tracing::info!(trade=%id, kind, state=next, "otc.p2p.leg_verified");
        tx.commit().await?;
        Ok(())
    }
}

fn ensure_no_tron_route(source: &str, destination: &str) -> Result<()> {
    if [source, destination]
        .into_iter()
        .any(|network| crate::route_engine::canonical_network_id(network) == "tron")
    {
        return Err(Error::Conflict(
            "TRON is not available for OTC deals".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tron_route_tests {
    use super::{ensure_no_tron_route, Error};

    #[test]
    fn otc_rejects_tron_on_either_side_case_insensitively() {
        assert!(ensure_no_tron_route("ethereum", "polygon-pos").is_ok());
        assert!(matches!(
            ensure_no_tron_route("TrOn", "ethereum"),
            Err(Error::Conflict(_))
        ));
        assert!(matches!(
            ensure_no_tron_route("ethereum", "TRON"),
            Err(Error::Conflict(_))
        ));
    }
}

/// A successful routing status must not override a conflicting destination.
/// Compare every recipient field returned by 1Click against the original deal.
pub(super) fn check_intents_delivery(booked: &str, network: &str, status: &Value) -> Result<()> {
    for recipient in [
        status["quoteResponse"]["quoteRequest"]["recipient"].as_str(),
        status["swapDetails"]["recipient"].as_str(),
    ]
    .into_iter()
    .flatten()
    {
        let matches = match network {
            "ton" => {
                let expected = super::chain::ton::canonical_address(booked);
                expected.is_some() && super::chain::ton::canonical_address(recipient) == expected
            }
            network if super::config::evm_chain_id(network).is_some() => {
                booked.eq_ignore_ascii_case(recipient)
            }
            _ => booked == recipient,
        };
        if !matches {
            return Err(invalid(
                "Intents recipient does not match the booked wallet",
            ));
        }
    }
    Ok(())
}

/// 1Click wraps deposit instructions in `quote`. Older adapters returned
/// them at the top level. Never sign a transfer with ambiguous routing data.
pub(super) fn intents_memo(raw: &Value) -> Result<Option<String>> {
    let mut memo = None;
    for payload in [&raw["quote"], raw] {
        for key in ["depositMemo", "deposit_memo"] {
            if payload[key].is_null() {
                continue;
            }
            let value = crate::route_engine::first_string(payload, &[key])
                .filter(|value| !value.trim().is_empty())
                .ok_or_else(|| invalid("invalid Intents deposit memo"))?;
            if memo.as_ref().is_some_and(|previous| previous != &value) {
                return Err(invalid("conflicting Intents deposit memos"));
            }
            memo = Some(value);
        }
    }
    Ok(memo)
}

/// Use actual delivery fields only. A formatted integer still denotes whole
/// tokens. A short atomic fill must take precedence over a rounded display.
pub(super) fn intents_output(status: &crate::route_engine::NearSwapStatus) -> Option<u128> {
    let details = &status.raw["swapDetails"];
    let atomic_keys = &["amountOut", "amount_out", "outputAmount"];
    if let Some(value) = status
        .output_amount
        .clone()
        .or_else(|| crate::route_engine::first_string(details, atomic_keys))
        .or_else(|| crate::route_engine::first_string(&status.raw, atomic_keys))
    {
        return provider_amount_units(&value, 6);
    }
    let formatted_keys = &["amountOutFormatted", "amount_out_formatted"];
    let value = crate::route_engine::first_string(details, formatted_keys)
        .or_else(|| crate::route_engine::first_string(&status.raw, formatted_keys))?;
    amount::units(&value, 6).ok()
}

fn provider_amount_units(value: &str, decimals: u32) -> Option<u128> {
    if value.contains('.') {
        amount::units(value, decimals).ok()
    } else {
        value.parse().ok()
    }
}

fn valid_near_intents_reference(network: &str, reference: &str) -> bool {
    let decoded = bs58::decode(reference).into_vec();
    match network {
        "near" | "sui" => decoded.is_ok_and(|bytes| bytes.len() == 32),
        "solana" => decoded.is_ok_and(|bytes| bytes.len() == 64),
        "ethereum" | "gnosis" | "arbitrum-one" | "base" | "polygon-pos" | "avalanche-c"
        | "bnb-smart-chain" | "optimism" | "sei" | "aptos" => {
            reference.starts_with("0x")
                && wallet::unhex(reference).is_ok_and(|bytes| bytes.len() == 32)
        }
        "tron" | "ton" => wallet::unhex(reference).is_ok_and(|bytes| bytes.len() == 32),
        _ => false,
    }
}

/// The network the service fee is collected on: the network the payer actually
/// spent USDT on. A payment in any other token has to be converted first, so it
/// returns `None` and the fee keeps its routed path.
fn fee_source_network(payment: &Value) -> Option<String> {
    let source = payment["source_asset"]
        .as_str()
        .or_else(|| payment["fee_source_asset"].as_str())?;
    let asset = Asset::parse(source).ok()?;
    if !asset.symbol.eq_ignore_ascii_case("USDT") {
        return None;
    }
    asset.location
}

/// The token contract recorded with a verified payment attempt: either the
/// routed source token or the token address of the direct wallet transfer.
fn payment_token_contract(payment: &Value) -> Option<&str> {
    let call = &payment["call"];
    let direct = match call["family"].as_str() {
        Some("solana") => call["mint"].as_str(),
        Some("ton") => call["jetton"].as_str(),
        Some("near" | "tron") => call["contract"].as_str(),
        _ => call["to"].as_str().or_else(|| call["contract"].as_str()),
    };
    payment["token_contract"]
        .as_str()
        .or(direct)
        .filter(|contract| !contract.trim().is_empty())
}

fn fee_leg(network: &str, fee_units: &str, sender: &str, recipient: &str) -> Result<Leg> {
    let units = amount::integer(fee_units)?;
    if units == 0 || sender == recipient {
        return Err(invalid(
            "service-fee transfer requires a positive amount and distinct wallets",
        ));
    }
    Ok(Leg {
        chain: network.into(),
        amount: units.to_string(),
        transfer_amount: units.to_string(),
        sender: sender.to_string(),
        recipient: recipient.to_string(),
    })
}

fn is_direct_evm_asset_match(
    source: &Asset,
    destination: &Asset,
    source_asset_id: &str,
    destination_asset_id: &str,
) -> bool {
    source == destination
        && source
            .location
            .as_deref()
            .is_some_and(|network| super::config::evm_chain_id(network).is_some())
        && source_asset_id == destination_asset_id
}

fn direct_fee_transfer_supported(
    source: &Asset,
    fee_asset: &Asset,
    network: &str,
    direct_network_enabled: bool,
    exact_token_identity: bool,
) -> bool {
    direct_network_enabled
        && exact_token_identity
        && fee_asset.location.as_deref() == Some(network)
        && source == fee_asset
}

/// Whether a routed payment's source can also carry the service fee as plain
/// USDT on that same network, so payment prepare must not quote a bridge to the
/// deal network (a 3% fee is normally below the provider floor).
fn fee_collectible_on_payment_network(
    source: &Asset,
    network: &str,
    direct_network_enabled: bool,
    fee_recipient_configured: bool,
    has_token_contract: bool,
) -> bool {
    source.symbol.eq_ignore_ascii_case("USDT")
        && source.location.as_deref() == Some(network)
        && direct_network_enabled
        && fee_recipient_configured
        && has_token_contract
}

/// A provider bridge floor is a final answer for this amount, not an outage.
/// Report it as an actionable conflict so the taker can raise the amount or
/// pay from Ethereum instead of retrying a route that cannot succeed.
fn route_floor_conflict(error: &anyhow::Error, subject: &str, units: u128) -> Error {
    let message = error.to_string();
    let floor = message
        .split("minimum swap amount is ")
        .nth(1)
        .and_then(|rest| rest.split(" (1Click").next())
        .map(str::trim)
        .filter(|floor| !floor.is_empty());
    let Some(floor) = floor else {
        return Error::RouteUnavailable;
    };
    let amount = amount::decimal(units, 6);
    tracing::warn!(%subject, %amount, %floor, "OTC route is below the provider bridge minimum");
    Error::Conflict(format!(
        "{subject} of {amount} USDT is below the 1Click bridge minimum of {floor} on this network; pay with USDT on Ethereum or increase the amount"
    ))
}

fn fee_preflight_matches(
    output_amount: &str,
    source_amount: &str,
    fee_units: u128,
    source_decimals: u32,
) -> bool {
    amount::units(output_amount, 6).ok() == Some(fee_units)
        && amount::units(source_amount, source_decimals).is_ok_and(|units| units > 0)
}

enum NearStatusOutcome {
    Success(u128),
    Refunded,
    Failed,
    Pending,
}

fn near_status_outcome(
    status: &crate::route_engine::NearSwapStatus,
    minimum: u128,
) -> NearStatusOutcome {
    match status.status.to_ascii_uppercase().as_str() {
        "REFUNDED" => NearStatusOutcome::Refunded,
        "FAILED" => NearStatusOutcome::Failed,
        "SUCCESS" => match intents_output(status) {
            Some(units) if units >= minimum => NearStatusOutcome::Success(units),
            _ => NearStatusOutcome::Pending,
        },
        _ => NearStatusOutcome::Pending,
    }
}

#[cfg(test)]
mod route_status_tests {
    use super::*;

    #[test]
    fn near_intents_references_use_the_source_chain_encoding() {
        assert!(valid_near_intents_reference(
            "ethereum",
            &format!("0x{}", "a".repeat(64))
        ));
        assert!(!valid_near_intents_reference("ethereum", &"a".repeat(64)));
        assert!(valid_near_intents_reference(
            "solana",
            &bs58::encode([1u8; 64]).into_string()
        ));
        assert!(valid_near_intents_reference(
            "sui",
            &bs58::encode([1u8; 32]).into_string()
        ));
        assert!(valid_near_intents_reference(
            "near",
            &bs58::encode([2u8; 32]).into_string()
        ));
    }

    #[test]
    fn the_deal_phase_follows_the_observed_leg() {
        let seen = json!({"kind":"payment","state":"confirming","phase":"deposit_seen"});
        assert_eq!(
            deal_phase("payment_pending", &[seen]),
            "payment_deposit_seen"
        );
        let unreadable = json!({"kind":"payment","state":"confirming","phase":"checking"});
        assert_eq!(
            deal_phase("payment_pending", &[unreadable]),
            "payment_checking"
        );
        let sent = json!({"kind":"payment","state":"submitted","phase":"broadcast"});
        assert_eq!(deal_phase("payment_pending", &[sent]), "payment_broadcast");
        assert_eq!(deal_phase("delivery_pending", &[]), "payout_awaiting");
        assert_eq!(deal_phase("completed", &[]), "completed");
    }

    #[test]
    fn provider_bridge_floor_is_reported_as_an_actionable_conflict() {
        let floor = anyhow::anyhow!(
            "minimum swap amount is 0.285629 USDT (1Click bridge limit; 285629 atomic units)"
        );
        match route_floor_conflict(&floor, "the service fee", 3_000) {
            Error::Conflict(message) => {
                assert!(
                    message.contains("the service fee of 0.003 USDT"),
                    "{message}"
                );
                assert!(message.contains("0.285629 USDT"), "{message}");
            }
            other => panic!("unexpected {other:?}"),
        }
        let outage = anyhow::anyhow!("request NEAR Intents quote failed with HTTP 503");
        assert!(matches!(
            route_floor_conflict(&outage, "the service fee", 3_000),
            Error::RouteUnavailable
        ));
    }

    #[test]
    fn accepted_payer_source_binds_the_network_the_taker_chose() {
        let usdt = super::super::public_offers::Stablecoin::Usdt;
        let source = AcceptOfferRequest {
            payment_source: Some("USDT@NEAR".into()),
            payment_source_asset_id: Some("nep141:usdt.near".into()),
            ..AcceptOfferRequest::default()
        };
        assert_eq!(
            accepted_payer_source(&source, &usdt).unwrap(),
            Some(("near".into(), Some("nep141:usdt.near".into())))
        );
        // A non-Ethereum source must name its exact catalog asset.
        let missing_id = AcceptOfferRequest {
            payment_source: Some("USDT@near".into()),
            ..AcceptOfferRequest::default()
        };
        assert!(accepted_payer_source(&missing_id, &usdt).is_err());
        // The source must be the deal token, not an arbitrary asset.
        let wrong_token = AcceptOfferRequest {
            payment_source: Some("USDC@near".into()),
            payment_source_asset_id: Some("nep141:usdc.near".into()),
            ..AcceptOfferRequest::default()
        };
        assert!(accepted_payer_source(&wrong_token, &usdt).is_err());
        // Older clients that do not send a source keep the Ethereum default.
        assert_eq!(
            accepted_payer_source(&AcceptOfferRequest::default(), &usdt).unwrap(),
            None
        );
    }

    #[test]
    fn buy_offer_acceptance_binds_a_valid_destination_and_exact_asset() {
        let destination = accepted_destination(
            Direction::Buy,
            &json!({}),
            None,
            AcceptOfferRequest {
                stablecoin_network: Some("NEAR".into()),
                stablecoin_asset_id: Some("nep141:usdt.near".into()),
                stablecoin_address: Some("alice.near".into()),
                ..AcceptOfferRequest::default()
            },
        )
        .unwrap();
        assert_eq!(destination.0, "near");
        assert_eq!(destination.1.as_deref(), Some("nep141:usdt.near"));
        assert_eq!(destination.2, "alice.near");
    }

    #[test]
    fn buy_offer_acceptance_rejects_missing_or_mutable_destination_terms() {
        let default_address = format!("0x{}", "a".repeat(40));
        assert!(accepted_destination(
            Direction::Buy,
            &json!({}),
            Some(&default_address),
            AcceptOfferRequest {
                stablecoin_network: Some("near".into()),
                stablecoin_address: Some("alice.near".into()),
                ..AcceptOfferRequest::default()
            },
        )
        .is_err());
        assert!(accepted_destination(
            Direction::Buy,
            &json!({}),
            Some(&default_address),
            AcceptOfferRequest {
                stablecoin_network: Some("ethereum".into()),
                stablecoin_address: Some(format!("0x{}", "0".repeat(40))),
                ..AcceptOfferRequest::default()
            },
        )
        .is_err());
        assert!(accepted_destination(
            Direction::Sell,
            &json!({"stablecoin_network":"near","stablecoin_asset_id":"nep141:usdt.near"}),
            None,
            AcceptOfferRequest {
                stablecoin_address: Some("mallory.near".into()),
                ..AcceptOfferRequest::default()
            },
        )
        .is_err());
    }

    #[test]
    fn direct_payment_requires_same_evm_asset_identity() {
        let usdt = Asset::new("USDT", Some("ethereum")).unwrap();
        let base_usdt = Asset::new("USDT", Some("base")).unwrap();
        let same_ticker_other_network = Asset::new("USDT", Some("base")).unwrap();
        assert!(is_direct_evm_asset_match(
            &usdt,
            &usdt,
            "canonical-usdt",
            "canonical-usdt"
        ));
        assert!(is_direct_evm_asset_match(
            &base_usdt,
            &base_usdt,
            "base-usdt",
            "base-usdt"
        ));
        assert!(!is_direct_evm_asset_match(
            &usdt,
            &usdt,
            "lookalike-token",
            "canonical-usdt"
        ));
        assert!(!is_direct_evm_asset_match(
            &usdt,
            &same_ticker_other_network,
            "canonical-usdt",
            "canonical-usdt"
        ));
    }

    #[test]
    fn a_reserved_ever_wallet_receives_the_payout_before_the_payee() {
        let body = json!({
            "temp_wallets": [
                {"role": "ever", "address": "0:aaaa"},
                {"role": "usd_in", "address": "0xbb"}
            ]
        });
        assert_eq!(
            super::Service::temp_ever_address(&body).as_deref(),
            Some("0:aaaa")
        );
        assert!(super::Service::temp_ever_address(&json!({"temp_wallet": {}})).is_none());
    }

    #[test]
    fn the_service_fee_is_collected_on_the_network_the_payer_used() {
        // A routed USDT payment names its own source network and token.
        let routed = json!({
            "source_asset": "USDT@tron",
            "source_asset_id": "tron-usdt",
            "token_contract": "TXLAQ63Xg1NAzckPwKHvzw7CSEmLMEqcdj",
            "call": {"family": "near_deposit", "to": "DepositAddress"},
        });
        assert_eq!(fee_source_network(&routed).as_deref(), Some("tron"));
        assert_eq!(
            payment_token_contract(&routed),
            Some("TXLAQ63Xg1NAzckPwKHvzw7CSEmLMEqcdj")
        );
        // A direct wallet transfer records the token it moves, not a route.
        let direct = json!({
            "fee_source_asset": "USDT@base",
            "call": {"family": "evm", "to": "0x833589fcd6edb6e08f4c7c32d4f71b54bda02913"},
        });
        assert_eq!(fee_source_network(&direct).as_deref(), Some("base"));
        assert_eq!(
            payment_token_contract(&direct),
            Some("0x833589fcd6edb6e08f4c7c32d4f71b54bda02913")
        );
        for (family, field) in [("solana", "mint"), ("near", "contract"), ("ton", "jetton")] {
            let mut payment = json!({"call":{"family":family,"to":"recipient"}});
            payment["call"][field] = json!("booked-token");
            assert_eq!(payment_token_contract(&payment), Some("booked-token"));
        }
        // Only USDT can pay the fee directly; a USDC payment keeps its route.
        assert_eq!(
            fee_source_network(&json!({"source_asset": "USDC@tron"})),
            None
        );
        assert_eq!(fee_source_network(&json!({})), None);
    }

    #[test]
    fn direct_fee_transfer_requires_same_configured_evm_network() {
        let ethereum_usdt = Asset::new("USDT", Some("ethereum")).unwrap();
        let ethereum_usdc = Asset::new("USDC", Some("ethereum")).unwrap();
        let base_usdt = Asset::new("USDT", Some("base")).unwrap();
        assert!(direct_fee_transfer_supported(
            &ethereum_usdt,
            &ethereum_usdt,
            "ethereum",
            true,
            true,
        ));
        assert!(direct_fee_transfer_supported(
            &base_usdt, &base_usdt, "base", true, true,
        ));
        assert!(!direct_fee_transfer_supported(
            &ethereum_usdc,
            &ethereum_usdt,
            "ethereum",
            true,
            false,
        ));
        assert!(!direct_fee_transfer_supported(
            &base_usdt, &base_usdt, "base", false, true,
        ));
    }

    #[test]
    fn usdt_on_the_payers_network_skips_the_fee_bridge_preflight() {
        let tron_usdt = Asset::new("USDT", Some("tron")).unwrap();
        let tron_usdc = Asset::new("USDC", Some("tron")).unwrap();
        let base_usdt = Asset::new("USDT", Some("base")).unwrap();
        // Paying USDT on Tron for an Ethereum deal must not quote 1Click for the fee.
        assert!(fee_collectible_on_payment_network(
            &tron_usdt, "tron", true, true, true
        ));
        assert!(fee_collectible_on_payment_network(
            &base_usdt, "base", true, true, true
        ));
        // USDC still needs the routed fee, and so does a network without a recipient.
        assert!(!fee_collectible_on_payment_network(
            &tron_usdc, "tron", true, true, true
        ));
        assert!(!fee_collectible_on_payment_network(
            &tron_usdt, "tron", true, false, true
        ));
        assert!(!fee_collectible_on_payment_network(
            &tron_usdt, "tron", false, true, true
        ));
        assert!(!fee_collectible_on_payment_network(
            &tron_usdt, "tron", true, true, false
        ));
    }

    #[test]
    fn fee_preflight_requires_exact_output_and_nonzero_source() {
        assert!(fee_preflight_matches("0.123456", "0.124", 123_456, 6));
        assert!(!fee_preflight_matches("0.123455", "0.124", 123_456, 6));
        assert!(!fee_preflight_matches("0.123456", "0", 123_456, 6));
        assert!(!fee_preflight_matches("0.1234567", "0.124", 123_456, 6));
    }

    #[test]
    fn fee_leg_is_an_exact_usdt_transfer_to_the_configured_recipient() {
        let leg = fee_leg(
            "ethereum",
            "1234567",
            &format!("0x{}", "a".repeat(40)),
            &format!("0x{}", "b".repeat(40)),
        )
        .unwrap();
        assert_eq!(leg.chain, "ethereum");
        assert_eq!(leg.amount, "1234567");
        assert_eq!(leg.transfer_amount, "1234567");
        assert!(fee_leg("ethereum", "0", &leg.sender, &leg.recipient).is_err());
        assert!(fee_leg("ethereum", "1234567", &leg.sender, &leg.sender).is_err());
    }

    #[test]
    fn provider_output_amounts_are_compared_at_token_precision() {
        let expected = 1_234_567_u128;
        assert_eq!(provider_amount_units("1.234567", 6), Some(expected));
        assert_eq!(provider_amount_units("1234567", 6), Some(expected));
        assert_ne!(provider_amount_units("1.234566", 6), Some(expected));
        assert_eq!(provider_amount_units("not-an-amount", 6), None);
        assert_eq!(provider_amount_units("1.2345678", 6), None);
    }

    #[test]
    fn route_status_must_match_exact_deal_amount() {
        let expected = amount::units("10.000001", 6).unwrap();
        for actual in ["10.000001", "10000001"] {
            assert_eq!(provider_amount_units(actual, 6), Some(expected));
        }
        for actual in ["10", "10.000002", "10000000", "10000002"] {
            assert_ne!(provider_amount_units(actual, 6), Some(expected));
        }
    }

    #[test]
    fn provider_status_credits_success_at_or_above_the_deal_minimum() {
        let minimum = 10_000_001;
        let status = |state: &str, output: Option<&str>| crate::route_engine::NearSwapStatus {
            status: state.into(),
            output_amount: output.map(str::to_string),
            raw: json!({}),
        };
        assert!(matches!(
            near_status_outcome(&status("SUCCESS", Some("10000001")), minimum),
            NearStatusOutcome::Success(10_000_001)
        ));
        // A fill above the quoted minimum still settles the leg.
        assert!(matches!(
            near_status_outcome(&status("SUCCESS", Some("10000005")), minimum),
            NearStatusOutcome::Success(10_000_005)
        ));
        let with_raw_amount = crate::route_engine::NearSwapStatus {
            status: "SUCCESS".into(),
            output_amount: None,
            raw: json!({"outputAmount":"10000001"}),
        };
        assert!(matches!(
            near_status_outcome(&with_raw_amount, minimum),
            NearStatusOutcome::Success(10_000_001)
        ));
        assert!(matches!(
            near_status_outcome(&status("SUCCESS", Some("10")), minimum),
            NearStatusOutcome::Pending
        ));
        assert!(matches!(
            near_status_outcome(&status("SUCCESS", None), minimum),
            NearStatusOutcome::Pending
        ));
        assert!(matches!(
            near_status_outcome(&status("REFUNDED", None), minimum),
            NearStatusOutcome::Refunded
        ));
        assert!(matches!(
            near_status_outcome(&status("FAILED", Some("10000001")), minimum),
            NearStatusOutcome::Failed
        ));
        for state in ["PENDING", "UNKNOWN"] {
            assert!(matches!(
                near_status_outcome(&status(state, Some("10000001")), minimum),
                NearStatusOutcome::Pending
            ));
        }
    }

    #[test]
    fn intents_memo_follows_the_deposit_address_and_rejects_conflicts() {
        assert_eq!(
            intents_memo(&json!({"quote":{"depositMemo":"00123"}}))
                .unwrap()
                .as_deref(),
            Some("00123")
        );
        assert_eq!(
            intents_memo(&json!({"deposit_memo":"legacy"}))
                .unwrap()
                .as_deref(),
            Some("legacy")
        );
        assert!(intents_memo(&json!({"quote":{"depositMemo":"a"},"depositMemo":"b"})).is_err());
        assert!(intents_memo(&json!({"quote":{"depositMemo":{}}})).is_err());
    }

    #[test]
    fn formatted_whole_tokens_are_distinct_from_atomic_units() {
        let mut status = crate::route_engine::NearSwapStatus {
            status: "SUCCESS".into(),
            output_amount: None,
            raw: json!({"swapDetails":{"amountOutFormatted":"1"}}),
        };
        assert_eq!(intents_output(&status), Some(1_000_000));
        status.raw["swapDetails"]["amountOut"] = json!("1");
        assert_eq!(intents_output(&status), Some(1));
        status.raw = json!({"quoteResponse":{"quote":{"amountOut":"1000000"}}});
        assert_eq!(intents_output(&status), None);
    }

    #[test]
    fn provider_status_reads_the_nested_swap_details_shape() {
        let minimum = 10_000_001;
        // Current 1Click responses put the delivered amount in `swapDetails`.
        let atomic = crate::route_engine::NearSwapStatus {
            status: "SUCCESS".into(),
            output_amount: None,
            raw: json!({"status":"SUCCESS","swapDetails":{"amountOut":"10000001"}}),
        };
        assert!(matches!(
            near_status_outcome(&atomic, minimum),
            NearStatusOutcome::Success(10_000_001)
        ));
        // A formatted decimal is enough when the atomic field is absent.
        let formatted = crate::route_engine::NearSwapStatus {
            status: "SUCCESS".into(),
            output_amount: None,
            raw: json!({"status":"SUCCESS","swapDetails":{"amountOutFormatted":"10.000001"}}),
        };
        assert!(matches!(
            near_status_outcome(&formatted, minimum),
            NearStatusOutcome::Success(10_000_001)
        ));
    }
}

async fn deal_view(
    client: &impl deadpool_postgres::GenericClient,
    row: &Row,
    actor: &str,
) -> Result<Value> {
    let id: Uuid = row.get("id");
    let attempts = repo::p2p::attempts_by_trades(client, &[id])
        .await?
        .into_iter()
        .map(|(_, attempt)| attempt)
        .collect();
    deal_view_with(client, row, actor, attempts).await
}

async fn deal_view_with(
    client: &impl deadpool_postgres::GenericClient,
    row: &Row,
    actor: &str,
    attempts: Vec<Value>,
) -> Result<Value> {
    let body: Value = row.get("body");
    let addresses = ["ever_payer", "ever_payee"]
        .iter()
        .filter_map(|key| body.get(*key).and_then(Value::as_str))
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let avatars = repo::avatar::avatars_for(client, "everscale", &addresses).await?;
    let mut view = deal(row, actor, &avatars, &attempts);
    if view["state"] == "delivery_pending" && view["phase"] == "payout_verified" {
        if let Some((phase, delivered)) =
            repo::temp_wallets::settlement_phase(client, &row.get("id")).await?
        {
            view["ever_delivered"] = json!(delivered);
            view["settlement_phase"] = json!(phase);
        }
    } else if let Some(("payment" | "payout", phase)) = view["phase"]
        .as_str()
        .and_then(|phase| phase.split_once('_'))
    {
        if matches!(
            phase,
            "intents_processing" | "intents_review" | "settlement_review"
        ) {
            view["settlement_phase"] = json!(phase);
        }
    }
    Ok(view)
}

/// The leg the deal is waiting on, as reported by the server. A `_deposit_seen`
/// stage means the exact authorized transfer is already in a block and the
/// recipient holds the funds; only finality (or the temp-wallet payout) is left.
fn deal_phase(state: &str, attempts: &[Value]) -> String {
    let leg = match state {
        "payment_pending" => "payment",
        "delivery_pending" => "payout",
        _ => return state.to_string(),
    };
    let stage = attempts
        .iter()
        .rev()
        .find(|attempt| attempt["kind"].as_str() == Some(leg))
        .and_then(|attempt| attempt["phase"].as_str())
        .unwrap_or("awaiting");
    format!("{leg}_{stage}")
}

fn deal(row: &Row, actor: &str, avatars: &HashMap<String, String>, attempts: &[Value]) -> Value {
    let body: Value = row.get("body");
    let state: String = row.get("state");
    let created_at: DateTime<Utc> = row.get("created_at");
    let owner_actor: String = row.get("owner_actor");
    let taker_actor: String = row.get("taker_actor");
    let is_owner = owner_actor == actor;
    let direction = body["direction"].as_str().unwrap_or("sell").to_string();
    let ever_payer = body["ever_payer"].as_str().unwrap_or_default().to_string();
    let ever_payee = body["ever_payee"].as_str().unwrap_or_default().to_string();
    let (owner_ever, taker_ever) = if direction == "sell" {
        (ever_payer, ever_payee)
    } else {
        (ever_payee, ever_payer)
    };
    let (my_ever, counterparty_ever) = if is_owner {
        (owner_ever, taker_ever)
    } else {
        (taker_ever, owner_ever)
    };
    let (my_leg, counterparty_leg) = match (is_owner, direction.as_str()) {
        (true, "buy") | (false, "sell") => ("payment", "payout"),
        _ => ("payout", "payment"),
    };
    let owner_confirmed = row
        .get::<_, Option<DateTime<Utc>>>("owner_confirmed_at")
        .is_some();
    let taker_confirmed = row
        .get::<_, Option<DateTime<Utc>>>("taker_confirmed_at")
        .is_some();
    let (my_confirmed, counterparty_confirmed) = if is_owner {
        (owner_confirmed, taker_confirmed)
    } else {
        (taker_confirmed, owner_confirmed)
    };
    let my_avatar = avatars
        .get(&my_ever)
        .cloned()
        .unwrap_or_else(|| super::avatar::identicon(&my_ever));
    let counterparty_avatar = avatars
        .get(&counterparty_ever)
        .cloned()
        .unwrap_or_else(|| super::avatar::identicon(&counterparty_ever));
    let counterparty = if is_owner { taker_actor } else { owner_actor };
    let fee_policy = body
        .get("fee_policy")
        .filter(|policy| policy.is_object())
        .cloned()
        .or_else(|| {
            body["usdt_units"]
                .as_str()
                .and_then(|units| units.parse::<u128>().ok())
                .map(|basis| {
                    let stablecoin = super::public_offers::Stablecoin::from_terms(&body)
                        .map(|stablecoin| stablecoin.symbol())
                        .unwrap_or("USDT");
                    super::p2p_fee::fee_policy(basis, stablecoin, 0)
                })
        })
        .unwrap_or(Value::Null);
    let fee_accrued = matches!(state.as_str(), "delivery_pending" | "completed");
    let temp_wallets: Vec<Value> = body
        .get("temp_wallets")
        .and_then(Value::as_array)
        .cloned()
        .or_else(|| body.get("temp_wallet").cloned().map(|wallet| vec![wallet]))
        .unwrap_or_default();
    let phase = deal_phase(&state, attempts);
    json!({
        "id": row.get::<_, Uuid>("id"),
        "offer_id": row.get::<_, Uuid>("offer_id"),
        "state": state,
        "phase": phase,
        "attempts": attempts,
        "role": if is_owner { "owner" } else { "taker" },
        "counterparty": counterparty,
        "my_leg": my_leg,
        "counterparty_leg": counterparty_leg,
        "my_ever": my_ever,
        "counterparty_ever": counterparty_ever,
        "my_avatar": my_avatar,
        "counterparty_avatar": counterparty_avatar,
        "my_confirmed": my_confirmed,
        "counterparty_confirmed": counterparty_confirmed,
        "owner_confirmed": owner_confirmed,
        "taker_confirmed": taker_confirmed,
        "terms": body,
        "temp_wallets": temp_wallets,
        "fee_policy": fee_policy,
        "fee_accrued": fee_accrued,
        "pay_by": row.get::<_, DateTime<Utc>>("pay_by"),
        "payout_by": row.get::<_, Option<DateTime<Utc>>>("payout_by"),
        "expires_at": created_at + Duration::hours(DEAL_LIFETIME_HOURS),
        "created_at": created_at,
    })
}
