// NEP-245 IDs, including the bridge representation of each source token.
// A quote cannot introduce an arbitrary token or spend another order's asset.
pub fn token(network: &str, symbol: &str) -> Option<&'static str> {
    Some(match (network, symbol) {
        ("near", "USDT") => "nep141:usdt.tether-token.near",
        ("ethereum", "USDT") => "nep141:eth-0xdac17f958d2ee523a2206206994597c13d831ec7.omft.near",
        ("solana", "USDT") => "nep141:sol-c800a4bd850783ccb82c2b2c7e84175443606352.omft.near",
        ("near", "USDC") => {
            "nep141:17208628f84f5d6ad33f0da3bbbeb27ffcb398eac501a31bd6ad2011e36133a1"
        }
        ("ethereum", "USDC") => "nep141:eth-0xa0b86991c6218b36c1d19d4a2e9eb0ce3606eb48.omft.near",
        ("solana", "USDC") => "nep141:sol-5ce3bf3a31af18be40ba30f721101b4341690186.omft.near",
        _ => return None,
    })
}
