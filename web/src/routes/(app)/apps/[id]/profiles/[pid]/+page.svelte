<script lang="ts">
	import * as InputGroup from '#lib/components/ui/input-group/index.js';
	import { ButtonGroup } from '#lib/components/ui/button-group/index.js';
	import { identifier } from '#lib/forms.js';
	import { beforeNavigate } from '$app/navigation';
	import * as Alert from '#lib/components/ui/alert/index.js';
	import * as Tabs from '#lib/components/ui/tabs/index.js';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import AppIcon from '#lib/components/apps/app-icon.svelte';
	import { appIconUrl } from '#lib/apps.js';
	import ConfirmDialog from '#lib/components/app/confirm-dialog.svelte';
	import SelectorPatch from '#lib/components/selector/selector-patch.svelte';
	import { api } from '#lib/api/client.js';
	import { withToast } from '#lib/toast.js';
	import { plural } from '#lib/format.js';
	import { groupPatches, matchesQuery, sharedTargets } from '#lib/patches.js';
	import VersionBadges from '#lib/components/patches/version-badges.svelte';
	import {
		draftFrom,
		isDirty,
		isSkipped,
		matchesFilter,
		missingRequired,
		patchKey,
		referencesFile,
		sameValue,
		selectionStats,
		toUpdate,
		type Draft,
		type SelectorFilter
	} from '#lib/selection.js';
	import type { OptionFileView } from '#lib/api/gen/OptionFileView.js';
	import type { ProfileSelection } from '#lib/api/gen/ProfileSelection.js';
	import type { SourceSelection } from '#lib/api/gen/SourceSelection.js';
	import ArrowLeft from '@lucide/svelte/icons/arrow-left';
	import Search from '@lucide/svelte/icons/search';
	import TriangleAlert from '@lucide/svelte/icons/triangle-alert';

	let { data } = $props();

	let sel = $state<ProfileSelection>(null!);
	let draft = $state<Draft>({});
	let files = $state<OptionFileView[]>([]);
	$effect.pre(() => {
		load(data.selection);
	});

	function load(s: ProfileSelection) {
		sel = s;
		draft = draftFrom(s);
		files = s.files;
	}

	let query = $state('');
	let filter = $state<SelectorFilter>('all');
	let saving = $state(false);
	let resetOpen = $state(false);

	const dirty = $derived(isDirty(draft, sel));
	const stats = $derived(selectionStats(sel, draft));
	const missing = $derived(missingRequired(sel, draft));
	const missingNames = $derived([...missing].map((k) => k.slice(k.indexOf(':') + 1)));

	function shownSections(s: SourceSelection) {
		const d = draft[s.source_id];
		const shown = s.resolved.patches.filter((p) => matchesQuery(p.info, query) && matchesFilter(p, d, filter));
		return groupPatches(shown, (p) => p.info);
	}

	function toggle(sourceId: number, name: string, on: boolean) {
		const next = new Set(draft[sourceId].selected);
		if (on) next.add(name);
		else next.delete(name);
		draft[sourceId].selected = next;
	}

	function bulk(s: SourceSelection, mode: 'all' | 'none' | 'defaults') {
		const patches = s.resolved.patches.filter((p) => mode === 'all' || (mode === 'defaults' && p.info.default));
		draft[s.source_id].selected = new Set(patches.map((p) => p.info.name));
	}

	async function deleteFile(file: OptionFileView) {
		if (!(await withToast(() => api().deleteOptionFile(file.id), `Deleted ${file.original_name}`))) return;
		files = files.filter((f) => f.id !== file.id);
		// The server forgot saved values that used it; do the same in the draft.
		for (const s of sel.sources) {
			for (const p of s.resolved.patches) {
				const values = draft[s.source_id]?.options[p.info.name];
				if (!values) continue;
				for (const o of p.info.options) {
					if (referencesFile(values[o.key], file.marker)) values[o.key] = structuredClone($state.snapshot(o.default));
				}
			}
		}
	}

	async function save() {
		saving = true;
		const original = sel;
		const submitted = toUpdate($state.snapshot(draft));
		const fresh = await withToast(() => api().saveSelection(original.profile.id, submitted), 'Selection saved');
		if (fresh && sel === original) {
			// Advance the saved baseline without replacing edits made in flight.
			if (sameValue(submitted, toUpdate(draft))) load(fresh);
			else sel = fresh;
		}
		saving = false;
	}

	async function reset() {
		saving = true;
		const fresh = await withToast(() => api().resetSelection(sel.profile.id), 'Back to the default patches');
		if (fresh) load(fresh);
		resetOpen = false;
		saving = false;
	}

	beforeNavigate((nav) => {
		if (dirty && !confirm('You have unsaved changes to the patch selection. Leave anyway?')) nav.cancel();
	});
	$effect(() => {
		if (!dirty) return;
		const warn = (e: BeforeUnloadEvent) => e.preventDefault();
		window.addEventListener('beforeunload', warn);
		return () => window.removeEventListener('beforeunload', warn);
	});

	const FILTERS: { value: SelectorFilter; label: string }[] = [
		{ value: 'all', label: 'All' },
		{ value: 'selected', label: 'Selected' },
		{ value: 'changed', label: 'Changed from default' },
		{ value: 'new', label: 'New' }
	];
