import { api } from '#lib/api/client.js';

export async function load({ fetch }) {
	const client = api(fetch);
	const [downloads, repo] = await Promise.all([
		client.downloads(),
		// The page still works when the repo can't be made (e.g. no Java).
		client.repo().catch(() => null)
	]);
	return { downloads, repo };
}
