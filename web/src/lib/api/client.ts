import type { Credentials } from './gen/Credentials.js';
import type { Me } from './gen/Me.js';
import type { SetupStatus } from './gen/SetupStatus.js';

/** Error returned by the SuperMorph API (`{"error": "..."}`). */
export class ApiError extends Error {
	constructor(
		public status: number,
		message: string
	) {
		super(message);
	}
}

type Fetch = typeof fetch;

async function request<T>(fetchFn: Fetch, method: string, path: string, body?: unknown): Promise<T> {
	const headers: Record<string, string> = {};
	if (method !== 'GET') headers['x-supermorph-csrf'] = '1';
	if (body !== undefined) headers['content-type'] = 'application/json';
	const res = await fetchFn(`/api${path}`, {
		method,
		headers,
		credentials: 'same-origin',
		body: body === undefined ? undefined : JSON.stringify(body)
	});
	const data = await res.json().catch(() => null);
	if (!res.ok) throw new ApiError(res.status, data?.error ?? res.statusText);
	return data as T;
}

/** API calls. Pass SvelteKit's `fetch` from `load` functions. */
export const api = (fetchFn: Fetch = fetch) => ({
	setupStatus: () => request<SetupStatus>(fetchFn, 'GET', '/setup/status'),
	setup: (c: Credentials) => request<Me>(fetchFn, 'POST', '/setup', c),
	login: (c: Credentials) => request<Me>(fetchFn, 'POST', '/auth/login', c),
	logout: () => request<{ ok: boolean }>(fetchFn, 'POST', '/auth/logout'),
	me: () => request<Me>(fetchFn, 'GET', '/auth/me')
});
