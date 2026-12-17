import { redirect } from "@sveltejs/kit";
import { businessApi, businessCookie, businessCookiePath, isWalletSession, walletSessionPath } from "$lib/server/business";
import type { Actions } from "./$types";

export const actions: Actions = {
  signOut: async ({ cookies }) => {
    const token = cookies.get(businessCookie);
    cookies.delete(businessCookie, { path: businessCookiePath });
    if (isWalletSession(token)) {
      await businessApi(walletSessionPath, token, { method: "DELETE" }).catch(() => undefined);
    }
    redirect(303, "/business/projects");
  },
};
