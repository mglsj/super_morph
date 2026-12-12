import { error } from '@sveltejs/kit';
import { api, ApiError } from '#lib/api/client.js';

export async function load({ fetch, params }) {
	try {
		return { bundle: await api(fetch).bundle(Number(params.id)) };
	} catch (e: unknown) {
		if (e instanceof ApiError && e.status === 404) error(404, 'This source has no downloaded bundle yet.');
		throw e;
	}
}
