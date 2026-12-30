//! Persistent buy and sell advertisements. Publication creates no settlement obligation.
use super::{
    amount,
    error::{invalid, Error, Result},
    model::Direction,
    repo, wallet, Service,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

/// Wider than `escrow::MAX_EVER_UNITS` on purpose: offers settle peer-to-peer and never reach the escrow factory.
const MAX_EVER_OFFER_UNITS: u128 = 1_000_000_000_000 * 1_000_000_000;
const MAX_USDT_OFFER_UNITS: u128 = 1_000_000 * 1_000_000;
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub(crate) enum Stablecoin {
    #[default]
    Usdt,
    Usdc,
}
impl Stablecoin {
    pub(crate) fn symbol(self) -> &'static str {
        match self {
            Self::Usdt => "USDT",
            Self::Usdc => "USDC",
        }
    }
    pub(crate) fn contract(self) -> &'static str {
        match self {
            Self::Usdt => super::config::USDT,
            Self::Usdc => super::config::USDC,
        }
    }
    pub(crate) fn from_terms(terms: &Value) -> Result<Self> {
        Ok(match terms.get("stablecoin").and_then(Value::as_str) {
            None | Some("USDT") => Self::Usdt,
            Some("USDC") => Self::Usdc,
            _ => return Err(invalid("unsupported offer token")),
        })
    }
}
/// The public chart polls `/offers/history` every few seconds, so the feed is
/// bounded by rows rather than by how many advertisements an account may post.
const MAX_HISTORY_ROWS: i64 = 500;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PublicOfferDraft {
    #[serde(default = "legacy_sell_direction")]
    pub direction: Direction,
    #[serde(default)]
    pub stablecoin: Stablecoin,
    pub ever_amount: String,
    pub usdt_amount: String,
    pub usdt_address: String,
    #[serde(default = "default_stablecoin_network")]
    pub stablecoin_network: String,
    #[serde(default)]
    pub stablecoin_asset_id: Option<String>,
    #[serde(default)]
    pub payment_walletconnect: bool,
}
fn default_stablecoin_network() -> String {
    "ethereum".into()
}
fn legacy_sell_direction() -> Direction {
    Direction::Sell
}
impl PublicOfferDraft {
    fn terms(&self, cfg: &super::config::Config) -> Result<Value> {
        self.validated_terms(cfg, false)
    }