</script>

<div class="mx-auto grid max-w-4xl gap-6">
	<a
		href="/apps/{sel.app.id}?profile={sel.profile.id}"
		class="text-muted-foreground hover:text-foreground flex w-fit items-center gap-1 text-sm"
	>
		<ArrowLeft class="size-4" />
		{sel.app.name}
	</a>

	<div class="flex flex-wrap items-center gap-4">
		<AppIcon name={sel.app.name} color={sel.app.icon_color} src={appIconUrl(sel.app)} class="size-12" />
		<div class="min-w-40 flex-1">
			<h1 class="text-2xl font-semibold tracking-tight">Patches</h1>
			<p class="text-muted-foreground mt-1 text-sm">
				{sel.app.name} · {sel.profile.name} · version {sel.target_version ?? 'any'}
			</p>
		</div>
		<ConfirmDialog
			bind:open={resetOpen}
			title="Use the default patches?"
			description="Forgets this profile's saved patch selection and option values for every source, including choices kept for removed patches."
			confirm="Reset to defaults"
			busy={saving}
			onconfirm={reset}
		/>
		<Button variant="ghost" size="sm" disabled={saving} onclick={() => (resetOpen = true)}>Reset to defaults</Button>
	</div>

	{#each sel.sources.filter((s) => s.resolved.removed.length) as s (s.source_id)}
		{@const n = s.resolved.removed.length}
		<Alert.Root>
			<TriangleAlert class="size-4" />
			<Alert.Title>{plural(n, 'selected patch', 'selected patches')} no longer in {s.source_name}</Alert.Title>
			<Alert.Description>
				{s.resolved.removed.join(', ')}. Builds can't apply {n === 1 ? 'it' : 'them'}. Your choice is kept in case a later
				bundle brings {n === 1 ? 'it' : 'them'} back; Reset to defaults forgets it.
			</Alert.Description>
		</Alert.Root>
	{/each}
	{#if stats.isNew}
		<Alert.Root>
			<Alert.Title>{plural(stats.isNew, 'new patch', 'new patches')} since you last saved</Alert.Title>
			<Alert.Description>
				They start at their default. Review them with the New filter, then save to stop seeing this.
			</Alert.Description>
		</Alert.Root>
	{/if}

	<div
		class="bg-background/95 supports-backdrop-filter:bg-background/80 sticky top-0 z-10 -mx-2 grid gap-3 px-2 py-3 backdrop-blur"
	>
		<div class="flex flex-wrap items-center gap-3">
			<search class="relative min-w-48 flex-1">
				<InputGroup.Root>
					<InputGroup.Input type="search"
						placeholder="Search patches"
						aria-label="Search patches"
						enterkeyhint="search"
						{...identifier}
						bind:value={query}
					/>
					<InputGroup.Addon><Search /></InputGroup.Addon>
				</InputGroup.Root>
			</search>
			<!-- One group, so Save never wraps away from Discard. -->
			<div class="flex items-center gap-3">
				<span class="text-muted-foreground text-sm tabular-nums">{stats.selected} of {stats.total} selected</span>
				<Button variant="outline" disabled={!dirty || saving} onclick={() => load(sel)}>Discard</Button>
				<Button disabled={(!dirty && !stats.isNew) || saving} onclick={save}>{saving ? 'Saving…' : 'Save'}</Button>
			</div>
		</div>
		<Tabs.Root value={filter} onValueChange={(v) => (filter = v as SelectorFilter)}>
			<Tabs.List class="max-w-full flex-wrap group-data-horizontal/tabs:h-auto">
				{#each FILTERS as f (f.value)}<Tabs.Trigger value={f.value}>{f.label}</Tabs.Trigger>{/each}
			</Tabs.List>
		</Tabs.Root>
		{#if missing.size}
			<p class="text-destructive flex items-center gap-1 text-sm">
				<TriangleAlert class="size-4" />
				{missingNames.join(', ')}
				{missing.size === 1 ? 'needs' : 'need'} a value for a required option before builds can run.
			</p>
		{/if}
	</div>

	{#each sel.sources as s (s.source_id)}
		<!-- The versions most patches share, said once here; rows badge only where they differ. -->
		{@const shared = sharedTargets(
			s.resolved.patches.map((p) => p.info),
			sel.app.package_name
		)}
		<section class="grid gap-3">
			<div class="flex flex-wrap items-start justify-between gap-2">
				<div class="grid gap-1">
					<h2 class="text-lg font-semibold">
						{s.source_name}
						{#if s.bundle_version}<span class="text-muted-foreground text-sm font-normal">{s.bundle_version}</span>{/if}
					</h2>
					{#if shared}
						<div class="text-muted-foreground flex flex-wrap items-center gap-1.5 text-xs">
							Most patches support <VersionBadges targets={shared} highlight={sel.target_version} />
						</div>
					{/if}
				</div>
				{#if s.bundle_version}
					<ButtonGroup aria-label="Select patches">
						<Button variant="ghost" size="sm" onclick={() => bulk(s, 'defaults')}>Defaults</Button>
						<Button variant="ghost" size="sm" onclick={() => bulk(s, 'all')}>All</Button>
						<Button variant="ghost" size="sm" onclick={() => bulk(s, 'none')}>None</Button>
					</ButtonGroup>
				{/if}
			</div>

			{#if s.bundle_version === null}
				<p class="text-muted-foreground rounded-lg border border-dashed p-6 text-center text-sm">
					No bundle downloaded yet. Refresh this source on the <a class="underline" href="/sources">Patch sources</a> page.
				</p>
			{:else}
				{#each shownSections(s) as group (group.title)}
					<div class="grid gap-1">
						{#if group.title}
							<h3 class="text-muted-foreground px-1 text-sm font-medium">
								{group.title}
								<Badge variant="secondary" class="ml-1">{group.patches.length}</Badge>
							</h3>
						{/if}
						<div class="bg-card divide-y rounded-lg border">
							{#each group.patches as patch (patch.info.name)}
								<SelectorPatch
									{patch}
									selected={draft[s.source_id].selected.has(patch.info.name)}
									ontoggle={(on) => toggle(s.source_id, patch.info.name, on)}
									bind:values={draft[s.source_id].options[patch.info.name]}
									bind:files
									ondeletefile={deleteFile}
									packageName={sel.app.package_name}
									targetVersion={sel.target_version}
									skipped={isSkipped(patch, sel)}
									profileId={sel.profile.id}
									missingRequired={missing.has(patchKey(s.source_id, patch.info.name))}
									{shared}
								/>
							{/each}
						</div>
					</div>
				{:else}
					<p class="text-muted-foreground py-6 text-center text-sm">
						{s.resolved.patches.length ? 'No patches match.' : 'This bundle has no patches for this app.'}
					</p>
				{/each}
			{/if}
		</section>
	{/each}
</div>
