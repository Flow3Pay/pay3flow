import { redirect } from '@sveltejs/kit';
import type { PageServerLoad } from './$types';

// Temporary pause. Keep the page and its data loader intact for reactivation.
export const load: PageServerLoad = () => redirect(307, '/');
