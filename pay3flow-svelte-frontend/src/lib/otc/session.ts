import { get } from "svelte/store";
import { sameWalletAddress } from "$lib/wallet-amount";
import { walletFamily } from "$lib/wallet-execution";
import { restoreLoginWallets, wallets } from "$lib/wallet-session";
import { request, type Session } from "./service";

export const OTC_SESSION_KEY = "pay3flow.otc.session.v1";

export function readOtcSession(): Session | null {
  if (typeof window === "undefined") return null;
  try {
    const parsed = JSON.parse(sessionStorage.getItem(OTC_SESSION_KEY) || "null");
    if (typeof parsed?.token !== "string" || !parsed.token || !Array.isArray(parsed.wallets)) return null;
    if (parsed.login_wallets !== undefined && !Array.isArray(parsed.login_wallets)) return null;
    if ([...parsed.wallets, ...(parsed.login_wallets ?? []), ...(parsed.signing_wallet ? [parsed.signing_wallet] : [])]
        .some(wallet => typeof wallet?.address !== "string" || typeof wallet.chain !== "string")) return null;
    return parsed;
  } catch {
    return null;
  }
}

function loginWallets(session: Session) {
  const linked = session.login_wallets ?? session.wallets;
  return session.signing_wallet ? [session.signing_wallet, ...linked] : linked;
}

export function sessionFamilies(session: Session) {
  const families = loginWallets(session).map(({chain}) => walletFamily(chain));
  return new Set(families.filter(family => family !== null));
}

// Guest QR orders and desk/relay sessions have no signing provider.
export function hasSessionWallet(session: Session): boolean {
  if (!session.signing_wallet) return true;
  const connected = get(wallets);
  return loginWallets(session).some(({chain, address}) => {
    const family = walletFamily(chain);
    if (!family) return false;
    const current = connected[family];
    return !!current && sameWalletAddress(family, current.address, address);
  });
}

export async function restoreSessionWallets(session: Session | null) {
  if (!session?.signing_wallet) return;
  await restoreLoginWallets(loginWallets(session).map(wallet => wallet.chain), () => hasSessionWallet(session));
}

export function revokeSession(token: string) {
  void request("/session/revoke", token, {}).catch(() => console.warn("OTC session revocation failed"));
}

// The header stays mounted when navigating away from OTC. A provider can
// disconnect or change accounts there too, even with the wallet picker closed.
export function watchSessionWallets() {
  let stopped = false;
  let unsubscribe: (() => void) | undefined;
  void restoreSessionWallets(readOtcSession()).then(() => {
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
