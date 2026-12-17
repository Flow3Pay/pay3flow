// Deterministic stand-in for the Pay3Flow B2B portal API, so the merchant
// dashboard can be exercised with data. Mirrors /api/b2b/projects, its token
// routes and /api/b2b/activity; it authorizes any bearer.
import { createServer } from "node:http";

const PROJECT = "11111111-1111-4111-8111-111111111111";
const sessions = "/api/b2b/session";
const routePilot = `Bearer b2b_wallet_${"c".repeat(64)}`;
const comparedRoutes = new Set();
/** The dashboard refuses a challenge minted for another origin. */
const origin = process.env.PREVIEW_ORIGIN ?? "http://127.0.0.1:3000";

const apiReference = {
  openapi: "3.0.3",
  info: { title: "Pay3Flow fixture API", version: "0.1.0" },
  paths: {
    "/api/v1/payments": { post: {
      summary: "Create a hosted checkout", tags: ["B2B"],
      security: [{ b2bTestToken: [] }],
      requestBody: { content: { "application/json": { schema: { $ref: "#/components/schemas/CheckoutRequest" } } } },
      responses: { "200": { description: "Hosted checkout", content: { "application/json": { schema: { $ref: "#/components/schemas/Checkout" } } } } },
    } },
    "/api/v1/transfers/{id}": { get: {
      summary: "Get a transfer", tags: ["B2B"],
      parameters: [{ name: "id", in: "path", required: true, schema: { type: "string" } }],
      responses: { "200": { description: "Transfer status" } },
    } },
    "/health": { get: { summary: "Service health", tags: ["System"], responses: { "200": { description: "Healthy" } } } },
  },
  components: {
    schemas: {
      CheckoutRequest: { type: "object", properties: { input: { $ref: "#/components/schemas/Asset" } }, required: ["input"], example: { input: { amount: "12.5" } } },
      Asset: { type: "object", properties: { amount: { type: "string" } } },
      Checkout: { type: "object", properties: { url: { type: "string" } }, example: { url: "https://example.test/pay/demo" } },
      SystemInternal: { type: "object" },
    },
    securitySchemes: { b2bTestToken: { type: "http", scheme: "bearer", description: "A project test token." } },
  },
};

async function body(request) {
  let raw = "";
  for await (const chunk of request) raw += chunk;
  try {
    return JSON.parse(raw || "{}");
  } catch {
    return {};
  }
}

const projects = [{ id: PROJECT, name: "Storefront" }];
const hour = 3_600_000;
const day = 24 * hour;

const tokens = [
  {
    id: "22222222-2222-4222-8222-222222222222",
    name: "Checkout",
    prefix: "sk_test_a1b2c3d4",
    env: "test",
    status: "active",
    scopes: ["orders:write", "orders:read"],
    daily_request_limit: 5000,
    requests_today: 4200,
    last_used_at: "2026-12-10T07:30:00Z",
    created_at: "2026-11-01T10:00:00Z",
    revoked_at: null,
  },
  {
    id: "33333333-3333-4333-8333-333333333333",
    name: "Status reader",
    prefix: "sk_test_e5f6a7b8",
    env: "test",
    status: "active",
    scopes: ["orders:read"],
    daily_request_limit: 0,
    requests_today: 180,
    last_used_at: "2026-12-10T06:10:00Z",
    created_at: "2026-11-02T10:00:00Z",
    revoked_at: null,
  },
];

/** 7 day buckets of 100·n requests, or 24 hour buckets of 10. */
function series(period, now) {
  const hourly = period === "24h";
  const step = hourly ? hour : day;
  const count = hourly ? 24 : 7;
  const current = Math.floor(now / step) * step;
  return Array.from({ length: count }, (_, index) => {
    const start = current - (count - 1 - index) * step;
    const requests = hourly ? 10 : 100 * (index + 1);
    const errors_4xx = hourly ? 1 : 10;
    const errors_5xx = hourly ? 0 : 2;
    return {
      bucket_start: new Date(start).toISOString(),
      requests,
      ok: requests - errors_4xx - errors_5xx,
      errors_4xx,
      errors_5xx,
      latency_avg_ms: 120,
      latency_p50_ms: 90,
      latency_p95_ms: 480,
      partial: start === current,
    };
  });
}

