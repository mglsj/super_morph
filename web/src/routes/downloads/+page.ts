import { api } from '#lib/api/client.js';

export async function load({ fetch }) {
	return { downloads: await api(fetch).downloads() };
}
