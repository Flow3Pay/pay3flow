import { businessApi, businessCookie, isWalletSession } from "$lib/server/business";
import type { LayoutServerLoad } from "./$types";

export const load: LayoutServerLoad = async ({ cookies, setHeaders }) => {
  setHeaders({ "Cache-Control": "private, no-store" });
  const session = cookies.get(businessCookie);
  let routeEnv: "test" | "live" | null = null;
  let tidepoolCheckout = false;
  if (isWalletSession(session)) {
    const [response, testnet] = await Promise.all([
      businessApi("/api/b2b/routes", session).catch(() => null),
      businessApi("/api/b2b/testnet", session).catch(() => null),
    ]);
    tidepoolCheckout = testnet?.ok === true;
    if (response?.ok) {
      const status = await response.json().catch(() => null);
      if (status?.env === "test" || status?.env === "live") routeEnv = status.env;
    }
  }
  return { signedIn: Boolean(session), routeEnv, tidepoolCheckout };
};
