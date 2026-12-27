import assert from "node:assert/strict";
import test from "node:test";
import { mobileWalletLinks, pairingWalletLinks } from "../src/lib/mobile-wallet-links.ts";

test("mobile wallet links preserve the current route and query", () => {
  const links = mobileWalletLinks("https://pay3flow.example/swap/ETH/USDC?amount=2#review");
  assert.deepEqual(links.map(link => link.name), ["MetaMask", "Trust Wallet", "Coinbase Wallet"]);
  assert.equal(links[0].href, "https://metamask.app.link/dapp/pay3flow.example/swap/ETH/USDC?amount=2#review");
  assert.equal(new URL(links[1].href).searchParams.get("url"), "https://pay3flow.example/swap/ETH/USDC?amount=2#review");
  assert.equal(new URL(links[2].href).searchParams.get("cb_url"), "https://pay3flow.example/swap/ETH/USDC?amount=2#review");
});

test("mobile links open the selected network's app without exporting payout tokens", () => {
  const page = "https://pay3flow.example/#/otc?market=EVER-USDT&side=sell";
  const links = (family: string) => mobileWalletLinks(page, family);
  assert.equal(links("solana")[0].href, "https://phantom.com/ul/browse/" + encodeURIComponent(page) + "?ref=https%3A%2F%2Fpay3flow.example");
  assert.equal(new URL(links("sui")[0].href).searchParams.get("coin_id"), "784");
  assert.equal(new URL(links("aptos")[0].href).searchParams.get("coin_id"), "637");
  assert.equal(new URL(links("everscale")[0].href).searchParams.get("link"), page);
  assert.equal(JSON.parse(new URL(links("tron")[0].href).searchParams.get("param")!).url, page);
  assert.deepEqual(mobileWalletLinks("https://pay3flow.example/otc/receive#secret"), []);
  assert.deepEqual(links("near"), []);
});

test("a native app receives the QR's actual session URI, scoped to the network", () => {
  const wc = "wc:topic@2?relay-protocol=irn&symKey=secret&methods=a%2Cb";
  for (const family of ["evm", "solana"]) {
    const links = pairingWalletLinks(family, wc);
    assert.equal(links.at(-1)?.href, wc);
    for (const link of links.slice(0, -1)) assert.equal(new URL(link.href).searchParams.get("uri"), wc);
  }
  const ton = "tc://?v=2&id=abc&r=%7B%7D";
  assert.equal(pairingWalletLinks("ton", ton)[0].href, "tonkeeper-tc://?v=2&id=abc&r=%7B%7D");
  assert.deepEqual(pairingWalletLinks("ton", wc), []);
  assert.deepEqual(pairingWalletLinks("near", "https://example.com"), []);
  assert.deepEqual(pairingWalletLinks("evm", "javascript:void(0)"), []);
});
