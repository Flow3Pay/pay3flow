//! Replicated views are free. Only submit a command when its next receipt
//! can actually run, including when a previous worker lost its RPC response.
use super::*;

const ONE: u128 = 10u128.pow(24);
const LOT: u128 = ONE / 10;

fn quantity(pool: u128, max_price: u128, deficit: u128) -> u128 {
    deficit.min(pool.saturating_mul(ONE) / max_price) / LOT * LOT
}

impl Service {
    async fn swap_liquid(&self) -> Result<u128> {
        let value = self
            .vault_view(self.vault_account(true)?, "liquid", json!({}))
            .await?;
        amount::integer(value.as_str().ok_or(Error::Unavailable)?)
    }

    async fn intake_config(&self) -> Result<Value> {
        let cfg = self.deployment().await?;
        let status = self
            .vault_view(self.vault_account(false)?, "fuel_status", json!({}))
            .await?;
        // Keep the emergency buffer for existing obligations and refills.
        let floor = units(&cfg["fuel"], "minimum")? / 2;
        if units(&status, "liquid")?.min(self.swap_liquid().await?) < floor {
            return Err(Error::RouteUnavailable);
        }
        Ok(cfg)
    }

    pub(in crate::otc) async fn funding_policy(&self, terms: &mut Value) -> Result<u128> {
        let cfg = self.intake_config().await?;
        let basis = units(terms, "usdt_units")?;
        if basis > 1_000_000_000_000 {
            return Err(Error::RouteUnavailable);
        }
        let bps = fee_bps(&cfg)?;
        let fee = (basis * bps).div_ceil(10_000);
        let policy = &mut terms["fee_policy"];
        policy["version"] = json!("intents-v5");
        policy["rate"] = json!(amount::decimal(bps, 4));
        policy["fee_units"] = json!(fee.to_string());
        policy["service_fee_units"] = json!(fee.to_string());
        policy["gross_units"] = json!((basis + fee).to_string());
        units(&cfg, "execution")
    }

    pub(in crate::otc) async fn funding_rate(&self) -> Result<String> {
        Ok(amount::decimal(fee_bps(&self.intake_config().await?)?, 4))
    }

    async fn intents_balance(&self, token: &str) -> Result<u128> {
        let value = self
            .vault_view(
                "intents.near",
                "mt_balance_of",
                json!({"account_id":self.vault_account(false)?,"token_id":token}),
            )
            .await?;
        amount::integer(value.as_str().ok_or(Error::Unavailable)?)
    }

    pub(super) async fn fuel_tick(&self) -> Result<()> {
        let direct = self.vault_account(false)?;
        let status = self.vault_view(direct, "fuel_status", json!({})).await?;
        let fuel = &status["fuel"];
        if fuel["retry_after"].as_u64().ok_or(Error::Unavailable)? > Utc::now().timestamp() as u64 {
            return Ok(());
        }
        let job = &fuel["job"];
        if !job.is_null() {
            let route = &job["route"];
            let op = match field(job, "step")? {
                "Ready" | "Unwrap" | "Forward" => "fuel_step",
                "Awaiting" => {
                    if self.intents_balance("nep141:wrap.near").await? >= units(job, "amount")? {
                        "fuel_step"
                    } else {
                        let token = asset("near", field(job, "symbol")?)?;
                        if self.intents_balance(token).await? < units(route, "input")? {
                            return Ok(());
                        }
                        let status = self
                            .near_intents
                            .as_ref()
                            .ok_or(Error::Disabled)?
                            .status(field(route, "account")?)
                            .await?;
                        if status.status != "REFUNDED" {
                            return Ok(());
                        }
                        "recover_fuel"
                    }
                }
                _ => return Ok(()),
            };
            return self
                .vault_command(json!({"op":op,"id":field(route,"account")?}))
                .await;
        }
        let policy = &fuel["policy"];
        let here = units(&status, "liquid")?;
        let there = self.swap_liquid().await?;
        let lower = here.min(there);
        if lower >= units(policy, "minimum")? {
            return Ok(());
        }
        let recipient = if here <= there {
            direct
        } else {
            self.vault_account(true)?
        };
        let deficit = units(policy, "target")?
            .checked_sub(lower)
            .ok_or(Error::Unavailable)?;
        let price = units(policy, "max_price")?;
        if !(1..=1_000_000_000).contains(&price) {
            return Err(Error::Unavailable);
        }
        for (symbol, key) in [("USDT", "usdt"), ("USDC", "usdc")] {
            let pool = units(fuel, key)?;
            let amount = quantity(pool, price, deficit);
            if amount == 0 {
                continue;
            }
            let proposal = match self
                .vault_quote(
                    asset("near", symbol)?,
                    "nep141:wrap.near",
                    direct,
                    amount,
                    Quote::Fuel,
                )
                .await
            {
                Ok(quote) => quote,
                Err(error) => {
                    tracing::debug!(%symbol,%error,"otc.intents.refill_quote_failed");
                    continue;
                }
            };
            let input = units(&proposal["fields"], "amountIn")?;
            if proposal["fields"]["refundFee"] != "0"
                || input == 0
                || input > pool.min(amount * price / ONE)
            {
                continue;
            }
            tracing::debug!(%recipient,%amount,%symbol,%input,"otc.intents.refill");
            return self
                .vault_command(
                    json!({"op":"refuel","id":symbol,"payee":recipient,"quote":proposal}),
                )
                .await;
        }
        tracing::debug!(%lower,"otc.intents.insufficient_earned_fees_or_price_limit");
        Ok(())
    }
}

fn fee_bps(cfg: &Value) -> Result<u128> {
    cfg["fee_bps"]
        .as_u64()
        .filter(|n| (1..=10_000).contains(n))
        .map(u128::from)
        .ok_or(Error::Unavailable)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn buy_whole_lots_within_reserve_and_target() {
        assert_eq!(quantity(0, 3_000_000, ONE), 0);
        assert_eq!(quantity(299_999, 3_000_000, ONE), 0);
        assert_eq!(quantity(300_000, 3_000_000, ONE), LOT);
        assert_eq!(quantity(9_000_000, 3_000_000, ONE + 1), ONE);
    }
}
