import type { PatchInfo } from './api/gen/PatchInfo.js';
import type { AppTarget } from './api/gen/AppTarget.js';

/** Filter for the patch browser: one app, universal patches only, or everything. */
export type PackageFilter = { kind: 'all' } | { kind: 'universal' } | { kind: 'package'; name: string };

export const isUniversal = (p: PatchInfo) => p.compatiblePackages === null;

/** Whether a non-universal patch is made for `pkg`. */
export const appliesTo = (p: PatchInfo, pkg: string) =>
	p.compatiblePackages?.some((c) => c.packageName === pkg) ?? true;

export function matchesQuery(p: PatchInfo, query: string): boolean {
	const q = query.trim().toLowerCase();
	if (!q) return true;
	return p.name.toLowerCase().includes(q) || (p.description ?? '').toLowerCase().includes(q);
}

/** Versions of `pkg` a patch targets, or null when it works with any version. */
export function targetsFor(p: PatchInfo, pkg: string): AppTarget[] | null {
	const c = p.compatiblePackages?.find((c) => c.packageName === pkg);
	return c?.targets ?? null;
}

export type PatchSection<T = PatchInfo> = { title: string | null; patches: T[] };

/**
 * Groups like the Android manager: app patches (by category when the bundle
 * has categories) followed by universal patches.
 */
export function groupPatches<T>(items: T[], infoOf: (t: T) => PatchInfo): PatchSection<T>[] {
	const byCategory = new Map<string | null, T[]>();
	const universal: T[] = [];
	for (const t of items) {
		const p = infoOf(t);
		if (isUniversal(p)) universal.push(t);
		else byCategory.set(p.category, [...(byCategory.get(p.category) ?? []), t]);
	}
	const cats = [...byCategory.keys()].sort((a, b) => (a ?? '').localeCompare(b ?? ''));
	const out: PatchSection<T>[] = cats.map((c) => ({
		title: c ?? (cats.length > 1 ? 'Other' : null),
		patches: byCategory.get(c)!
	}));
	if (universal.length) out.push({ title: 'Universal patches', patches: universal });
	return out;
}

/** Sections for the patch browser. Universal patches apply to every app, so every view lists them. */
export function sections(patches: PatchInfo[], filter: PackageFilter, query: string): PatchSection[] {
	const shown = patches.filter(
		(p) =>
			matchesQuery(p, query) &&
			(isUniversal(p) ||
				filter.kind === 'all' ||
				(filter.kind === 'package' && appliesTo(p, filter.name)))
	);
	return groupPatches(shown, (p) => p);
}

/** Option value as short display text. */
export function showValue(v: unknown): string {
	if (v === null || v === undefined) return 'none';
	if (typeof v === 'string') return v === '' ? '""' : v;
	return JSON.stringify(v);
}

/** Identity of a target list, to compare patches' lists. */
export const targetsKey = (t: AppTarget[] | null) =>
	t === null ? '*' : t.map((v) => `${v.version}${v.isExperimental ? '~' : ''}`).join(',');

/**
 * The version list most of a bundle's app patches share for `pkg`, so the page
 * can say it once and badge only the patches that differ. Undefined when no
 * list is shared by more than half of them.
 */
export function sharedTargets(infos: PatchInfo[], pkg: string): AppTarget[] | undefined {
	const lists = infos.filter((p) => !isUniversal(p) && appliesTo(p, pkg)).map((p) => targetsFor(p, pkg));
	const counts = new Map<string, { n: number; list: AppTarget[] | null }>();
	for (const list of lists) {
		const k = targetsKey(list);
		const c = counts.get(k) ?? { n: 0, list };
		c.n++;
		counts.set(k, c);
	}
	const best = [...counts.values()].sort((a, b) => b.n - a.n)[0];
	return best && best.list && best.n > 1 && best.n * 2 > lists.length ? best.list : undefined;
}
