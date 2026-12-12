import { api } from '#lib/api/client.js';

/** How many recent builds the dashboard shows. */
export const _RECENT = 8;

export async function load({ fetch }) {
	const client = api(fetch);
	const [builds, keystore, apps] = await Promise.all([
		client.builds({ limit: _RECENT }),
		client.keystore(),
		client.apps()
	]);
	return { builds, keystore, appCount: apps.length };
}
