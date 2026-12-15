import type { PatchOption } from './api/gen/PatchOption.js';
import type { PatchState } from './api/gen/PatchState.js';
import type { ProfileSelection } from './api/gen/ProfileSelection.js';
import type { SelectionUpdate } from './api/gen/SelectionUpdate.js';
import { targetsFor } from './patches.js';

/** Unsaved edits to one source's selection. */
export type SourceDraft = {
	/** The bundle the edits were made against; the server refuses a save against an older one. */
	bundleVersion: string;
	bundleSha256: string | null;
	selected: Set<string>;
	/** Patch name -> option key -> value. Holds every option, changed or not. */
	options: Record<string, Record<string, unknown>>;
};

/** Unsaved edits, by source id. */
export type Draft = Record<number, SourceDraft>;

/** Starts a draft from what the server resolved. */
export function draftFrom(sel: ProfileSelection): Draft {
	const draft: Draft = {};
	for (const s of sel.sources) {
		if (s.bundle_version === null) continue;
		const options: SourceDraft['options'] = {};
		for (const p of s.resolved.patches) {
			options[p.info.name] = Object.fromEntries(p.options.map((o) => [o.key, o.value]));
		}
		draft[s.source_id] = {
			bundleVersion: s.bundle_version,
			bundleSha256: s.bundle_sha256,
			selected: new Set(s.resolved.patches.filter((p) => p.selected).map((p) => p.info.name)),
			options
		};
	}
	return draft;
}

/**
 * The request body. Every option is sent; the server stores only those that
 * differ from the default.
 */
export function toUpdate(draft: Draft): SelectionUpdate {
	return {
		sources: Object.entries(draft).map(([id, d]) => ({
			source_id: Number(id),
			bundle_version: d.bundleVersion,
			bundle_sha256: d.bundleSha256 ?? undefined,
			selected: [...d.selected].sort(),
			options: d.options
		}))
	};
}

export const sameValue = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

/** Whether the draft differs from what the server returned. */
export function isDirty(draft: Draft, sel: ProfileSelection): boolean {
	return !sameValue(normalise(draft), normalise(draftFrom(sel)));
}

function normalise(draft: Draft) {
	return Object.entries(draft).map(([id, d]) => [id, [...d.selected].sort(), d.options]);
}

/**
 * Whether builds skip the patch: it lists versions of the app and the
 * target isn't one of them, and the profile doesn't force it.
 */
export function isSkipped(p: PatchState, sel: ProfileSelection): boolean {
	if (sel.target_version === null || sel.profile.allow_force) return false;
	const targets = targetsFor(p.info, sel.app.package_name);
	if (targets === null) return false;
	const target = targets.find((t) => t.version === null || t.version === sel.target_version);
	return !target || (target.isExperimental && !sel.profile.allow_experimental);
}

/** Key for a patch that is unique across sources. */
export const patchKey = (sourceId: number, name: string) => `${sourceId}:${name}`;

/** Patches (as {@link patchKey}s) that builds would apply but that have a required option without a value. */
export function missingRequired(sel: ProfileSelection, draft: Draft): Set<string> {
	const out = new Set<string>();
	for (const s of sel.sources) {
		const d = draft[s.source_id];
		if (!d) continue;
		for (const p of s.resolved.patches) {
			const values = d.options[p.info.name] ?? {};
			if (
				d.selected.has(p.info.name) &&
				!isSkipped(p, sel) &&
				p.info.options.some((o) => o.required && isEmpty(values[o.key]))
			)
				out.add(patchKey(s.source_id, p.info.name));
		}
	}
	return out;
}

/** Whether an option value is, or contains, the given file marker. */
export const referencesFile = (v: unknown, marker: string) =>
	v === marker || (Array.isArray(v) && v.includes(marker));

export const isEmpty = (v: unknown) => v === null || v === undefined || (typeof v === 'string' && !v.trim());

