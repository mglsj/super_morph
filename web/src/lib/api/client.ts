import type { AppView } from './gen/AppView.js';
import type { AvailablePackage } from './gen/AvailablePackage.js';
import type { BundleView } from './gen/BundleView.js';
import type { Credentials } from './gen/Credentials.js';
import type { Me } from './gen/Me.js';
import type { NewApp } from './gen/NewApp.js';
import type { NewProfile } from './gen/NewProfile.js';
import type { NewSource } from './gen/NewSource.js';
import type { OptionFileView } from './gen/OptionFileView.js';
import type { ProfileSelection } from './gen/ProfileSelection.js';
import type { ProfileUpdate } from './gen/ProfileUpdate.js';
import type { ProfileView } from './gen/ProfileView.js';
import type { SelectionUpdate } from './gen/SelectionUpdate.js';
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
	const isForm = body instanceof FormData;
	if (body !== undefined && !isForm) headers['content-type'] = 'application/json';
	const res = await fetchFn(`/api${path}`, {
		method,
		headers,
		credentials: 'same-origin',
		body: body === undefined ? undefined : isForm ? body : JSON.stringify(body)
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
	bundle: (id: number) => request<BundleView>(fetchFn, 'GET', `/sources/${id}/bundle`),

	apps: () => request<AppView[]>(fetchFn, 'GET', '/apps'),
	availableApps: () => request<AvailablePackage[]>(fetchFn, 'GET', '/apps/available'),
	app: (id: number) => request<AppView>(fetchFn, 'GET', `/apps/${id}`),
	createApp: (a: NewApp) => request<AppView>(fetchFn, 'POST', '/apps', a),
	renameApp: (id: number, name: string) => request<AppView>(fetchFn, 'PATCH', `/apps/${id}`, { name }),
	deleteApp: (id: number) => request<OkResponse>(fetchFn, 'DELETE', `/apps/${id}`),

	createProfile: (appId: number, p: NewProfile) =>
		request<ProfileView>(fetchFn, 'POST', `/apps/${appId}/profiles`, p),
	updateProfile: (id: number, u: ProfileUpdate) => request<ProfileView>(fetchFn, 'PATCH', `/profiles/${id}`, u),
	deleteProfile: (id: number) => request<OkResponse>(fetchFn, 'DELETE', `/profiles/${id}`),
	selection: (id: number) => request<ProfileSelection>(fetchFn, 'GET', `/profiles/${id}/selection`),
	saveSelection: (id: number, s: SelectionUpdate) =>
		request<ProfileSelection>(fetchFn, 'PUT', `/profiles/${id}/selection`, s),
	resetSelection: (id: number, sourceId?: number) =>
		request<ProfileSelection>(fetchFn, 'POST', `/profiles/${id}/selection/reset`, { source_id: sourceId }),
	uploadOptionFile: (profileId: number, file: File) => {
		const form = new FormData();
		form.append('file', file);
		return request<OptionFileView>(fetchFn, 'POST', `/profiles/${profileId}/option-files`, form);
	},
	deleteOptionFile: (id: number) => request<OkResponse>(fetchFn, 'DELETE', `/option-files/${id}`)
});

/** Message for a caught error. */
export const errorMessage = (e: unknown) => (e instanceof Error ? e.message : String(e));
