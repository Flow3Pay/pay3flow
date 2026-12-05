import { test } from "node:test";
import assert from "node:assert/strict";
import { offerTotal, offerEver, saleRate, marketUsdtPerEver, walletNetworkBalance } from "../src/lib/otc/offer-amount.ts";
import { sameWalletAddress } from "../src/lib/wallet-amount.ts";

/** Mirror of the OTC ticket hint: convert one filled leg without writing the other. */
function conversionHints(everAmount: string, usdtAmount: string, rate: string) {
  return {
    usdtApprox: rate ? offerTotal(everAmount, rate)?.amount || "" : "",
    everApprox: rate ? offerEver(usdtAmount, rate)?.amount || "" : "",
  };
}

/** Mirror of the funded stablecoin gate: EVM rows for the selected network, chain reads otherwise. */
function fundedStablecoinBalance(args: {
  network: string;
  networkLabel: string;
  receivingAddress: string;
  verifiedEthereum: string;
  balances: Array<{ symbol: string; network: string; state: string; amount: string | null }>;
  symbol: string;
  payerBalance?: string;
}) {
  if (!EVM_NETWORKS.has(args.network)) return args.payerBalance || "";
  if (!args.verifiedEthereum || !sameWalletAddress("evm", args.receivingAddress.trim(), args.verifiedEthereum)) return "";
  return walletNetworkBalance(args.balances, args.symbol, args.networkLabel);
}

const EVM_NETWORKS = new Set([
  "ethereum", "gnosis", "arbitrum-one", "base", "polygon-pos", "avalanche-c",
  "bnb-smart-chain", "optimism", "linea", "plasma", "ink", "sei",
]);

test("changing one amount only updates the opposite conversion hint", () => {
  const rate = marketUsdtPerEver(0.000837, 1.0054)!;
  const afterEver = conversionHints("1200", "", rate);
  assert.equal(afterEver.usdtApprox, "0.999005");
  assert.equal(afterEver.everApprox, "");

  const afterUsdt = conversionHints("1200", "5", rate);
  assert.equal(afterUsdt.usdtApprox, "0.999005");
  assert.equal(afterUsdt.everApprox, offerEver("5", rate)?.amount);
  // The entered legs stay whatever the trader typed; the rate never rewrites them.
  assert.equal(saleRate("1200", "5"), "0.004166666666");
});

test("empty counterpart fields keep amounts independent of the market rate", () => {
  const rate = "0.001";
  assert.equal(offerTotal("100", rate)?.amount, "0.1");
  assert.equal(offerEver("0.1", rate)?.amount, "100");
  // A filled EVER amount with an empty USDT amount only produces a hint.
  assert.deepEqual(conversionHints("100", "", rate), { usdtApprox: "0.1", everApprox: "" });
  assert.deepEqual(conversionHints("", "0.1", rate), { usdtApprox: "", everApprox: "100" });
});

test("a buy offer reads the stablecoin balance of the selected network", () => {
  const balances = [
    { symbol: "USDT", network: "Ethereum", state: "ok", amount: "900" },
    { symbol: "USDT", network: "BNB Smart Chain", state: "ok", amount: "5" },
    { symbol: "EVER", network: "Everscale", state: "ok", amount: "1000" },
  ];
  const eth = `0x${"a".repeat(40)}`;
  assert.equal(
    fundedStablecoinBalance({
      network: "bnb-smart-chain",
      networkLabel: "BNB Smart Chain",
      receivingAddress: eth,
      verifiedEthereum: eth,
      balances,
      symbol: "USDT",
    }),
    "5",
    "the selected EVM network is judged on its own row",
  );
  assert.equal(
    fundedStablecoinBalance({
      network: "ethereum",
      networkLabel: "Ethereum",
      receivingAddress: eth,
      verifiedEthereum: eth,
      balances,
      symbol: "USDT",
    }),
    "900",
  );
  assert.equal(
    fundedStablecoinBalance({
      network: "ethereum",
      networkLabel: "Ethereum",
      receivingAddress: `0x${"b".repeat(40)}`,
      verifiedEthereum: eth,
      balances,
      symbol: "USDT",
    }),
    "",
    "a hand-typed paying address is not judged against the verified wallet",
  );
  assert.equal(
    fundedStablecoinBalance({
      network: "solana",
      networkLabel: "Solana",
      receivingAddress: "T9yD14Nj9j7xAB4dbGeiX9h8unkKHxuWwb",
      verifiedEthereum: eth,
      balances,
      symbol: "USDT",
    }),
    "",
    "a non-EVM payer uses the balance read from its own address",
  );
  assert.equal(
    fundedStablecoinBalance({
      network: "solana",
      networkLabel: "Solana",
      receivingAddress: "T9yD14Nj9j7xAB4dbGeiX9h8unkKHxuWwb",
      verifiedEthereum: eth,
      balances,
      symbol: "USDT",
      payerBalance: "2",
    }),
    "2",
  );
});
