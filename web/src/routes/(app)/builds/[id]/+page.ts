import { error } from '@sveltejs/kit';
import { api, ApiError } from '#lib/api/client.js';

export async function load({ fetch, params }) {
	const client = api(fetch);
	try {
		const id = Number(params.id);
		const [build, log] = await Promise.all([client.build(id), client.buildLog(id)]);
		return { build, log };
	} catch (e) {
		if (e instanceof ApiError && e.status === 404) error(404, 'Build not found');
		throw e;
	}
}