/** Patch counts for a selection, using the draft's choices when given. */
export function selectionStats(sel: ProfileSelection, draft?: Draft) {
	let selected = 0;
	let total = 0;
	let changedOptions = 0;
	let warnings = 0;
	let isNew = 0;
	for (const s of sel.sources) {
		warnings += s.resolved.removed.length;
		for (const p of s.resolved.patches) {
			const on = draft ? (draft[s.source_id]?.selected.has(p.info.name) ?? false) : p.selected;
			total++;
			if (on) selected++;
			if (on) changedOptions += p.options.filter((o) => o.changed).length;
			if (p.is_new) isNew++;
			warnings += p.options.filter((o) => o.warning).length;
		}
	}
	const missingBundles = sel.sources.filter((s) => s.bundle_version === null).map((s) => s.source_name);
	return { selected, total, changedOptions, warnings, isNew, missingBundles };
}

/** How an option is edited. */
export type Editor =
	| 'switch'
	| 'text'
	| 'number'
	| 'list'
	| 'color'
	| 'slider'
	| 'range'
	| 'file'
	| 'files'
	| 'json';

export function editorFor(o: PatchOption): Editor {
	switch (o.kind) {
		case 'Other':
		case null:
			break;
		case 'Color':
			return 'color';
		case 'IntSlider':
		case 'FloatSlider':
			return 'slider';
		case 'IntRange':
		case 'FloatRange':
			return 'range';
		case 'Files':
			return 'files';
		case 'FilePath':
		case 'Image':
		case 'Folder':
			return 'file';
	}
	const t = baseType(o.type);
	if (t === 'Boolean') return 'switch';
	if (t === 'String') return 'text';
	if (isNumberType(t)) return 'number';
	if (/^(List|Set)<.*>$/.test(t)) return 'list';
	return 'json';
}

/** Type without nullability, e.g. `Int` for `Int?`. */
export const baseType = (t: string) => t.trim().replace(/\?$/, '');
/** Morphe option values are `T?`: null means "not set", allowed unless required. */
export const isNullable = (o: PatchOption) => !o.required;
const isNumberType = (t: string) => ['Int', 'Long', 'Float', 'Double'].includes(t);
export const isIntegerType = (t: string) => t === 'Int' || t === 'Long';

/** Element type of a `List<T>`. */
export const listItemType = (t: string) => baseType(baseType(t).replace(/^(List|Set)<(.*)>$/, '$2'));

/** Parses a number typed into an input; `null` when it isn't valid for the type. */
export function parseNumber(text: string, type: string): number | null {
	const t = text.trim();
	if (t === '') return null;
	const n = Number(t);
	if (!Number.isFinite(n)) return null;
	if (isIntegerType(baseType(type)) && !Number.isInteger(n)) return null;
	return n;
}

/**
 * Parses list editor text, one item per line. Returns the list, or an error
 * message for the first bad line.
 */
export function parseList(text: string, type: string): { value: unknown[] } | { error: string } {
	const item = listItemType(type);
	const lines = text
		.split('\n')
		.map((l) => l.trim())
		.filter((l) => l !== '');
	const out: unknown[] = [];
	for (const [i, line] of lines.entries()) {
		if (isNumberType(item)) {
			const n = parseNumber(line, item);
			if (n === null) return { error: `line ${i + 1}: expected ${isIntegerType(item) ? 'a whole number' : 'a number'}` };
			out.push(n);
		} else if (item === 'Boolean') {
			if (line !== 'true' && line !== 'false') return { error: `line ${i + 1}: expected true or false` };
			out.push(line === 'true');
		} else {
			out.push(line);
		}
	}
	return { value: out };
}

/** Text for the list editor. */
export const listText = (v: unknown) => (Array.isArray(v) ? v.map((x) => String(x)).join('\n') : '');

/** Patch filters for the selector. */
export type SelectorFilter = 'all' | 'selected' | 'changed' | 'new';

export function matchesFilter(p: PatchState, d: SourceDraft, filter: SelectorFilter): boolean {
	switch (filter) {
		case 'all':
			return true;
		case 'selected':
			return d.selected.has(p.info.name);
		case 'new':
			return p.is_new;
		case 'changed':
			return (
				d.selected.has(p.info.name) !== p.info.default ||
				p.info.options.some((o) => !sameValue(d.options[p.info.name]?.[o.key], o.default))
			);
	}
}
