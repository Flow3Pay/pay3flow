/**
 * Which `/api/b2b/*` resources the portal proxy forwards, and the query it
 * passes on. Kept free of SvelteKit imports so the allowlist is unit-tested.
 */

const uuid = "[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}";

const resources: { method: string; pattern: RegExp }[] = [
  { method: "GET", pattern: /^project-token-environment$/ },
  { method: "GET", pattern: /^projects$/ },
  { method: "POST", pattern: /^projects$/ },
  { method: "GET", pattern: new RegExp(`^projects/${uuid}/tokens$`, "i") },
  { method: "POST", pattern: new RegExp(`^projects/${uuid}/tokens$`, "i") },
  { method: "DELETE", pattern: new RegExp(`^projects/${uuid}/tokens/${uuid}$`, "i") },
  { method: "POST", pattern: new RegExp(`^projects/${uuid}/tokens/${uuid}/test-checkout$`, "i") },
  { method: "GET", pattern: new RegExp(`^projects/${uuid}/activity$`, "i") },
  { method: "GET", pattern: /^activity$/ },
  { method: "POST", pattern: /^routes\/(preview|checkout)$/ },
];

/** Wallet sign-in resources are reachable before a session exists. */
export const isWalletAction = (method: string, resource: string) =>
  (method === "GET" && resource === "wallet/chains")
  || (method === "POST" && (resource === "wallet/challenge" || resource === "wallet/proof"));

/**
 * The dashboard tells Pay3Flow which page the merchant is signing on. Only this
 * server-side proxy knows that origin: the backend answers on an origin of its
 * own in development, and a merchant must not be asked to sign a message naming
 * a different address than the one in the browser. Returns `null` for a body
 * that is not a JSON object, which the caller refuses.
 */
export function walletChallengeBody(raw: string, origin: string): string | null {
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return null;
  }
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return null;
  return JSON.stringify({ ...(parsed as Record<string, unknown>), origin });
}

export const isPortalResource = (method: string, resource: string) =>
  resources.some(route => route.method === method && route.pattern.test(resource));

/** Only the activity filters travel upstream; everything else is dropped. */
export function portalQuery(search: URLSearchParams) {
  const forwarded = new URLSearchParams();
  for (const name of ["period", "env"]) {
    const value = search.get(name);
    if (value && /^[a-z0-9]{1,8}$/.test(value)) forwarded.set(name, value);
  }
  const query = forwarded.toString();
  return query ? `?${query}` : "";
}
