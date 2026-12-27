export interface MobileWalletLink {
  name: string;
  href: string;
}

// Browser handoffs are separate from pairing. They never receive a pairing
// secret or a private address-transfer fragment.
export function mobileWalletLinks(pageUrl: string, family = "evm"): MobileWalletLink[] {
  const page = new URL(pageUrl);
  if (page.pathname.startsWith("/otc/receive")) return [];
  const url = encodeURIComponent(page.href);
  const trust = (coin: number) => ({ name: "Trust Wallet", href: `https://link.trustwallet.com/open_url?coin_id=${coin}&url=${url}` });
  switch (family) {
    case "evm": return [
      { name: "MetaMask", href: `https://metamask.app.link/dapp/${page.host}${page.pathname}${page.search}${page.hash}` },
      trust(60),
      { name: "Coinbase Wallet", href: `https://go.cb-w.com/dapp?cb_url=${url}` },
    ];
    case "solana": return [
      { name: "Phantom", href: `https://phantom.com/ul/browse/${url}?ref=${encodeURIComponent(page.origin)}` },
      trust(501),
    ];
    case "tron": {
      const params = { url: page.href, action: "open", protocol: "TronLink", version: "1.0" };
      return [{ name: "TronLink", href: `tronlinkoutside://pull.activity?param=${encodeURIComponent(JSON.stringify(params))}` }];
    }
    case "aptos": return [trust(637)];
    case "sui": return [trust(784)];
    case "everscale": return [{ name: "SparX Wallet", href: `https://l.sparxwallet.com/?link=${url}` }];
    default: return [];
  }
}

// Pass the same live proposal to a native app as to the QR scanner. Let the
// operating system resolve installed handlers, without probing other apps.
export function pairingWalletLinks(family: string, uri: string): MobileWalletLink[] {
  if ((family === "evm" || family === "solana") && uri.startsWith("wc:")) {
    const encoded = encodeURIComponent(uri);
    return [
      ...(family === "evm" ? [{ name: "MetaMask", href: `metamask://wc?uri=${encoded}` }] : []),
      { name: "Trust Wallet", href: `trust://wc?uri=${encoded}` },
      { name: "WalletConnect", href: uri },
    ];
  }
  if (family === "ton" && uri.startsWith("tc://")) return [
    { name: "Tonkeeper", href: uri.replace("tc://", "tonkeeper-tc://") },
    { name: "MyTonWallet", href: uri.replace("tc://", "mytonwallet-tc://") },
    { name: "TON Connect", href: uri },
  ];
  if (family === "near" && uri.startsWith("https://my.herewallet.app/request/")) return [{ name: "HERE Wallet", href: uri }];
  return [];
}
