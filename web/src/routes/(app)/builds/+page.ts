import { api } from '#lib/api/client.js';

export const _PAGE = 30;

export async function load({ fetch, url }) {
	const client = api(fetch);
	const appId = Number(url.searchParams.get('app')) || undefined;
	const [builds, apps] = await Promise.all([client.builds({ app_id: appId, limit: _PAGE }), client.apps()]);
	return { builds, appId, app: apps.find((a) => a.id === appId) ?? null };
}
