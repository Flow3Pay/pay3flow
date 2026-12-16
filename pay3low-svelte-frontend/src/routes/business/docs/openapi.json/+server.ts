import { error, json } from "@sveltejs/kit";
import { loadBusinessReference } from "$lib/server/business-reference";
import type { RequestHandler } from "./$types";

export const GET: RequestHandler = async () => {
  const reference = await loadBusinessReference();
  if (!reference) error(503, "The Pay3Flow B2B API reference is temporarily unavailable");
  return json(reference, {
    headers: {
      "Cache-Control": "no-store",
      "Content-Disposition": 'attachment; filename="pay3flow-b2b-openapi.json"',
    },
  });
};
