import { api } from '#lib/api/client.js';

export async function load({ fetch }) {
	return { sources: await api(fetch).sources() };
}
