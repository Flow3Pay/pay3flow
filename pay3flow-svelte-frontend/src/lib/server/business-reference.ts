import { b2bReference } from "$lib/business/api-reference";
import { businessApi } from "./business";

export async function loadBusinessReference() {
  try {
    const response = await businessApi("/openapi.json");
    return response.ok ? b2bReference(await response.json()) : null;
  } catch {
    return null;
  }
}