function activity(period, projectId) {
  const now = Date.now();
  const points = series(period, now);
  const sum = key => points.reduce((total, point) => total + point[key], 0);
  return {
    period,
    bucket: period === "24h" ? "hour" : "day",
    timezone: "UTC",
    env: null,
    project_id: projectId ?? null,
    from: points[0].bucket_start,
    to: new Date(Date.parse(points.at(-1).bucket_start) + (period === "24h" ? hour : day)).toISOString(),
    generated_at: new Date(now).toISOString(),
    latest_bucket: new Date(Math.floor(now / hour) * hour).toISOString(),
    percentiles_pending: false,
    totals: {
      requests: sum("requests"),
      ok: sum("ok"),
      errors_4xx: sum("errors_4xx"),
      errors_5xx: sum("errors_5xx"),
      latency_avg_ms: 120,
      latency_p95_ms: 480,
    },
    series: points,
    keys: tokens.map(token => ({
      id: token.id,
      name: token.name,
      prefix: token.prefix,
      env: token.env,
      status: token.status,
      scopes: token.scopes,
      project_id: PROJECT,
      project_name: projects[0].name,
      daily_request_limit: token.daily_request_limit,
      requests_today: token.requests_today,
      requests: token.name === "Checkout" ? sum("requests") : 0,
      errors: token.name === "Checkout" ? sum("errors_4xx") + sum("errors_5xx") : 0,
      last_used_at: token.last_used_at,
    })),
  };
}

