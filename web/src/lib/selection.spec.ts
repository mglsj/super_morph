import { describe, expect, it } from 'vitest';
import type { PatchInfo } from './api/gen/PatchInfo.js';
import type { PatchOption } from './api/gen/PatchOption.js';
import type { PatchState } from './api/gen/PatchState.js';
import type { ProfileSelection } from './api/gen/ProfileSelection.js';
import {
	draftFrom,
	editorFor,
	isDirty,
	isSkipped,
	matchesFilter,
	missingRequired,
	parseList,
	parseNumber,
	patchKey,
	referencesFile,
	selectionStats,
	toUpdate
} from './selection.js';

const opt = (o: Partial<PatchOption>): PatchOption => ({
	key: 'k',
	title: null,
	description: null,
	required: false,
	type: 'String',
	default: null,
	values: null,
	kind: null,
	min: null,
	max: null,
	step: null,
	allowedExtensions: null,
	recommendedSize: null,
	...o
});

const info = (name: string, def: boolean, options: PatchOption[] = []): PatchInfo => ({
	name,
	description: null,
	default: def,
	category: null,
	compatiblePackages: null,
	dependencies: [],
	options
});

const state = (p: PatchInfo, selected: boolean, isNew = false): PatchState => ({
	info: p,
	selected,
	is_new: isNew,
	options: p.options.map((o) => ({ key: o.key, value: o.default, changed: false, warning: null }))
});

function selection(patches: PatchState[]): ProfileSelection {
	return {
		app: {
			id: 1,
			package_name: 'a.b',
			name: 'App',
			icon_color: null,
			apk_source: 'upload',
			signer_sha256: null,
			checked_at: null,
			check_error: null,
			has_icon: false
		},
		profile: {
			id: 1,
			app_id: 1,
			name: 'Default',
			enabled: true,
			version_mode: 'recommended',
			pinned_version: null,
			allow_experimental: false,
			allow_force: false,
			abis: ['arm64-v8a'],
			source_ids: [1, 2],
			publish: true
		},
		target_version: null,
		recommended_version: null,
		versions: [],
		sources: [
			{ source_id: 1, source_name: 'Morphe', bundle_version: 'v1', bundle_sha256: 'hash', resolved: { patches, removed: [] } },
			{ source_id: 2, source_name: 'Not downloaded', bundle_version: null, bundle_sha256: null, resolved: { patches: [], removed: [] } }
		],
		files: []
	};
}

