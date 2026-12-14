import { describe, expect, it } from 'vitest';
import { matchesQuery, sections, sharedTargets, showValue, targetsFor, targetsKey } from './patches.js';
import type { PatchInfo } from './api/gen/PatchInfo.js';

function patch(name: string, pkgs: string[] | null, extra: Partial<PatchInfo> = {}): PatchInfo {
	return {
		name,
		description: `${name} description`,
		default: true,
		category: null,
		compatiblePackages:
			pkgs?.map((p) => ({
				packageName: p,
				name: p.toUpperCase(),
				description: null,
				apkFileType: null,
				appIconColor: null,
				formFactor: null,
				signatures: null,
				targets: [{ version: '1.0', versionCodes: null, isExperimental: false, minSdk: null, description: null }]
			})) ?? null,
		dependencies: [],
		options: [],
		...extra
	};
}

const patches = [patch('Hide ads', ['yt']), patch('Dark theme', ['music']), patch('Spoof installer', null)];
const names = (s: ReturnType<typeof sections>) => s.map((x) => [x.title, x.patches.map((p) => p.name)]);

describe('sections', () => {
	it('shows app patches then universal ones for all', () => {
		expect(names(sections(patches, { kind: 'all' }, ''))).toEqual([
			[null, ['Hide ads', 'Dark theme']],
			['Universal patches', ['Spoof installer']]
		]);
	});

	it('narrows to one app and keeps universal patches', () => {
		expect(names(sections(patches, { kind: 'package', name: 'yt' }, ''))).toEqual([
			[null, ['Hide ads']],
			['Universal patches', ['Spoof installer']]
		]);
	});

	it('shows only universal patches', () => {
		expect(names(sections(patches, { kind: 'universal' }, ''))).toEqual([['Universal patches', ['Spoof installer']]]);
	});

	it('groups by category when the bundle has them', () => {
		const ps = [patch('A', ['yt'], { category: 'Layout' }), patch('B', ['yt']), patch('C', ['yt'], { category: 'Ads' })];
		expect(names(sections(ps, { kind: 'all' }, ''))).toEqual([
			['Other', ['B']],
			['Ads', ['C']],
			['Layout', ['A']]
		]);
	});

	it('searches name and description and drops empty sections', () => {
		expect(names(sections(patches, { kind: 'all' }, 'THEME'))).toEqual([[null, ['Dark theme']]]);
		expect(sections(patches, { kind: 'all' }, 'nothing matches')).toEqual([]);
	});
});

describe('helpers', () => {
	it('matches queries case-insensitively, blank matches all', () => {
		expect(matchesQuery(patches[0], '')).toBe(true);
		expect(matchesQuery(patches[0], 'ADS')).toBe(true);
		expect(matchesQuery(patches[0], 'description')).toBe(true);
		expect(matchesQuery(patches[0], 'music')).toBe(false);
	});

	it('finds targets for a package', () => {
		expect(targetsFor(patches[0], 'yt')?.[0].version).toBe('1.0');
		expect(targetsFor(patches[0], 'music')).toBeNull();
	});

	it('formats option values', () => {
		expect(showValue(null)).toBe('none');
		expect(showValue('')).toBe('""');
		expect(showValue('abc')).toBe('abc');
		expect(showValue(true)).toBe('true');
		expect(showValue(['a', 'b'])).toBe('["a","b"]');
	});
});

describe('sharedTargets', () => {
	const withVersions = (name: string, versions: string[]) => {
		const p = patch(name, ['yt']);
		p.compatiblePackages![0].targets = versions.map((version) => ({
			version, versionCodes: null, isExperimental: false, minSdk: null, description: null
		}));
		return p;
	};

	it('finds the list most app patches share, ignoring universal ones', () => {
		const ps = [withVersions('A', ['2', '1']), withVersions('B', ['2', '1']), withVersions('C', ['1']), patch('U', null)];
		expect(targetsKey(sharedTargets(ps, 'yt') ?? null)).toBe('2,1');
	});

	it('gives nothing when no list is shared by most', () => {
		expect(sharedTargets([withVersions('A', ['2']), withVersions('B', ['1'])], 'yt')).toBeUndefined();
		expect(sharedTargets([withVersions('A', ['2'])], 'yt')).toBeUndefined();
	});
});
