import { api } from '#lib/api/client.js';

export async function load({ fetch }) {
	return { apps: await api(fetch).apps() };
}
