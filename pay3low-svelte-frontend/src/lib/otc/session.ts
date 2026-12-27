import { get } from "svelte/store";
import { sameWalletAddress } from "$lib/wallet-amount";
import { restoreLoginWallets, wallets } from "$lib/wallet-session";
import { request, type Session } from "./service";

export const OTC_SESSION_KEY = "pay3flow.otc.session.v1";

export function readOtcSession(): Session | null {
  if (typeof window === "undefined") return null;
  try {
    const parsed = JSON.parse(sessionStorage.getItem(OTC_SESSION_KEY) || "null");
    if (typeof parsed?.token !== "string" || !parsed.token || !Array.isArray(parsed.wallets)) return null;
    if ([...parsed.wallets, ...(parsed.signing_wallet ? [parsed.signing_wallet] : [])]
        .some(wallet => typeof wallet?.address !== "string" || typeof wallet.chain !== "string")) return null;
    return parsed;
  } catch {
    return null;
  }
}

// Guest QR orders and desk/relay sessions have no signing provider. For wallet
// logins either verified login address can keep the same account connected.
export function hasSessionWallet(session: Session): boolean {
  if (!session.signing_wallet) return true;
  const connected = get(wallets);
  return [session.signing_wallet, ...session.wallets].some(({chain, address}) => {
    const family = chain === "ethereum" ? "evm" : chain === "everscale" ? "everscale" : null;
    const current = family && connected[family];
    return !!current && sameWalletAddress(family, current.address, address);
  });
}

export function revokeSession(token: string) {
  void request("/session/revoke", token, {}).catch(() => console.warn("OTC session revocation failed"));
}

// The header stays mounted when navigating away from OTC. A provider can
// disconnect or change accounts there too, even with the wallet picker closed.
export function watchSessionWallets() {
  let stopped = false;
  let unsubscribe: (() => void) | undefined;
  void restoreLoginWallets().then(() => {
    if (stopped) return;
    unsubscribe = wallets.subscribe(() => {
      const saved = readOtcSession();
      if (!saved || hasSessionWallet(saved)) return;
      sessionStorage.removeItem(OTC_SESSION_KEY);
      sessionStorage.removeItem("pay3flow.otc.selected");
      window.dispatchEvent(new CustomEvent("pay3flow:otc-session", { detail: null }));
      revokeSession(saved.token);
    });
  });
  return () => { stopped = true; unsubscribe?.(); };
}
