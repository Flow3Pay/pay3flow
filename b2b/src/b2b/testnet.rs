use serde::Deserialize;

use super::model::{CreateCheckoutRequest, QuoteRequest, QuoteSide};
use super::{Error, QuoteTarget, Result, Service};

const BASE_USDC: &str = "nep141:base-0x38d81431b9f76d9699af7517040d5221d9dea252.tp-omft.testnet";
const BASE_USDT: &str = "nep141:base-0xc15cf5600225302675604310094f134e88705e62.tp-omft.testnet";
const ETH_USDC: &str = "nep141:eth-0x2e6ad9e6d59bb4585ea0e6762c3b637dde29dad2.tp-omft.testnet";
const ETH_USDT: &str = "nep141:eth-0x650f12ba31777de8ded47287a8cc86be737646fe.tp-omft.testnet";

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Source {
    Base,
    Ethereum,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TestCheckout {
    source: Source,
    amount: String,
    recipient: String,
    refund_address: String,
}

impl TestCheckout {
    pub(crate) fn checkout(self) -> Result<CreateCheckoutRequest> {
        let (source, destination, receiving_asset) = match self.source {
            Source::Base => ("base", "ethereum", ETH_USDT),
            Source::Ethereum => ("ethereum", "base", BASE_USDT),
        };
        let refund = self.refund_address.trim();
        if !matches!(refund.strip_prefix("0x"), Some(address) if address.len() == 40
            && address.bytes().all(|byte| byte.is_ascii_hexdigit())
            && address.bytes().any(|byte| byte != b'0'))
        {
            return Err(Error::Invalid("Invalid testnet refund address".into()));
        }
        Ok(CreateCheckoutRequest {
            quote: QuoteRequest {
                input: QuoteSide {
                    asset: "USDC".into(),
                    network: source.into(),
                    amount: None,
                    asset_id: None,
                },
                output: QuoteSide {
                    asset: "USDT".into(),
                    network: destination.into(),
                    amount: Some(self.amount),
                    asset_id: Some(receiving_asset.into()),
                },
                recipient: self.recipient,
                refund_address: self.refund_address,
                env: Some("test".into()),
                external_id: None,
                metadata: None,
            },
            success_url: None,
        })
    }
}

pub(super) fn validate_provider(base_url: &str) -> anyhow::Result<()> {
    let url = reqwest::Url::parse(base_url)?;
    anyhow::ensure!(
        url.path() == "/"
            && url.query().is_none()
            && url.fragment().is_none()
            && url.username().is_empty()
            && url.password().is_none()
            && ((url.scheme() == "https"
                && url.host_str() == Some("www.usetidepool.tech")
                && url.port().is_none())
                || (url.scheme() == "http" && url.host_str() == Some("127.0.0.1"))),
        "B2B Tidepool checkout requires the Tidepool testnet API or a loopback fixture"
    );
    Ok(())
}

pub(super) fn tidepool_origin(target: &QuoteTarget) -> Option<&'static str> {
    if target.from.symbol != "USDC" || target.to.symbol != "USDT" {
        return None;
    }
    match (
        target.from.location.as_deref(),
        target.to.location.as_deref(),
        target.output_asset_id.as_deref(),
    ) {
        (Some("base"), Some("ethereum"), Some(ETH_USDT)) => Some(BASE_USDC),
        (Some("ethereum"), Some("base"), Some(BASE_USDT)) => Some(ETH_USDC),
        _ => None,
    }
}

pub(super) fn is_tidepool_checkout(asset_id: Option<&str>) -> bool {
    matches!(asset_id, Some(BASE_USDT | ETH_USDT))
}

impl Service {
    pub(crate) fn require_tidepool_checkout(&self) -> Result<()> {
        self.tidepool_checkout.then_some(()).ok_or(Error::NotFound)
    }
}
