import { json } from "@sveltejs/kit";
import { businessApi, businessCookie, projectsPath } from "$lib/server/business";
import type { RequestHandler } from "./$types";

const uuid = "[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}";
const collection = new RegExp(`^${uuid}/tokens$`, "i");
const member = new RegExp(`^${uuid}/tokens/${uuid}$`, "i");
const privateHeaders = { "Cache-Control": "private, no-store" };

function refused(status: number, message: string) {
  return json({ error: message }, { status, headers: privateHeaders });
}

const handle: RequestHandler = async ({ request, url, params, cookies }) => {
  const path = params.resource;
  const method = request.method;
  if (method === "DELETE" ? !member.test(path) : path && !collection.test(path)) {
    return refused(404, "Project or token not found.");
  }
  if (method !== "GET") {
    const fetchSite = request.headers.get("Sec-Fetch-Site");
    if (fetchSite ? fetchSite !== "same-origin" : request.headers.get("Origin") !== url.origin) {
      return refused(403, "Open the Pay3Flow dashboard to make changes.");
    }
  }
  const session = cookies.get(businessCookie);
  if (!session) return refused(401, "Sign in to Pay3Flow again.");

  const options: RequestInit = { method };
  if (method === "POST") {
    if (!request.headers.get("Content-Type")?.startsWith("application/json")) {
      return refused(415, "Send a JSON request.");
    }
    const body = await request.text();
    if (new TextEncoder().encode(body).length > 4096) return refused(413, "Request is too large.");
    options.headers = { "Content-Type": "application/json" };
    options.body = body;
  }
  const response = await businessApi(path ? `${projectsPath}/${path}` : projectsPath, session, options);
  if (response.status === 401) {
    cookies.delete(businessCookie, { path: "/business" });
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
