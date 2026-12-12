import type { BundleView } from './gen/BundleView.js';
import type { Credentials } from './gen/Credentials.js';
import type { Me } from './gen/Me.js';
import type { NewSource } from './gen/NewSource.js';
import type { SetupStatus } from './gen/SetupStatus.js';
import type { SourceUpdate } from './gen/SourceUpdate.js';
import type { SourceView } from './gen/SourceView.js';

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
/** Body of endpoints that only confirm success. */
type OkResponse = { ok: boolean };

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
	logout: () => request<OkResponse>(fetchFn, 'POST', '/auth/logout'),
	me: () => request<Me>(fetchFn, 'GET', '/auth/me'),

	sources: () => request<SourceView[]>(fetchFn, 'GET', '/sources'),
	source: (id: number) => request<SourceView>(fetchFn, 'GET', `/sources/${id}`),
	createSource: (s: NewSource) => request<SourceView>(fetchFn, 'POST', '/sources', s),
	updateSource: (id: number, u: SourceUpdate) => request<SourceView>(fetchFn, 'PATCH', `/sources/${id}`, u),
	deleteSource: (id: number) => request<OkResponse>(fetchFn, 'DELETE', `/sources/${id}`),
	refreshSource: (id: number) => request<SourceView>(fetchFn, 'POST', `/sources/${id}/refresh`),
	applySourceUpdate: (id: number) => request<SourceView>(fetchFn, 'POST', `/sources/${id}/apply-update`),
	bundle: (id: number) => request<BundleView>(fetchFn, 'GET', `/sources/${id}/bundle`)
});

/** Message for a caught error. */
export const errorMessage = (e: unknown) => (e instanceof Error ? e.message : String(e));
