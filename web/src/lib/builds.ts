import type { BuildStatus } from './api/gen/BuildStatus.js';
import type { BuildView } from './api/gen/BuildView.js';

export const isActive = (s: BuildStatus) => s === 'queued' || s === 'running';

export const statusLabel: Record<BuildStatus, string> = {
	queued: 'Queued',
	running: 'Running',
	succeeded: 'Succeeded',
	failed: 'Failed',
	cancelled: 'Cancelled'
};

/** `1m 05s`, `42s`. */
export function formatDuration(seconds: number): string {
	const s = Math.max(0, Math.round(seconds));
	if (s < 60) return `${s}s`;
	const m = Math.floor(s / 60);
	if (m < 60) return `${m}m ${String(s % 60).padStart(2, '0')}s`;
	return `${Math.floor(m / 60)}h ${String(m % 60).padStart(2, '0')}m`;
}

/** How long the build ran, or has been running. */
export function buildDuration(b: BuildView, now = Date.now()): number | null {
	if (b.started_at === null) return null;
	return (b.finished_at ?? now / 1000) - b.started_at;
}

/**
 * Admin download path of a succeeded build. Only the latest build of each
 * enabled profile is public (`/dl/…`, from the downloads list).
 */
export const downloadUrl = (b: BuildView) => (b.artifact_name ? `/api/builds/${b.id}/apk` : null);

/** File types the server accepts as an original APK. */
export const APK_EXTENSIONS = ['.apk', '.apkm', '.xapk', '.apks'];
