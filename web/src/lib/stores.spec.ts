import { describe, expect, it } from 'vitest';
import { apkMirrorUrl, communityPatchesUrl } from './stores.js';

describe('apkMirrorUrl', () => {
	it('searches for the package and version', () => {
		expect(apkMirrorUrl('com.google.android.youtube', '20.14.43')).toBe(
			'https://www.apkmirror.com/?post_type=app_release&searchtype=apk&s=com.google.android.youtube+20.14.43'
		);
	});

	it('searches for the package alone without a version', () => {
		expect(apkMirrorUrl('com.google.android.youtube', '')).toBe(
			'https://www.apkmirror.com/?post_type=app_release&searchtype=apk&s=com.google.android.youtube'
		);
	});
});

describe('communityPatchesUrl', () => {
	it('opens the site, or a search on it', () => {
		expect(communityPatchesUrl()).toBe('https://morphe-patches.software');
		expect(communityPatchesUrl('  ')).toBe('https://morphe-patches.software');
		expect(communityPatchesUrl('com.reddit.frontpage')).toBe('https://morphe-patches.software/?search=com.reddit.frontpage');
		expect(communityPatchesUrl('Google Photos')).toBe('https://morphe-patches.software/?search=Google+Photos');
	});
});
