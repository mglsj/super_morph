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

export type PatchSection = { title: string | null; patches: PatchInfo[] };

/**
 * Sections like the Android manager: app patches (grouped by category when
 * the bundle has categories) followed by universal patches.
 */
export function sections(patches: PatchInfo[], filter: PackageFilter, query: string): PatchSection[] {
	const shown = patches.filter((p) => matchesQuery(p, query));
	const app = shown.filter(
		(p) =>
			!isUniversal(p) &&
			(filter.kind === 'all' || (filter.kind === 'package' && appliesTo(p, filter.name)))
	);
	// Universal patches apply to every app, so every view lists them.
	const universal = shown.filter(isUniversal);

	const out: PatchSection[] = [];
	if (filter.kind !== 'universal') {
		const byCategory = new Map<string | null, PatchInfo[]>();
		for (const p of app) byCategory.set(p.category, [...(byCategory.get(p.category) ?? []), p]);
		const cats = [...byCategory.keys()].sort((a, b) => (a ?? '').localeCompare(b ?? ''));
		for (const c of cats) out.push({ title: c ?? (cats.length > 1 ? 'Other' : null), patches: byCategory.get(c)! });
	}
	if (universal.length) out.push({ title: 'Universal patches', patches: universal });
	return out.filter((s) => s.patches.length);
}

/** Option value as short display text. */
export function showValue(v: unknown): string {
	if (v === null || v === undefined) return 'none';
	if (typeof v === 'string') return v === '' ? '""' : v;
	return JSON.stringify(v);
}
