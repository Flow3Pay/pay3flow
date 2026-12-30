import { error } from "@sveltejs/kit";
import type { PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ parent }) => {
  const { routeEnv } = await parent();
  if (!routeEnv) error(404, "Payment routing is unavailable for this account.");
  return { routeEnv };
};
