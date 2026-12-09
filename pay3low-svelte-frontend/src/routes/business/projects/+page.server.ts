import { fail, redirect } from "@sveltejs/kit";
import { businessApi, businessCookie, projectsPath } from "$lib/server/business";
import type { Actions, PageServerLoad } from "./$types";

const cookiePath = "/business";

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

    cookies.set(businessCookie, token.trim(), {
      path: cookiePath, httpOnly: true, secure: url.protocol === "https:", sameSite: "strict", maxAge: 3600,
    });
    redirect(303, "/business/projects");
  },
  signOut: ({ cookies }) => {
    cookies.delete(businessCookie, { path: cookiePath });
    redirect(303, "/business/projects");
  },
};
