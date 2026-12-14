import { api } from '#lib/api/client.js';

export async function load({ fetch }) {
	const client = api(fetch);
	const [settings, keystore] = await Promise.all([client.settings(), client.keystore()]);
	return { settings, keystore };
}
