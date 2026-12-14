import { redirect } from '@sveltejs/kit';
import { api, ApiError } from '#lib/api/client.js';

export async function load({ fetch, url }) {
	const client = api(fetch);
	if ((await client.setupStatus()).needs_setup) redirect(307, '/setup');
	try {
		return { me: await client.me() };
	} catch (e: unknown) {
		if (e instanceof ApiError && e.status === 401) {
			// Visitors land on the public downloads; a deep link (an admin's bookmark) asks to sign in.
			if (url.pathname === '/') redirect(307, '/downloads');
			redirect(307, `/login?next=${encodeURIComponent(url.pathname + url.search)}`);
		}
		throw e;
	}
}
