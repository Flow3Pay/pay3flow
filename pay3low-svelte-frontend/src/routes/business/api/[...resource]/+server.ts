import { json } from "@sveltejs/kit";
import { isPortalResource, isWalletAction, portalQuery, walletChallengeBody } from "$lib/business/portal-routes";
import { businessApi, businessCookie, businessCookiePath, businessPath, isWalletSession, setBusinessSession, walletSessionPath } from "$lib/server/business";
import type { RequestHandler } from "./$types";

const privateHeaders = { "Cache-Control": "private, no-store" };

function refused(status: number, message: string) {
  return json({ error: message }, { status, headers: privateHeaders });
}

const handle: RequestHandler = async ({ request, url, params, cookies }) => {
  const path = params.resource;
  const method = request.method;
  const walletAction = isWalletAction(method, path);
  if (!walletAction && !isPortalResource(method, path)) {
    return refused(404, "Project or token not found.");
  }
  if (method !== "GET") {
    const fetchSite = request.headers.get("Sec-Fetch-Site");
    if (fetchSite ? fetchSite !== "same-origin" : request.headers.get("Origin") !== url.origin) {
      return refused(403, "Open the Pay3Flow dashboard to make changes.");
    }
  }
  const session = cookies.get(businessCookie);
  if (!walletAction && !session) return refused(401, "Sign in to Pay3Flow again.");

  const options: RequestInit = { method };
  if (method === "POST") {
    if (!request.headers.get("Content-Type")?.startsWith("application/json")) {
      return refused(415, "Send a JSON request.");
    }
    const body = await request.text();
    if (new TextEncoder().encode(body).length > 4096) return refused(413, "Request is too large.");
    options.headers = { "Content-Type": "application/json" };
    options.body = body;
    if (path === "routes/checkout" || path.endsWith("/test-checkout")) {
      const key = request.headers.get("Idempotency-Key");
      if (!key || !/^[a-zA-Z0-9._-]{1,128}$/.test(key)) return refused(400, "A valid Idempotency-Key is required.");
      options.headers["Idempotency-Key"] = key;
      options.signal = AbortSignal.timeout(20000);
    }
    if (path === "wallet/challenge") {
      const signedFor = walletChallengeBody(body, url.origin);
      if (!signedFor) return refused(400, "Send a JSON request.");
      options.body = signedFor;
    }
  }
  if (walletAction) {
    const response = await businessApi(`${walletSessionPath}/${path.slice("wallet/".length)}`, undefined, options);
    // The launch gate hides the whole B2B surface, so a 404 here is the
    // instance, not the request.
    if (response.status === 404) return refused(404, "B2B is unavailable on this instance.");
    if (path === "wallet/proof" && response.ok) {
      const { token } = await response.json().catch(() => ({}));
      if (!isWalletSession(token)) return refused(502, "Pay3Flow could not start a wallet session.");
      setBusinessSession(cookies, url, token);
      return json({ signedIn: true }, { headers: privateHeaders });
    }
    return new Response(response.body, {
      status: response.status,
      headers: { ...privateHeaders, "Content-Type": response.headers.get("Content-Type") ?? "application/json" },
    });
  }
  // Only the activity routes read a query string: period and environment.
  const query = method === "GET" ? portalQuery(url.searchParams) : "";
  const response = await businessApi(`${businessPath}/${path}${query}`, session, options);
  if (response.status === 401) {
    cookies.delete(businessCookie, { path: businessCookiePath });
    return refused(401, "Your session expired. Reload the page to sign in again.");
  }
  const headers = new Headers(privateHeaders);
  const type = response.headers.get("Content-Type");
  if (type) headers.set("Content-Type", type);
  return new Response(response.body, { status: response.status, headers });
};

export const GET = handle;
export const POST = handle;
export const DELETE = handle;
