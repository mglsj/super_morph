import type { Purpose as KeyPurpose } from './gen/Purpose.js';
import type { ApkFileView } from './gen/ApkFileView.js';
import type { AppUpdate } from './gen/AppUpdate.js';
import type { AppVersions } from './gen/AppVersions.js';
import type { AppView } from './gen/AppView.js';
import type { Automation } from './gen/Automation.js';
import type { AvailablePackage } from './gen/AvailablePackage.js';
import type { BuildFilter } from './gen/BuildFilter.js';
import type { BuildSettings } from './gen/BuildSettings.js';
import type { BuildView } from './gen/BuildView.js';
import type { BundleView } from './gen/BundleView.js';
import type { CheckReport } from './gen/CheckReport.js';
import type { Credentials } from './gen/Credentials.js';
import type { DesktopStatus } from './gen/DesktopStatus.js';
import type { Download } from './gen/Download.js';
import type { KeystoreSecret } from './gen/KeystoreSecret.js';
import type { KeystoreStatus } from './gen/KeystoreStatus.js';
import type { KeystoreView } from './gen/KeystoreView.js';
import type { Me } from './gen/Me.js';
import type { NewApp } from './gen/NewApp.js';
import type { NewProfile } from './gen/NewProfile.js';
import type { NewSource } from './gen/NewSource.js';
import type { OptionFileView } from './gen/OptionFileView.js';
import type { PlaySignIn } from './gen/PlaySignIn.js';
import type { PlayToken } from './gen/PlayToken.js';
import type { ProfileSelection } from './gen/ProfileSelection.js';
import type { ProfileUpdate } from './gen/ProfileUpdate.js';
import type { ProfileView } from './gen/ProfileView.js';
import type { RepoInfo } from './gen/RepoInfo.js';
import type { RepoSettings } from './gen/RepoSettings.js';
import type { SelectionUpdate } from './gen/SelectionUpdate.js';
import type { SettingsView } from './gen/SettingsView.js';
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

/** Header every non-GET request needs (the server's CSRF guard). */
const CSRF_HEADER = 'x-supermorph-csrf';

/** The error for a failed response with body `data`. */
const failure = (status: number, statusText: string, data: { error?: string } | null) =>
	new ApiError(status, data?.error ?? statusText);
/** Body of endpoints that only confirm success. */
type OkResponse = { ok: boolean };

/** Sends an API request; throws an `ApiError` unless it succeeds. */
async function send(fetchFn: Fetch, method: string, path: string, body?: unknown): Promise<Response> {
	const headers: Record<string, string> = {};
	if (method !== 'GET') headers[CSRF_HEADER] = '1';
	const isForm = body instanceof FormData;
	if (body !== undefined && !isForm) headers['content-type'] = 'application/json';
	const res = await fetchFn(`/api${path}`, {
		method,
		headers,
		credentials: 'same-origin',
		body: body === undefined ? undefined : isForm ? body : JSON.stringify(body)
	});
	if (!res.ok) throw failure(res.status, res.statusText, await res.json().catch(() => null));
	return res;
}

async function request<T>(fetchFn: Fetch, method: string, path: string, body?: unknown): Promise<T> {
	const res = await send(fetchFn, method, path, body);
	return (await res.json().catch(() => null)) as T;
}

export type Notice = {
	id: number; kind: string; title: string; detail: string; href: string; attention: boolean;
	updated_at: number; read_at: number | null; dismissed_at: number | null; resolved_at: number | null;
};
export type Preferences = { retention: number; successes: boolean; updates: boolean; automatic: boolean };
export type Feed = { unread: number; more: boolean; items: Notice[]; preferences: Preferences };
export type AgentSettings = {
	enabled: boolean; scopes: string[]; endpoint: string | null;
	credentials: { id: number; name: string; scopes: string; expires_at: number; last_used: number | null; revoked_at: number | null }[];
	audit: { actor: string; tool: string; target: number | null; result: string; created_at: number }[];
};

