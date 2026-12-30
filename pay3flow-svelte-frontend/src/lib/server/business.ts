import { dev } from "$app/environment";
import { env } from "$env/dynamic/private";
import { error, type Cookies } from "@sveltejs/kit";

export const businessCookie = "pay3flow_business_session";
export const businessPath = "/api/b2b";
export const walletSessionPath = "/api/b2b/session";
export const businessCookiePath = "/business";
export const isWalletSession = (token: unknown): token is string =>
  typeof token === "string" && /^b2b_wallet_[0-9a-f]{64}$/.test(token);

export function setBusinessSession(cookies: Cookies, url: URL, token: string) {
  cookies.set(businessCookie, token, {
    path: businessCookiePath,
    httpOnly: true,
    secure: url.protocol === "https:",
    sameSite: "strict",
    maxAge: 3600,
  });
}

export async function businessApi(path: string, session?: string, options: RequestInit = {}) {
  const base = env.B2B_API_URL ?? env.SHARE_API_URL ?? (dev ? "http://127.0.0.1:8080" : "http://pay3flow-backend:8080");
  const headers = new Headers(options.headers);
  if (session) headers.set("Authorization", `Bearer ${session}`);
  headers.set("Accept", "application/json");
  try {
    return await fetch(new URL(path, base), {
      ...options, headers, redirect: "error", signal: options.signal ?? AbortSignal.timeout(8000),
    });
  } catch {
    error(503, "The Pay3Flow B2B service is temporarily unavailable");
  }
}
