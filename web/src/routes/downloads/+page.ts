import { api } from '#lib/api/client.js';

export async function load({ fetch }) {
	const client = api(fetch);
	const [downloads, repo, signedIn] = await Promise.all([
		client.downloads(),
		// The page still works when the repo can't be made (e.g. no Java).
		client.repo().catch(() => null),
		// Only picks the header link: Dashboard or Admin sign in.
		client.me().then(
			() => true,
			() => false
		)
	]);
	return { downloads, repo, signedIn };
}
