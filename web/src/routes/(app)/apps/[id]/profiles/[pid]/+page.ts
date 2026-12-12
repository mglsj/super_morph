import { error } from '@sveltejs/kit';
import { api, ApiError } from '#lib/api/client.js';

export async function load({ fetch, params }) {
	try {
		const selection = await api(fetch).selection(Number(params.pid));
		if (selection.app.id !== Number(params.id)) error(404, 'Profile not found');
		return { selection };
	} catch (e) {
		if (e instanceof ApiError && e.status === 404) error(404, 'Profile not found');
		throw e;
	}
}
