import { api } from '#lib/api/client.js';

export async function load({ fetch }) {
	return { settings: await api(fetch).settings() };
}