    fn validated_terms(&self, cfg: &super::config::Config, pending: bool) -> Result<Value> {
        if !cfg.p2p_offers_mainnet() {
            return Err(invalid(
                "public offers support ERC-20 tokens on Ethereum mainnet only",
            ));
        }
        if self.stablecoin == Stablecoin::Usdt && cfg.p2p_usdt() != self.stablecoin.contract() {
            return Err(invalid(
                "Ethereum mainnet must use the canonical USDT contract",
            ));
        }
        let ever = amount::units(&self.ever_amount, 9)?;
        let usdt = amount::units(&self.usdt_amount, 6)?;
        if ever > MAX_EVER_OFFER_UNITS {
            return Err(invalid(
                "EVER offer amount exceeds the 1,000,000,000,000 EVER limit",
            ));
        }
        if usdt > MAX_USDT_OFFER_UNITS {
            return Err(invalid("USDT offer total exceeds the 1,000,000 USDT limit"));
        }
        let network = crate::route_engine::canonical_network_id(&self.stablecoin_network);
        if network == "tron" {
            return Err(invalid("TRON is not available for new OTC offers"));
        }
        if !crate::route_execution::supports_otc_wallet_network(&network) {
            return Err(invalid("unsupported stablecoin receiving network"));
        }
        let recipient = if pending && self.usdt_address.is_empty() {
            String::new()
        } else {
            let address = self.usdt_address.trim();
            crate::route_execution::validate_otc_wallet_address(&network, address)
                .map_err(|_| invalid("invalid stablecoin receiving address"))?;
            if network == "ethereum" {
                if address == format!("0x{}", "0".repeat(40)) {
                    return Err(invalid("Ethereum wallet address must be nonzero"));
                }
                wallet::address("ethereum", address)?
            } else {
                address.to_string()
            }
        };
        if network != "ethereum"
            && self
                .stablecoin_asset_id
                .as_deref()
                .is_none_or(|asset_id| asset_id.trim().is_empty())
        {
            return Err(invalid("stablecoin asset identity is required"));
        }
        let leg = match self.direction {
            Direction::Buy => super::config::StablecoinLeg::Incoming,
            Direction::Sell => super::config::StablecoinLeg::Outgoing,
        };
        // The legacy route always crosses Ethereum. Vault orders keep the
        // original token, so only a live 1Click quote can set a route floor.
        let minimum = if cfg.p2p_enabled && cfg.intents_vault.is_some() {
            cfg.min_stablecoin_units()?
        } else {
            super::config::required_stablecoin_units(cfg.min_stablecoin_units()?, &network, leg)
        };
        if usdt < minimum {
            return Err(invalid(&format!(
                "stablecoin amount {} is below the {} deal minimum {}",
                amount::decimal(usdt, 6),
                network,
                amount::decimal(minimum, 6)
            )));
        }
        let policy = super::p2p_fee::fee_policy(
            usdt,
            self.stablecoin.symbol(),
            if self.direction == Direction::Buy
                && self.payment_walletconnect
                && !(cfg.p2p_enabled && cfg.intents_vault.is_some())
            {
                cfg.connection_fee_units()?
            } else {
                0
            },
        );
        Ok(json!({
            "direction":self.direction, "ever_amount":amount::decimal(ever,9),
            "stablecoin":self.stablecoin.symbol(),
            "usdt_amount":amount::decimal(usdt,6), "ever_units":ever.to_string(),
            "usdt_units":usdt.to_string(), "usdt_address":recipient,
            "stablecoin_network":network,
            "stablecoin_asset_id":self.stablecoin_asset_id,
            "ever_network_id":42, "ethereum_chain_id":1,
            "usdt_contract":self.stablecoin.contract(),
            "stablecoin_contract":self.stablecoin.contract(),
            "fee_policy":policy,
        }))
    }
}
fn offer(
    (id, seller, body, state, created_at, expires): repo::public_offers::OfferRow,
    avatar: Option<&str>,
) -> Value {
    let avatar = avatar
        .map(str::to_owned)
        .unwrap_or_else(|| super::avatar::identicon(&seller));
    json!({"id":id, "seller_ever":seller,
        "seller_avatar":avatar,
        "owner_ever":seller,
        "terms":body,
        "state":if state == "open" && expires <= Utc::now() {"expired"} else {state.as_str()},
        "created_at":created_at, "expires_at":expires})
}
impl Service {
    pub(crate) async fn public_offers(&self, owner: Option<&str>) -> Result<Value> {
        let client = self.pool.get().await?;
        let rows = match owner {
            Some(actor) => repo::public_offers::offers_by_actor(&client, actor).await?,
            None => repo::public_offers::open_offers(&client).await?,
        };
        let addresses = rows.iter().map(|row| row.1.clone()).collect::<Vec<_>>();
        let avatars = repo::avatar::avatars_for(&client, "everscale", &addresses).await?;
        let keys = rows
            .iter()
            .map(|row| {
                let terms = &row.2;
                let network = terms["stablecoin_network"].as_str().unwrap_or("ethereum");
                [
                    super::aml::key("everscale", &row.1).ok(),
                    terms["usdt_address"]
                        .as_str()
                        .and_then(|address| super::aml::key(network, address).ok()),
                ]
            })
            .collect::<Vec<_>>();
        let scores = super::aml::scores(&client, keys.iter().flatten().flatten().cloned()).await;
        Ok(Value::Array(
            rows.into_iter()
                .zip(keys)
                .map(|(row, wallets)| {
                    let avatar = avatars.get(&row.1).map(String::as_str);
                    let mut item = offer(row, avatar);
                    let [ever, stablecoin] = wallets.map(|wallet| {
                        wallet
                            .and_then(|key| scores.get(&key))
                            .copied()
                            .unwrap_or_default()
                    });
                    item["ever_aml_score"] = json!(ever);
                    item["stablecoin_aml_score"] = json!(stablecoin);
                    item
                })
                .collect(),
        ))
    }
    /// Public chart history contains publication terms only; closed offers stay
    /// in history without exposing their wallet addresses or current state.
    pub(crate) async fn public_offer_history(&self) -> Result<Value> {
        let client = self.pool.get().await?;
        let rows = repo::public_offers::offer_history(&client, MAX_HISTORY_ROWS).await?;
        Ok(Value::Array(
            rows.iter()
                .map(|(id, body, created_at)| {
                    let terms: &Value = body;
                    json!({
                        "id": id,
                        "created_at": created_at,
                        "terms": {
                            "direction": terms.get("direction").cloned().unwrap_or(json!("sell")),
                            "ever_amount": terms.get("ever_amount").cloned().unwrap_or(Value::Null),
                            "usdt_amount": terms.get("usdt_amount").cloned().unwrap_or(Value::Null),
                            "stablecoin": terms.get("stablecoin").cloned().unwrap_or(json!("USDT")),
                        }
                    })
                })
                .collect(),
        ))
    }
    pub(super) async fn offer_terms(
        &self,
        draft: &PublicOfferDraft,
        pending: bool,
    ) -> Result<Value> {
        let mut terms = if pending {
            draft.validated_terms(&self.cfg, true)?
        } else {
            draft.terms(&self.cfg)?
        };
        let receiving_network = terms["stablecoin_network"]
            .as_str()
            .ok_or_else(|| invalid("offer receiving network is malformed"))?
            .to_string();
        let asset_id = terms["stablecoin_asset_id"].as_str().map(str::to_string);
        let provider = self.near_intents.as_ref().ok_or(Error::RouteUnavailable)?;
        let asset = crate::route_engine::Asset::new(
            terms["stablecoin"].as_str().unwrap_or("USDT"),
            Some(&receiving_network),
        )?;
        let token_result = match asset_id {
            Some(asset_id) => provider.token_for_asset_id(&asset, &asset_id).await,
            None => provider.unique_token_for_asset(&asset).await,
        };
        let token = token_result.map_err(|_| {
            invalid("stablecoin is unavailable or ambiguous on the selected network")
        })?;
        if !token
            .symbol
            .eq_ignore_ascii_case(terms["stablecoin"].as_str().unwrap_or_default())
            || token.decimals != Some(6)
            || (receiving_network == "ethereum"
                && token.contract_address.as_deref().is_none_or(|address| {
                    !address.eq_ignore_ascii_case(
                        terms["stablecoin_contract"].as_str().unwrap_or_default(),
                    )
                }))
        {
            return Err(invalid("selected network token does not match the offer"));
        }
        let contract = token
            .contract_address
            .as_deref()
            .filter(|contract| !contract.trim().is_empty())
            .ok_or_else(|| invalid("selected network token has no wallet transfer contract"))?;
        if super::config::evm_chain_id(&receiving_network).is_some()
            && crate::route_execution::validate_otc_wallet_address(&receiving_network, contract)
                .is_err()
        {
            return Err(invalid("selected network token contract is invalid"));
        }
        terms["stablecoin_contract"] = json!(contract);
        terms["usdt_contract"] = json!(contract);
        terms["stablecoin_asset_id"] = json!(token.asset_id);

        // The vault collects the fee in the NEP-141 representation of the
        // deposited token. No fee swap on the seller's chain is required.
        if self.cfg.intents_vault.is_some() && self.cfg.p2p_enabled {
            if !self.cfg.funding_networks().contains(&receiving_network)
                || pay3flow_wallets::intents_asset::token(
                    &receiving_network,
                    terms["stablecoin"].as_str().unwrap_or_default(),
                ) != Some(token.asset_id.as_str())
            {
                return Err(Error::RouteUnavailable);
            }
            terms["fee_policy"]["asset"] = terms["stablecoin"].clone();
            terms["fee_policy"]["conversion"]["to"] = terms["stablecoin"].clone();
            return Ok(terms);
        }
        let fee_recipient = self
            .cfg
            .fee_recipients
            .get(&receiving_network)
            .ok_or_else(|| invalid("service-fee recipient is not configured for this network"))?;
        crate::route_execution::validate_otc_wallet_address(&receiving_network, fee_recipient)
            .map_err(|_| invalid("invalid service-fee recipient for the offer network"))?;
        let fee_asset = crate::route_engine::Asset::new("USDT", Some(&receiving_network))?;
        let fee_token = provider
            .unique_token_for_asset(&fee_asset)
            .await
            .map_err(|_| Error::RouteUnavailable)?;
        if fee_token.decimals != Some(6)
            || fee_token
                .contract_address
                .as_deref()
                .is_none_or(|address| address.trim().is_empty())
        {
            return Err(Error::RouteUnavailable);
        }
        let direct_network = self.p2p_direct_network_available(&receiving_network);
        let mut route_available = false;
        for source_token in provider.supported_tokens().await {
            let source_network =
                crate::route_engine::canonical_network_id(&source_token.blockchain);
            if !matches!(
                source_token.symbol.to_ascii_uppercase().as_str(),
                "USDT" | "USDC"
            ) || !crate::route_execution::supports_otc_wallet_network(&source_network)
            {
                continue;
            }
            let Ok(source) = source_token.asset() else {
                continue;
            };
            let payment_route =
                (source == asset && source_token.asset_id == token.asset_id && direct_network)
                    || (source != asset && provider.route_available(&source, &asset).await);
            let fee_route = if source == fee_asset && source_token.asset_id == fee_token.asset_id {
                direct_network
            } else {
                provider.route_available(&source, &fee_asset).await
            };
            if payment_route && fee_route {
                route_available = true;
                break;
            }
        }
        if !route_available {
            return Err(invalid(
                "no supported payment and service-fee route reaches this network",
            ));
        }
        Ok(terms)
    }
    pub(crate) async fn post_public_offer(
        &self,
        actor: &str,
        key: &str,
        draft: PublicOfferDraft,
    ) -> Result<Value> {
        if !self.public_offers_available() {
            return Err(Error::Disabled);
        }
        let terms = self.offer_terms(&draft, false).await?;
        let seller = self.wallet(actor, "everscale").await?;
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        // Serialize idempotent replays for this account.
        repo::public_offers::lock_account(&tx, &format!("otc-offers:{actor}")).await?;
        // A pending deposit already owns its publication key, even if an
        // operator switches to advertisement-only mode before finality.
        if repo::funding::by_key(&tx, actor, key).await?.is_some() {
            return Err(Error::Conflict(
                "publication key is reserved for funding".into(),
            ));
        }
        if let Some(row) = repo::public_offers::offer_by_key(&tx, actor, key).await? {
            if row.2 != terms || row.1 != seller {
                return Err(Error::Conflict(
                    "publication key reused with different terms".into(),
                ));
            }
            let avatar = repo::avatar::avatar_for(&tx, "everscale", &row.1).await?;
            return Ok(offer(row, avatar.as_deref()));
        }
        let row =
            repo::public_offers::insert_offer(&tx, &Uuid::new_v4(), actor, &seller, &terms, key)
                .await?;
        let notify_id = row.0;
        let notify_seller = row.1.clone();
        let notify_body = row.2.clone();
        let seller_avatar = repo::avatar::avatar_for(&tx, "everscale", &seller).await?;
        let result = offer(row, seller_avatar.as_deref());
        tx.commit().await?;
        self.notify_offer(notify_id, notify_seller, notify_body);
        Ok(result)
    }
    pub(super) fn notify_offer(&self, notify_id: Uuid, notify_seller: String, notify_body: Value) {
        if let Some(bot) = self.telegram.clone() {
            let direction = notify_body
                .get("direction")
                .and_then(Value::as_str)
                .unwrap_or("sell")
                .to_string();
            let ever_amount = notify_body
                .get("ever_amount")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let stablecoin = notify_body
                .get("stablecoin")
                .and_then(Value::as_str)
                .unwrap_or("USDT")
                .to_string();
            let stablecoin_amount = notify_body
                .get("usdt_amount")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            tokio::spawn(async move {
                if let Err(error) = bot
                    .notify(pay3flow_runtime::offers::Offer {
                        id: notify_id,
                        seller: notify_seller,
                        direction,
                        ever_amount,
                        stablecoin,
                        stablecoin_amount,
                    })
                    .await
                {
                    tracing::warn!(%error, "Telegram OTC offer notification failed");
                }
            });
        }
    }
    pub(crate) async fn cancel_public_offer(&self, actor: &str, id: Uuid) -> Result<Value> {
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        let row = repo::public_offers::cancel_offer(&tx, &id, actor)
            .await?
            .ok_or(Error::NotFound)?;
        if row.2["background"] == true {
            repo::funding::refund(&tx, id).await?;
        }
        let avatar = repo::avatar::avatar_for(&tx, "everscale", &row.1).await?;
        tx.commit().await?;
        Ok(offer(row, avatar.as_deref()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn draft() -> PublicOfferDraft {
        PublicOfferDraft {
            direction: Direction::Sell,
            stablecoin: Stablecoin::Usdt,
            ever_amount: "250".into(),
            usdt_amount: "30".into(),
            usdt_address: format!("0x{}", "a".repeat(40)),
            stablecoin_network: "ethereum".into(),
            stablecoin_asset_id: None,
            payment_walletconnect: false,
        }
    }
    #[test]
    fn sale_has_exact_mainnet_terms_and_never_needs_usdt_inventory() {
        let cfg = super::super::config::Config::default();
        let terms = draft().terms(&cfg).unwrap();
        assert_eq!(terms["ever_units"], "250000000000");
        assert_eq!(terms["usdt_units"], "30000000");
        assert_eq!(terms["ethereum_chain_id"], 1);
        assert_eq!(
            terms["fee_policy"]["version"],
            super::super::p2p_fee::P2P_FEE_VERSION
        );
        assert_eq!(terms["fee_policy"]["rate"], "0.03");
        assert_eq!(terms["fee_policy"]["floor"], "0");
        assert_eq!(terms["fee_policy"]["precision"], 6);
        assert_eq!(terms["fee_policy"]["basis_units"], "30000000");
        assert_eq!(terms["fee_policy"]["service_fee_units"], "900000");
        assert_eq!(terms["fee_policy"]["connection_fee_units"], "0");
        assert_eq!(terms["fee_policy"]["fee_units"], "900000");
        assert_eq!(terms["fee_policy"]["net_units"], "30000000");
        assert_eq!(terms["fee_policy"]["gross_units"], "30900000");
        assert_eq!(terms["fee_policy"]["asset"], "USDT");
        assert_eq!(terms["fee_policy"]["basis_asset"], "USDT");
        assert_eq!(terms["fee_policy"]["conversion"]["rate"], "1");
        assert_eq!(terms["fee_policy"]["conversion"]["from"], "USDT");
        let mut usdc = draft();
        usdc.stablecoin = Stablecoin::Usdc;
        let usdc_terms = usdc.terms(&cfg).unwrap();
        assert_eq!(usdc_terms["stablecoin"], "USDC");
        assert_eq!(usdc_terms["fee_policy"]["asset"], "USDT");
        assert_eq!(usdc_terms["fee_policy"]["basis_asset"], "USDC");
        assert_eq!(usdc_terms["fee_policy"]["fee_units"], "900000");
        assert_eq!(usdc_terms["fee_policy"]["conversion"]["rate"], "1");
        assert_eq!(terms["fee_policy"]["asset"], "USDT");
        assert_eq!(terms["fee_policy"]["payer"], "stablecoin_sender");
        assert_eq!(terms["fee_policy"]["withheld"], true);
        for value in ["0", "-1", "0.0000000001", "1000000000001", "NaN"] {
            let mut item = draft();
            item.ever_amount = value.into();
            assert!(item.terms(&cfg).is_err(), "{value}");
        }
        let mut item = draft();
        item.ever_amount = "1000000000000".into();
        assert_eq!(
            item.terms(&cfg).unwrap()["ever_units"],
            "1000000000000000000000"
        );
        for value in ["0", "-1", "0.0000001", "0.3", "1000001"] {
            let mut item = draft();
            item.usdt_amount = value.into();
            assert!(item.terms(&cfg).is_err(), "{value}");
        }
        let mut item = draft();
        item.usdt_address = format!("0x{}", "0".repeat(40));
        assert!(item.terms(&cfg).is_err());
    }

    #[test]
    fn offer_terms_bind_the_receiving_network_and_token_identity() {
        let cfg = super::super::config::Config::default();
        let mut item = draft();
        item.stablecoin_network = "NEAR".into();
        item.stablecoin_asset_id = Some("nep141:usdt.near".into());
        item.usdt_address = "alice.near".into();
        let terms = item.terms(&cfg).unwrap();
        assert_eq!(terms["stablecoin_network"], "near");
        assert_eq!(terms["stablecoin_asset_id"], "nep141:usdt.near");
        assert_eq!(terms["usdt_address"], "alice.near");

        item.stablecoin_asset_id = None;
        assert!(item.terms(&cfg).is_err());
        item.stablecoin_asset_id = Some("nep141:usdt.near".into());
        item.usdt_address = "not an account".into();
        assert!(item.terms(&cfg).is_err());
    }

    #[test]
    fn only_a_buy_offer_can_book_walletconnect_for_its_payer() {
        let cfg = super::super::config::Config::default();
        let mut offer = draft();
        offer.payment_walletconnect = true;
        assert_eq!(
            offer.terms(&cfg).unwrap()["fee_policy"]["connection_fee_units"],
            "0"
        );
        offer.direction = Direction::Buy;
        assert_eq!(
            offer.terms(&cfg).unwrap()["fee_policy"]["connection_fee_units"],
            "500000"
        );
        offer.payment_walletconnect = false;
        assert_eq!(
            offer.terms(&cfg).unwrap()["fee_policy"]["connection_fee_units"],
            "0"
        );
    }

    #[test]
    fn offer_minimums_enforce_product_and_network_technical_floors() {
        use super::super::config::{required_stablecoin_units, StablecoinLeg};
        let cfg = super::super::config::Config::default();
        // The $30 product floor applies in addition to technical route floors.
        let mut item = draft();
        item.usdt_amount = "29.999999".into();
        assert!(item.terms(&cfg).is_err());
        item.usdt_amount = "30".into();
        assert!(item.terms(&cfg).is_ok());
        let floor = cfg.min_stablecoin_units().unwrap();
        assert_eq!(
            required_stablecoin_units(floor, "ethereum", StablecoinLeg::Outgoing),
            30_000_000
        );
        assert_eq!(
            required_stablecoin_units(floor, "solana", StablecoinLeg::Incoming),
            30_000_000
        );

        // TRON stays unsupported even when its address and token are valid.
        item.stablecoin_network = "tron".into();
        item.stablecoin_asset_id = Some("nep141:trx-usdt.omft.near".into());
        item.usdt_address = "T9yD14Nj9j7xAB4dbGeiX9h8unkKHxuWwb".into();
        item.direction = Direction::Buy;
        item.usdt_amount = "100.2".into();
        assert!(item.terms(&cfg).is_err());
    }

    #[test]
    fn offer_minimum_follows_configured_min_usdt() {
        use super::super::config::StablecoinLeg;

        let mut cfg = super::super::config::Config::default();
        cfg.min_usdt = "1".into();
        let mut item = draft();
        item.usdt_amount = "0.999999".into();
        assert!(item.terms(&cfg).is_err());
        item.usdt_amount = "1".into();
        assert!(item.terms(&cfg).is_ok());
        assert_eq!(
            super::super::config::required_stablecoin_units(
                cfg.min_stablecoin_units().unwrap(),
                "ethereum",
                StablecoinLeg::Outgoing,
            ),
            1_000_000
        );
    }

    #[test]
    fn vault_orders_apply_three_percent_to_the_net_without_an_ethereum_floor() {
        let mut cfg = super::super::config::Config {
            p2p_enabled: true,
            min_usdt: "0.01".into(),
            ..Default::default()
        };
        let mut item = draft();
        item.direction = Direction::Buy;
        item.stablecoin_network = "near".into();
        item.stablecoin_asset_id = Some("nep141:usdt.tether-token.near".into());
        item.usdt_address = "buyer.near".into();
        item.usdt_amount = "0.01".into();
        assert!(item.terms(&cfg).is_err());
        cfg.intents_vault = Some("vault.near".into());
        item.payment_walletconnect = true;
        for (net, fee, gross) in [
            ("0.01", "300", "10300"),
            ("5", "150000", "5150000"),
            ("11.889", "356670", "12245670"),
            ("100.000001", "3000001", "103000002"),
        ] {
            item.usdt_amount = net.into();
            let terms = item.terms(&cfg).unwrap();
            assert_eq!(terms["fee_policy"]["service_fee_units"], fee);
            assert_eq!(terms["fee_policy"]["gross_units"], gross);
        }
        item.usdt_amount = "0.009999".into();
        assert!(item.terms(&cfg).is_err());
    }

    #[test]
    fn stablecoin_minimums_are_lower_bounds_per_network_and_leg() {
        use super::super::config::{
            minimum_stablecoin_units, stablecoin_withdraw_fee_units, StablecoinLeg,
        };
        assert_eq!(stablecoin_withdraw_fee_units("ethereum"), 300_000);
        assert_eq!(stablecoin_withdraw_fee_units("solana"), 10_039);
        assert_eq!(stablecoin_withdraw_fee_units("near"), 0);
        assert_eq!(
            minimum_stablecoin_units("ethereum", StablecoinLeg::Outgoing),
            300_065
        );
        assert_eq!(
            minimum_stablecoin_units("solana", StablecoinLeg::Outgoing),
            300_001
        );
        assert_eq!(
            minimum_stablecoin_units("solana", StablecoinLeg::Incoming),
            300_065
        );
        assert_eq!(
            minimum_stablecoin_units("near", StablecoinLeg::Incoming),
            300_065
        );
        assert_eq!(
            minimum_stablecoin_units("sei", StablecoinLeg::Outgoing),
            300_001
        );
    }

    #[test]
    fn buy_and_legacy_sell_directions_are_explicit_and_strict() {
        let cfg = super::super::config::Config::default();
        let body = json!({"ever_amount":"100","usdt_amount":"30","usdt_address":format!("0x{}","b".repeat(40))});
        let legacy: PublicOfferDraft = serde_json::from_value(body.clone()).unwrap();
        assert_eq!(legacy.terms(&cfg).unwrap()["direction"], "sell");
        let mut buy = body.clone();
        buy["direction"] = json!("buy");
        let buy: PublicOfferDraft = serde_json::from_value(buy).unwrap();
        assert_eq!(buy.terms(&cfg).unwrap()["direction"], "buy");
        assert_eq!(buy.terms(&cfg).unwrap()["ethereum_chain_id"], 1);
        assert_eq!(
            buy.terms(&cfg).unwrap()["usdt_contract"],
            super::super::config::USDT
        );
        let mut usdc = body.clone();
        usdc["stablecoin"] = json!("USDC");
        let usdc: PublicOfferDraft = serde_json::from_value(usdc).unwrap();
        assert_eq!(usdc.terms(&cfg).unwrap()["stablecoin"], "USDC");
        assert_eq!(
            usdc.terms(&cfg).unwrap()["stablecoin_contract"],
            super::super::config::USDC
        );
        assert_eq!(usdc.terms(&cfg).unwrap()["fee_policy"]["asset"], "USDT");
        assert_eq!(
            usdc.terms(&cfg).unwrap()["fee_policy"]["conversion"],
            json!({"from": "USDC", "to": "USDT", "rate": "1"})
        );
        assert_eq!(
            usdc.terms(&cfg).unwrap()["fee_policy"]["fee_units"],
            "900000"
        );
        let mut invalid = body;
        invalid["direction"] = json!("anything");
        assert!(serde_json::from_value::<PublicOfferDraft>(invalid).is_err());
    }

    #[test]
    fn offers_reject_a_testnet_even_when_the_peer_contour_is_configured_for_it() {
        let cfg = super::super::config::Config {
            p2p_ethereum_chain_id: Some(5),
            p2p_usdt_contract: Some(format!("0x{}", "c".repeat(40))),
            ..Default::default()
        };
        assert!(draft().terms(&cfg).is_err());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "requires OTC_TEST_DATABASE_URL"]
    async fn buy_publication_preserves_direction_replay_ownership_and_cancellation() {
        let (mut service, task, _) = super::super::tests::fixture().await;
        let cfg = std::sync::Arc::make_mut(&mut service.cfg);
        cfg.enabled = false;
        cfg.public_offers_enabled = true;
        cfg.everwallet_code_hashes = vec![super::super::everwallet::CODE_HASH.into()];
        let client = service.pool.get().await.unwrap();
        let owner = format!("0:{}", "b".repeat(64));
        client.execute("INSERT INTO otc_wallets(actor,chain,address,verified_at) VALUES('buyer','everscale',$1,now())", &[&owner]).await.unwrap();
        let mut buy = draft();
        buy.direction = Direction::Buy;
        let offer = service
            .post_public_offer("buyer", "buy-key", buy)
            .await
            .unwrap();
        assert_eq!(offer["terms"]["direction"], "buy");
        assert_eq!(offer["owner_ever"], owner);
        let mut replay = draft();
        replay.direction = Direction::Buy;
        assert_eq!(
            service
                .post_public_offer("buyer", "buy-key", replay)
                .await
                .unwrap(),
            offer
        );
        assert!(matches!(
            service.post_public_offer("buyer", "buy-key", draft()).await,
            Err(Error::Conflict(_))
        ));
        let id = Uuid::parse_str(offer["id"].as_str().unwrap()).unwrap();
        assert!(matches!(
            service.cancel_public_offer("other", id).await,
            Err(Error::NotFound)
        ));
        let cancelled = service.cancel_public_offer("buyer", id).await.unwrap();
        assert_eq!(cancelled["state"], "cancelled");
        let mut replay = draft();
        replay.direction = Direction::Buy;
        assert_eq!(
            service
                .post_public_offer("buyer", "buy-key", replay)
                .await
                .unwrap(),
            cancelled
        );
        let history = service.public_offer_history().await.unwrap();
        assert_eq!(history.as_array().unwrap().len(), 1);
        assert_eq!(history[0]["id"], offer["id"]);
        assert_eq!(history[0]["terms"]["direction"], "buy");
        assert!(history[0]["terms"].get("usdt_address").is_none());
        assert!(service
            .public_offers(None)
            .await
            .unwrap()
            .as_array()
            .unwrap()
            .is_empty());
        assert_eq!(
            service.public_offers(Some("buyer")).await.unwrap()[0]["terms"]["direction"],
            "buy"
        );
        for table in ["otc_trades", "otc_attempts", "otc_outbox"] {
            assert_eq!(
                client
                    .query_one(&format!("SELECT count(*) FROM {table}"), &[])
                    .await
                    .unwrap()
                    .get::<_, i64>(0),
                0
            );
        }
        task.abort();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "requires OTC_TEST_DATABASE_URL"]
    async fn one_account_publishes_as_many_offers_as_it_wants() {
        let (mut service, task, _) = super::super::tests::fixture().await;
        let cfg = std::sync::Arc::make_mut(&mut service.cfg);
        cfg.enabled = false;
        cfg.public_offers_enabled = true;
        cfg.everwallet_code_hashes = vec![super::super::everwallet::CODE_HASH.into()];
        let client = service.pool.get().await.unwrap();
        let owner = format!("0:{}", "e".repeat(64));
        client.execute("INSERT INTO otc_wallets(actor,chain,address,verified_at) VALUES('many','everscale',$1,now())", &[&owner]).await.unwrap();
        let mut ids = Vec::new();
        for index in 0..12 {
            let offer = service
                .post_public_offer("many", &format!("bulk-key-{index}"), draft())
                .await
                .unwrap();
            ids.push(offer["id"].as_str().unwrap().to_string());
        }
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 12);
        assert_eq!(
            service
                .public_offers(Some("many"))
                .await
                .unwrap()
                .as_array()
                .unwrap()
                .len(),
            12
        );
        task.abort();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "requires OTC_TEST_DATABASE_URL"]
    async fn publication_is_durable_idempotent_owned_and_separate_from_settlement() {
        let (mut service, task, _) = super::super::tests::fixture().await;
        let cfg = std::sync::Arc::make_mut(&mut service.cfg);
        cfg.enabled = false;
        cfg.public_offers_enabled = true;
        cfg.everwallet_code_hashes = vec![super::super::everwallet::CODE_HASH.into()];
        let client = service.pool.get().await.unwrap();
        client.execute("INSERT INTO otc_wallets(actor,chain,address,verified_at) VALUES('seller','everscale',$1,now())", &[&format!("0:{}","a".repeat(64))]).await.unwrap();
        let (a, b) = tokio::join!(
            service.post_public_offer("seller", "retry-key", draft()),
            service.post_public_offer("seller", "retry-key", draft())
        );
        let a = a.unwrap();
        assert_eq!(a, b.unwrap());
        assert_eq!(
            service
                .public_offers(None)
                .await
                .unwrap()
                .as_array()
                .unwrap()
                .len(),
            1
        );
        let id = Uuid::parse_str(a["id"].as_str().unwrap()).unwrap();
        let mut changed = draft();
        changed.usdt_amount = "31".into();
        assert!(matches!(
            service
                .post_public_offer("seller", "retry-key", changed)
                .await,
            Err(Error::Conflict(_))
        ));
        assert!(matches!(
            service.cancel_public_offer("other", id).await,
            Err(Error::NotFound)
        ));
        for table in ["otc_trades", "otc_attempts", "otc_outbox"] {
            let count: i64 = client
                .query_one(&format!("SELECT count(*) FROM {table}"), &[])
                .await
                .unwrap()
                .get(0);
            assert_eq!(count, 0, "publication wrote to {table}");
        }
        client
            .execute(
                "UPDATE otc_wallets SET verified_at=now()-make_interval(days=>8) WHERE actor='seller'",
                &[],
            )
            .await
            .unwrap();
        assert!(matches!(
            service
                .post_public_offer("seller", "expired-proof", draft())
                .await,
            Err(Error::VerificationRequired("everscale"))
        ));
        std::sync::Arc::make_mut(&mut service.cfg).public_offers_enabled = false;
        assert!(matches!(
            service
                .post_public_offer("seller", "disabled", draft())
                .await,
            Err(Error::Disabled)
        ));
        assert_eq!(
            service.cancel_public_offer("seller", id).await.unwrap()["state"],
            "cancelled"
        );
        assert!(matches!(
            service.cancel_public_offer("seller", id).await,
            Err(Error::NotFound)
        ));
        assert!(service
            .public_offers(None)
            .await
            .unwrap()
            .as_array()
            .unwrap()
            .is_empty());
        assert_eq!(
            service
                .public_offers(Some("seller"))
                .await
                .unwrap()
                .as_array()
                .unwrap()
                .len(),
            1
        );
        task.abort();
    }
}
