import { error } from '@sveltejs/kit';
import { api, ApiError } from '#lib/api/client.js';

/** How many recent builds the page shows. */
export const _RECENT = 10;

export async function load({ fetch, params, url }) {
	const client = api(fetch);
	try {
		const id = Number(params.id);
		const [app, sources, apks, builds, versions] = await Promise.all([
			client.app(id),
			client.sources(),
			client.apks(id),
			client.builds({ app_id: id, limit: _RECENT }),
			client.appVersions(id)
		]);
		const selections = await Promise.all(app.profiles.map((p) => client.selection(p.id)));
		const wanted = Number(url.searchParams.get('profile'));
		const profileId = app.profiles.some((p) => p.id === wanted) ? wanted : app.profiles[0]?.id;
		return { app, sources, selections, profileId, apks, builds, versions };
	} catch (e) {
		if (e instanceof ApiError && e.status === 404) error(404, 'App not found');
		throw e;
	}
}
