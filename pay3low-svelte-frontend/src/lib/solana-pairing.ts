import { Buffer } from "buffer";
import bs58 from "bs58";
import { PublicKey, Transaction } from "@solana/web3.js";
import SignClient from "@walletconnect/sign-client";
import type { WalletPairing } from "./wallet-connector-choice";
import type { ExtraWallet } from "./wallet-multichain";

const chainId = "solana:5eykt4UsFv8P8NJdTREpY1vzqKqZKvdp";
const methods = ["solana_signMessage", "solana_signTransaction"];
let clientPromise: ReturnType<typeof SignClient.init> | undefined;

// The Solana wallet adapter always opens its own modal. Use the underlying
// WalletConnect session API for the Pay3Flow QR, isolated from EVM sessions.
export async function pairSolana(projectId: string, pairing: WalletPairing, disconnected: () => void): Promise<Extract<ExtraWallet, { family: "solana" }>> {
  const { signal } = pairing.controller;
  const client = await (clientPromise ??= SignClient.init({
    projectId,
    customStoragePrefix: "pay3flow-solana",
    metadata: { name: "Pay3Flow", description: "Pay3Flow", url: location.origin, icons: [new URL("/favicon.ico", location.origin).href] },
  }).catch(error => { clientPromise = undefined; throw error; }));
  signal.throwIfAborted();
  const { uri, approval } = await client.connect({
    requiredNamespaces: { solana: { chains: [chainId], methods, events: [] } },
  });
  if (!uri?.startsWith("wc:")) throw new Error("WalletConnect did not return a relay session");
  pairing.show(uri);
  // Always consume approval, even after the picker closes. An outdated
  // approval must only disconnect its own topic, never the replacement.
  const { topic, namespaces } = await approval();
  const disconnect = () => client.disconnect({ topic, reason: { code: 6000, message: "User disconnected" } });
  const namespace = namespaces.solana ?? namespaces[chainId];
  const account = namespace?.accounts.find(value => value.startsWith(chainId + ":"));
  let publicKey: PublicKey;
  try {
    signal.throwIfAborted();
    if (!account || !methods.every(method => namespace.methods.includes(method))) throw new Error("Connect a Solana mainnet wallet");
    publicKey = new PublicKey(account.slice(chainId.length + 1));
  } catch (error) {
    await disconnect().catch(() => {});
    throw error;
  }
  const address = publicKey.toBase58();
  const ended = (event: { topic: string }) => {
    if (event.topic !== topic) return;
    client.off("session_delete", ended);
    client.off("session_expire", ended);
    client.off("session_update", updated);
    disconnected();
  };
  const updated = (event: { topic: string; params: { namespaces: typeof namespaces } }) => {
    const next = event.params.namespaces.solana ?? event.params.namespaces[chainId];
    if (!next?.accounts.includes(account) || !methods.every(method => next.methods.includes(method))) ended(event);
  };
  client.on("session_delete", ended);
  client.on("session_expire", ended);
  client.on("session_update", updated);

  const request = <T>(method: string, params: Record<string, string>) =>
    client.request<T>({ topic, chainId, request: { method, params } });
  return {
    family: "solana", walletConnect: true, address,
    provider: {
      publicKey,
      connect: async () => ({ publicKey }),
      disconnect: async () => { await disconnect(); ended({ topic }); },
      async signMessage(message) {
        const { signature } = await request<{ signature: string }>("solana_signMessage", { pubkey: address, message: bs58.encode(message) });
        return { signature: bs58.decode(signature), publicKey };
      },
      async signTransaction(transaction) {
        const tx = transaction as Transaction;
        const result = await request<{ transaction?: string; signature: string }>("solana_signTransaction", {
          transaction: tx.serialize({ requireAllSignatures: false }).toString("base64"),
        });
        if (result.transaction) {
          const signed = Transaction.from(Buffer.from(result.transaction, "base64"));
          if (!signed.serializeMessage().equals(tx.serializeMessage())) throw new Error("Solana transaction changed during signing");
          return signed;
        }
        tx.addSignature(publicKey, Buffer.from(bs58.decode(result.signature)));
        return tx;
      },
    },
  };
}