describe('draft', () => {
	const a = info('A', true, [opt({ key: 'theme', default: 'dark' })]);
	const b = info('B', false);
	const sel = selection([state(a, true), state(b, false)]);

	it('starts from the resolved selection and skips sources without a bundle', () => {
		const d = draftFrom(sel);
		expect(Object.keys(d)).toEqual(['1']);
		expect([...d[1].selected]).toEqual(['A']);
		expect(d[1].options).toEqual({ A: { theme: 'dark' }, B: {} });
		expect(isDirty(d, sel)).toBe(false);
	});

	it('tracks edits', () => {
		const d = draftFrom(sel);
		d[1].selected.add('B');
		expect(isDirty(d, sel)).toBe(true);
		d[1].selected.delete('B');
		d[1].options.A.theme = 'light';
		expect(isDirty(d, sel)).toBe(true);
		expect(toUpdate(d)).toEqual({
			sources: [{ source_id: 1, bundle_version: 'v1', bundle_sha256: 'hash', selected: ['A'], options: { A: { theme: 'light' }, B: {} } }]
		});
	});

	it('finds selected patches missing a required value', () => {
		const req = info('Req', true, [opt({ key: 'name', required: true, type: 'String?' })]);
		const sel = selection([state(req, true)]);
		const d = draftFrom(sel);
		expect([...missingRequired(sel, d)]).toEqual([patchKey(1, 'Req')]);
		d[1].options.Req.name = 'x';
		expect(missingRequired(sel, d).size).toBe(0);
		d[1].options.Req.name = null;
		d[1].selected.delete('Req');
		expect(missingRequired(sel, d).size).toBe(0);
	});

	it('skips patches made for other versions unless forced', () => {
		const forV1 = info('V1 only', true);
		forV1.compatiblePackages = [
			{
				packageName: 'a.b',
				name: null,
				description: null,
				apkFileType: null,
				appIconColor: null,
				formFactor: null,
				signatures: null,
				targets: [{ version: '1.0', versionCodes: null, isExperimental: false, minSdk: null, description: null }]
			}
		];
		const sel = selection([state(forV1, true)]);
		const p = sel.sources[0].resolved.patches[0];
		expect(isSkipped(p, sel)).toBe(false); // no target version: anything goes
		sel.target_version = '1.0';
		expect(isSkipped(p, sel)).toBe(false);
		sel.target_version = '2.0';
		expect(isSkipped(p, sel)).toBe(true);
		const target = forV1.compatiblePackages[0].targets![0];
		target.version = null;
		expect(isSkipped(p, sel)).toBe(false);
		target.isExperimental = true;
		expect(isSkipped(p, sel)).toBe(true);
		sel.profile.allow_experimental = true;
		expect(isSkipped(p, sel)).toBe(false);
		sel.profile.allow_experimental = false;
		sel.profile.allow_force = true;
		expect(isSkipped(p, sel)).toBe(false);
		expect(isSkipped(sel.sources[0].resolved.patches[0], { ...sel, target_version: '2.0' })).toBe(false);
	});

	it('counts patches, using the draft when given', () => {
		const sel = selection([state(a, true), state(b, false, true)]);
		sel.sources[0].resolved.removed = ['Gone'];
		sel.sources[0].resolved.patches[0].options[0].changed = true;
		expect(selectionStats(sel)).toEqual({
			selected: 1,
			total: 2,
			changedOptions: 1,
			warnings: 1,
			isNew: 1,
			missingBundles: ['Not downloaded']
		});
		const d = draftFrom(sel);
		d[1].selected.add('B');
		expect(selectionStats(sel, d).selected).toBe(2);
	});

	it('filters', () => {
		const n = info('N', true);
		const d = draftFrom(selection([state(a, true), state(b, false), state(n, true, true)]));
		const all = [state(a, true), state(b, false), state(n, true, true)];
		expect(all.filter((p) => matchesFilter(p, d[1], 'selected')).map((p) => p.info.name)).toEqual(['A', 'N']);
		expect(all.filter((p) => matchesFilter(p, d[1], 'new')).map((p) => p.info.name)).toEqual(['N']);
		expect(all.filter((p) => matchesFilter(p, d[1], 'changed'))).toEqual([]);
		d[1].selected.add('B');
		d[1].options.A.theme = 'light';
		expect(all.filter((p) => matchesFilter(p, d[1], 'changed')).map((p) => p.info.name)).toEqual(['A', 'B']);
	});
});

describe('editors', () => {
	it('picks an editor from the kind, then the type', () => {
		expect(editorFor(opt({ type: 'Boolean' }))).toBe('switch');
		expect(editorFor(opt({ type: 'String?' }))).toBe('text');
		expect(editorFor(opt({ type: 'Int' }))).toBe('number');
		expect(editorFor(opt({ type: 'List<String>' }))).toBe('list');
		expect(editorFor(opt({ type: 'String', kind: 'Color' }))).toBe('color');
		expect(editorFor(opt({ type: 'Int', kind: 'IntSlider' }))).toBe('slider');
		expect(editorFor(opt({ type: 'List<Int>', kind: 'IntRange' }))).toBe('range');
		expect(editorFor(opt({ type: 'String?', kind: 'Image' }))).toBe('file');
		expect(editorFor(opt({ type: 'List<String>', kind: 'Files' }))).toBe('files');
		expect(editorFor(opt({ type: 'Map<String, Int>' }))).toBe('json');
	});

	it('parses numbers for the type', () => {
		expect(parseNumber('5', 'Int')).toBe(5);
		expect(parseNumber('5.5', 'Int')).toBeNull();
		expect(parseNumber('5.5', 'Float?')).toBe(5.5);
		expect(parseNumber('', 'Int')).toBeNull();
		expect(parseNumber('abc', 'Double')).toBeNull();
	});

	it('finds file markers in single and list values', () => {
		expect(referencesFile('sm-file:1', 'sm-file:1')).toBe(true);
		expect(referencesFile(['sm-file:2', 'sm-file:1'], 'sm-file:1')).toBe(true);
		expect(referencesFile('sm-file:10', 'sm-file:1')).toBe(false);
		expect(referencesFile(null, 'sm-file:1')).toBe(false);
	});

	it('parses lists one item per line', () => {
		expect(parseList('a\n\n b \n', 'List<String>')).toEqual({ value: ['a', 'b'] });
		expect(parseList('1\n2', 'List<Int>')).toEqual({ value: [1, 2] });
		expect(parseList('1\nx', 'List<Int>')).toEqual({ error: 'line 2: expected a whole number' });
		expect(parseList('true\nno', 'List<Boolean>')).toEqual({ error: 'line 2: expected true or false' });
	});
});
