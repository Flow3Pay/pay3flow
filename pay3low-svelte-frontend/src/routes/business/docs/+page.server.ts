import { loadBusinessReference } from "$lib/server/business-reference";
import type { PageServerLoad } from "./$types";

export const load: PageServerLoad = async () => ({ reference: await loadBusinessReference() });