/** API calls. Pass SvelteKit's `fetch` from `load` functions. */
export const api = (fetchFn: Fetch = fetch) => ({
	/** `limit` 0 fetches only the unread count and preferences. */
	notifications: (view = 'all', q = '', offset = 0, limit = 30) =>
		request<Feed>(fetchFn, 'GET', '/notifications?' + new URLSearchParams({ view, q, offset: String(offset), limit: String(limit) })),
	changeNotice: (action: string, id?: number) => request<{changed: number}>(fetchFn, 'POST', '/notifications', {action, id}),
	savePreferences: (p: Preferences) => request<Preferences>(fetchFn, 'PUT', '/notifications/preferences', p),
	agents: () => request<AgentSettings>(fetchFn, 'GET', '/agents'),
	enableAgents: (enabled: boolean) => request<{enabled: boolean}>(fetchFn, 'PUT', '/agents', {enabled}),
	createAgent: (name: string, days: number, scopes: string[]) =>
		request<{token: string}>(fetchFn, 'POST', '/agents', {name, days, scopes}),
	revokeAgent: (id: number) => request<OkResponse>(fetchFn, 'DELETE', '/agents/' + id),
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
	updateApp: (id: number, u: AppUpdate) => request<AppView>(fetchFn, 'PATCH', `/apps/${id}`, u),
	clearSigner: (id: number) => request<AppView>(fetchFn, 'DELETE', `/apps/${id}/signer`),
	appVersions: (id: number) => request<AppVersions>(fetchFn, 'GET', `/apps/${id}/versions`),
	checkApp: (id: number) => request<AppVersions>(fetchFn, 'POST', `/apps/${id}/check`),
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
	deleteOptionFile: (id: number) => request<OkResponse>(fetchFn, 'DELETE', `/option-files/${id}`),

	apks: (appId: number) => request<ApkFileView[]>(fetchFn, 'GET', `/apps/${appId}/apks`),
	deleteApk: (id: number) => request<OkResponse>(fetchFn, 'DELETE', `/apks/${id}`),

	builds: (filter: BuildFilter = {}) => request<BuildView[]>(fetchFn, 'GET', `/builds${query(filter)}`),
	build: (id: number) => request<BuildView>(fetchFn, 'GET', `/builds/${id}`),
	buildLog: (id: number) => request<string[]>(fetchFn, 'GET', `/builds/${id}/log`),
	startBuild: (profileId: number, apkFileId?: number) =>
		request<BuildView>(fetchFn, 'POST', `/profiles/${profileId}/build`, { apk_file_id: apkFileId }),
	rebuild: (id: number) => request<BuildView>(fetchFn, 'POST', `/builds/${id}/rebuild`),
	cancelBuild: (id: number) => request<BuildView>(fetchFn, 'POST', `/builds/${id}/cancel`),
	deleteBuild: (id: number) => request<OkResponse>(fetchFn, 'DELETE', `/builds/${id}`),
	keystore: () => request<KeystoreStatus>(fetchFn, 'GET', '/keystore'),
	/** The keystore file (marks it backed up). */
	keystoreFile: (purpose: KeyPurpose) =>
		send(fetchFn, 'GET', `/keystore/${purpose}/file`).then((r) => r.blob()),
	keystoreSecret: (purpose: KeyPurpose) => request<KeystoreSecret>(fetchFn, 'GET', `/keystore/${purpose}/secret`),
	/** Form fields: `file`, `password`, optionally `alias` and `key_password`. */
	uploadKeystore: (purpose: KeyPurpose, form: FormData) =>
		request<KeystoreView>(fetchFn, 'PUT', `/keystore/${purpose}`, form),

	desktop: () => request<DesktopStatus>(fetchFn, 'GET', '/tools/desktop'),
	updateDesktop: () => request<DesktopStatus>(fetchFn, 'POST', '/tools/desktop/update'),
	activateDesktop: (version: string) =>
		request<DesktopStatus>(fetchFn, 'POST', '/tools/desktop/activate', { version }),

	/** Form fields: `file` and `passphrase`. Only before setup. */
	restore: (form: FormData) => request<OkResponse>(fetchFn, 'POST', '/setup/restore', form),
	/** The backup zip, encrypted with `passphrase`. */
	backup: (passphrase: string) => send(fetchFn, 'POST', '/backup', { passphrase }).then((r) => r.blob()),

	settings: () => request<SettingsView>(fetchFn, 'GET', '/settings'),
	setAutomation: (a: Automation) => request<SettingsView>(fetchFn, 'PUT', '/settings/automation', a),
	setBuildSettings: (b: BuildSettings) => request<SettingsView>(fetchFn, 'PUT', '/settings/builds', b),
	setPlay: (p: PlaySignIn) => request<SettingsView>(fetchFn, 'PUT', '/settings/play', p),
	removePlay: () => request<SettingsView>(fetchFn, 'DELETE', '/settings/play'),
	exportPlay: () => request<PlayToken>(fetchFn, 'POST', '/settings/play/token'),
	check: () => request<CheckReport>(fetchFn, 'POST', '/check'),
	setRepoSettings: (r: RepoSettings) => request<RepoSettings>(fetchFn, 'PUT', '/settings/repo', r),

	downloads: () => request<Download[]>(fetchFn, 'GET', '/public/downloads'),
	repo: () => request<RepoInfo>(fetchFn, 'GET', '/public/repo')
});

/** `?a=1&b=2` from the defined values, or `''`. */
function query(params: Record<string, string | number | undefined>): string {
	const q = new URLSearchParams();
	for (const [k, v] of Object.entries(params)) if (v !== undefined) q.set(k, String(v));
	const s = q.toString();
	return s ? `?${s}` : '';
}

/**
 * Uploads an APK with progress (fetch can't report upload progress).
 * `onProgress` gets 0..1.
 */
export function uploadApk(appId: number, file: File, onProgress: (p: number) => void): Promise<ApkFileView> {
	return new Promise((resolve, reject) => {
		const xhr = new XMLHttpRequest();
		xhr.open('POST', `/api/apps/${appId}/apks`);
		xhr.setRequestHeader(CSRF_HEADER, '1');
		xhr.upload.onprogress = (e) => e.lengthComputable && onProgress(e.loaded / e.total);
		xhr.onload = () => {
			let data: { error?: string } | null = null;
			try {
				data = JSON.parse(xhr.responseText);
			} catch {
				/* not JSON */
			}
			if (xhr.status >= 200 && xhr.status < 300) resolve(data as ApkFileView);
			else reject(failure(xhr.status, xhr.statusText, data));
		};
		xhr.onerror = () => reject(new ApiError(0, 'the upload failed; check the connection'));
		const form = new FormData();
		form.append('file', file);
		xhr.send(form);
	});
}

/** What a signing key signs: patched APKs, or the F-Droid repo index. */
export type { KeyPurpose };

/** Saves `blob` as a download named `name`. */
export function saveFile(blob: Blob, name: string) {
	const url = URL.createObjectURL(blob);
	const a = document.createElement('a');
	a.href = url;
	a.download = name;
	a.click();
	setTimeout(() => URL.revokeObjectURL(url), 1000);
}

/** Message for a caught error. */
export const errorMessage = (e: unknown) => (e instanceof Error ? e.message : String(e));
