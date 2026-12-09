import { fail, redirect } from "@sveltejs/kit";
import { businessApi, businessCookie, businessCookiePath, isWalletSession, projectsPath, setBusinessSession, walletSessionPath } from "$lib/server/business";
import type { Actions, PageServerLoad } from "./$types";

export const load: PageServerLoad = ({ cookies, setHeaders }) => {
  setHeaders({ "Cache-Control": "private, no-store" });
  return { signedIn: Boolean(cookies.get(businessCookie)) };
};

export const actions: Actions = {
  signIn: async ({ request, cookies, url }) => {
    const token = (await request.formData()).get("session");
    if (typeof token !== "string" || token.length > 2048 || !/^[\w-]+\.[\w-]+\.[\w-]+$/.test(token.trim())) {
      return fail(400, { message: "Enter your Pay3Flow session token." });
    }
    const response = await businessApi(projectsPath, token.trim());
    if (response.status === 401) return fail(401, { message: "That session is invalid or has expired." });
    if (response.status === 404) return fail(404, { message: "B2B is unavailable on this instance." });
    if (!response.ok) return fail(503, { message: "The B2B service is temporarily unavailable." });

    setBusinessSession(cookies, url, token.trim());
    redirect(303, "/business/projects");
  },
  signOut: async ({ cookies }) => {
    const token = cookies.get(businessCookie);
    cookies.delete(businessCookie, { path: businessCookiePath });
    if (isWalletSession(token)) {
      await businessApi(walletSessionPath, token, { method: "DELETE" }).catch(() => undefined);
    }
    redirect(303, "/business/projects");
  },
};
