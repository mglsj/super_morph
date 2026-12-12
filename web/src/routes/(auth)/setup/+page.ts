import { redirect } from '@sveltejs/kit';
import { api } from '#lib/api/client.js';

export async function load({ fetch }) {
	if (!(await api(fetch).setupStatus()).needs_setup) redirect(307, '/login');
}
