import type { ApkOrigin } from './api/gen/ApkOrigin.js';
import type { Store } from './api/gen/Store.js';

export const STORE_LABELS: Record<Store, string> = {
	play: 'Google Play',
	apkpure: 'APKPure'
};

export const ORIGIN_LABELS: Record<ApkOrigin, string> = {
	upload: 'uploaded',
	...STORE_LABELS
};
