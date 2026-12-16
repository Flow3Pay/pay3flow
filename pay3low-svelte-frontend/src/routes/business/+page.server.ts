import { redirect } from "@sveltejs/kit";
import type { PageServerLoad } from "./$types";

/** The workspace home of §5.1 is not built yet; keys and usage live here. */
export const load: PageServerLoad = () => redirect(307, "/business/projects");