const server = createServer(async (request, response) => {
  const url = new URL(request.url, "http://127.0.0.1");
  if (url.pathname === "/health") {
    response.end("ok");
    return;
  }
  response.setHeader("content-type", "application/json");
  response.setHeader("cache-control", "private, no-store");
  if (request.method === "GET" && url.pathname === "/openapi.json") {
    response.end(JSON.stringify(apiReference));
    return;
  }

  // Wallet sign-in happens before a session exists, so it carries no bearer.
  // The real backend verifies the signature; the fixture accepts a test proof.
  if (request.method === "GET" && url.pathname === `${sessions}/chains`) {
    response.end(JSON.stringify(["ethereum", "tron", "solana", "sui", "aptos", "ton"]));
    return;
  }
  if (request.method === "POST" && url.pathname === `${sessions}/challenge`) {
    const { address, chain = "ethereum", origin: requested } = await body(request);
    const valid = chain === "tron" ? /^T[1-9A-HJ-NP-Za-km-z]{33}$/ : /^0x[0-9a-fA-F]{40}$/;
    if (typeof address !== "string" || !valid.test(address)) {
      response.writeHead(400);
      response.end(JSON.stringify({ error: "Send the wallet address to sign with" }));
      return;
    }
    const id = "55555555-5555-4555-8555-555555555555";
    // Like the backend, sign for the loopback dashboard's own origin, whichever
    // port serves it; anything else keeps this fixture's configured origin.
    const signInOrigin = typeof requested === "string"
      && /^http:\/\/(?:127\.0\.0\.1|localhost|\[::1\]):\d+$/.test(requested) ? requested : origin;
    response.end(JSON.stringify({
      id,
      chain,
      origin: signInOrigin,
      message: `Pay3Flow B2B preview sign-in\nOrigin: ${signInOrigin}\nChain: ${chain}\nAddress: ${address}\nNonce: ${id}`,
      expires_at: new Date(Date.now() + 5 * 60_000).toISOString(),
    }));
    return;
  }
  if (request.method === "POST" && url.pathname === `${sessions}/proof`) {
    const { signature } = await body(request);
    if (typeof signature !== "string" || !/^0x[0-9a-fA-F]+$/.test(signature)) {
      response.writeHead(400);
      response.end(JSON.stringify({ error: "That signature could not be read" }));
      return;
    }
    response.end(JSON.stringify({ token: `b2b_wallet_${"7".repeat(64)}` }));
    return;
  }
  if (request.method === "DELETE" && url.pathname === sessions) {
    response.writeHead(204);
    response.end();
    return;
  }

  if (!request.headers.authorization) {
    response.writeHead(401);
    response.end(JSON.stringify({ error: "A merchant session is required" }));
    return;
  }
  if (request.headers.authorization === routePilot && url.pathname === "/api/b2b/routes") {
    response.end(JSON.stringify({ env: "test" }));
    return;
  }
  if (request.headers.authorization === routePilot && url.pathname === "/api/b2b/testnet") {
    response.end(JSON.stringify({ available: true }));
    return;
  }
  if (request.method === "POST" && request.headers.authorization === routePilot
      && url.pathname === `/api/b2b/projects/${PROJECT}/tokens/22222222-2222-4222-8222-222222222222/test-checkout`) {
    const checkout = await body(request);
    if (!request.headers["idempotency-key"] || checkout.source !== "ethereum" || checkout.amount !== "2") {
      response.statusCode = 400;
      response.end(JSON.stringify({ error: "Unexpected checkout request" }));
      return;
    }
    response.end(JSON.stringify({
      url: `${origin}/pay/${"d".repeat(64)}`,
      quote: { input_amount: "2.02", output_amount: "2", expires_at: new Date(Date.now() + 60000).toISOString() },
    }));
    return;
  }
  if (request.headers.authorization === routePilot && request.method === "POST") {
    if (url.pathname === "/api/b2b/routes/preview") {
      const { recipient } = await body(request);
      if (!comparedRoutes.has(recipient)) {
        comparedRoutes.add(recipient);
        response.writeHead(202);
        response.end(JSON.stringify({ pending: true, routes: [] }));
        return;
      }
      response.end(JSON.stringify({ pending: false, routes: [
        { providers: ["relay"], input_amount: "151.01", output_amount: "150", intermediate_asset: null, can_checkout: true, missing_costs: [] },
        { providers: ["near-intents", "relay"], input_amount: "152.22", output_amount: "150", intermediate_asset: "USDC@base", can_checkout: false, missing_costs: [] },
      ] }));
      return;
    }
    if (url.pathname === "/api/b2b/routes/checkout") {
      const quote = await body(request);
      if (!request.headers["idempotency-key"] || quote.output?.asset !== "GRAM" || quote.input?.network !== "tron") {
        response.writeHead(400);
        response.end(JSON.stringify({ error: "Missing checkout inputs" }));
        return;
      }
      response.end(JSON.stringify({
        url: `https://pay3flow.test/pay/${"a".repeat(64)}`,
        quote: { input_amount: "151.25", output_amount: "150", provider: "relay" },
      }));
      return;
    }
  }
  const activityMatch = url.pathname.match(/^\/api\/b2b\/(?:projects\/([^/]+)\/)?activity$/);
  if (request.method === "GET" && activityMatch) {
    const period = url.searchParams.get("period") ?? "7d";
    if (!["24h", "7d", "30d", "90d", "all"].includes(period)) {
      response.writeHead(400);
      response.end(JSON.stringify({ error: "period must be 24h, 7d, 30d, 90d or all" }));
      return;
    }
    response.end(JSON.stringify(activity(period, activityMatch[1])));
    return;
  }
  if (request.method === "GET" && url.pathname === "/api/b2b/projects") {
    response.end(JSON.stringify(projects));
    return;
  }
  if (request.method === "GET" && url.pathname === "/api/b2b/project-token-environment") {
    response.end(JSON.stringify({ env: "test", can_issue: true }));
    return;
  }
  if (request.method === "GET" && url.pathname === `/api/b2b/projects/${PROJECT}/tokens`) {
    response.end(JSON.stringify(tokens));
    return;
  }
  if (request.method === "POST" && url.pathname === `/api/b2b/projects/${PROJECT}/tokens`) {
    let raw = "";
    for await (const chunk of request) raw += chunk;
    const body = JSON.parse(raw || "{}");
    const token = {
      ...tokens[0],
      id: "44444444-4444-4444-8444-444444444444",
      name: body.name,
      prefix: "sk_test_c9d0e1f2",
      scopes: body.scopes,
      daily_request_limit: body.daily_request_limit ?? 0,
      requests_today: 0,
      last_used_at: null,
    };
    tokens.unshift(token);
    response.writeHead(201);
    response.end(JSON.stringify({ token, secret: "sk_test_c9d0e1f2fixture0000000000000000" }));
    return;
  }
  if (request.method === "DELETE" && url.pathname.startsWith(`/api/b2b/projects/${PROJECT}/tokens/`)) {
    const id = url.pathname.split("/").at(-1);
    const token = tokens.find(entry => entry.id === id);
    if (token) {
      token.status = "revoked";
      token.revoked_at = new Date().toISOString();
    }
    response.writeHead(204);
    response.end();
    return;
  }
  response.writeHead(404);
  response.end(JSON.stringify({ error: "Project or token not found" }));
});

server.listen(Number(process.env.PLAYWRIGHT_B2B_PORT ?? 8092), "127.0.0.1", () =>
  console.log("B2B portal fixture ready"));
process.on("SIGTERM", () => server.close());
