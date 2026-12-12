import { error } from '@sveltejs/kit';
import { api, ApiError } from '#lib/api/client.js';

export async function load({ fetch, params, url }) {
	const client = api(fetch);
	try {
		const [app, sources] = await Promise.all([client.app(Number(params.id)), client.sources()]);
		const selections = await Promise.all(app.profiles.map((p) => client.selection(p.id)));
		const wanted = Number(url.searchParams.get('profile'));
		const profileId = app.profiles.some((p) => p.id === wanted) ? wanted : app.profiles[0]?.id;
		return { app, sources, selections, profileId };
	} catch (e) {
		if (e instanceof ApiError && e.status === 404) error(404, 'App not found');
		throw e;
	}
}
