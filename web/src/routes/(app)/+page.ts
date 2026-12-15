import { api } from '#lib/api/client.js';

/** Bound the history used for dashboard metrics and activity. */
export const _RECENT = 30;

export async function load({ fetch }) {
	const client = api(fetch);
	const [builds, keystore, apps] = await Promise.all([
		client.builds({ limit: _RECENT }),
		client.keystore(),
		client.apps()
	]);
	return { builds, keystore, appCount: apps.length, profileCount: apps.reduce((n, app) => n + app.profiles.length, 0) };
}
