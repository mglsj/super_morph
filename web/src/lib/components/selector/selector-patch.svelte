<script lang="ts">
	import * as Collapsible from '#lib/components/ui/collapsible/index.js';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Checkbox } from '#lib/components/ui/checkbox/index.js';
	import OptionEditor from './option-editor.svelte';
	import VersionBadges from '#lib/components/patches/version-badges.svelte';
	import { targetsFor } from '#lib/patches.js';
	import { sameValue } from '#lib/selection.js';
	import type { OptionFileView } from '#lib/api/gen/OptionFileView.js';
	import type { PatchState } from '#lib/api/gen/PatchState.js';
	import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal';
	import ChevronDown from '@lucide/svelte/icons/chevron-down';
	import TriangleAlert from '@lucide/svelte/icons/triangle-alert';

	let {
		patch,
		selected,
		ontoggle,
		values = $bindable(),
		files = $bindable(),
		ondeletefile,
		packageName,
		targetVersion,
		skipped,
		profileId,
		missingRequired
	}: {
		patch: PatchState;
		selected: boolean;
		ontoggle: (on: boolean) => void;
		values: Record<string, unknown>;
		files: OptionFileView[];
		ondeletefile: (file: OptionFileView) => void;
		packageName: string;
		targetVersion: string | null;
		/** Builds skip it: it isn't made for the target version. */
		skipped: boolean;
		profileId: number;
		missingRequired: boolean;
	} = $props();

	const info = $derived(patch.info);
	const id = $derived(`patch-${profileId}-${info.name.replace(/\W+/g, '-')}`);
	const changedCount = $derived(info.options.filter((o) => !sameValue(values[o.key], o.default)).length);
	const warnings = $derived(patch.options.filter((o) => o.warning).length);
	const targets = $derived(targetsFor(info, packageName));
	let open = $state(false);
	$effect.pre(() => {
		if (missingRequired) open = true;
	});
</script>

<div class="grid gap-1 px-4 py-3 {selected && !skipped ? '' : 'opacity-75'}">
	<div class="flex items-start gap-3">
		<Checkbox {id} checked={selected && !skipped} disabled={skipped} onCheckedChange={ontoggle} class="mt-0.5" />
		<div class="grid min-w-0 flex-1 gap-1">
			<div class="flex flex-wrap items-center gap-1.5">
				<label for={id} class="cursor-pointer leading-tight font-medium">{info.name}</label>
				{#if patch.is_new}<Badge class="bg-sky-600 text-white hover:bg-sky-600">New</Badge>{/if}
				{#if !info.default}
					<Badge variant="outline" class="border-amber-500/40 text-amber-600 dark:text-amber-400">Off by default</Badge>
				{/if}
				{#if skipped}
					<Badge
						variant="outline"
						class="border-amber-500/40 text-amber-600 dark:text-amber-400"
						title="Builds skip it. Allow forcing unsupported versions on the profile to apply it anyway."
					>
						Skipped for {targetVersion}
					</Badge>
				{/if}
			</div>
			{#if info.description}<p class="text-muted-foreground text-sm">{info.description}</p>{/if}
			{#if info.compatiblePackages}
				<div class="flex flex-wrap items-center gap-1.5 text-xs">
					<VersionBadges {targets} highlight={targetVersion} />
				</div>
			{/if}
			{#if missingRequired}
				<p class="text-destructive flex items-center gap-1 text-xs">
					<TriangleAlert class="size-3" /> A required option has no value.
				</p>
			{/if}
		</div>
		{#if info.options.length}
			<Button
				variant="ghost"
				size="sm"
				class="h-7 shrink-0"
				onclick={() => (open = !open)}
				aria-expanded={open}
				aria-controls="{id}-options"
			>
				<SlidersHorizontal class="size-3.5" />
				{#if changedCount}{changedCount}/{/if}{info.options.length}
				{#if warnings}<TriangleAlert class="size-3.5 text-amber-500" />{/if}
				<ChevronDown class="size-3.5 transition-transform {open ? 'rotate-180' : ''}" />
			</Button>
		{/if}
	</div>
	{#if info.options.length}
		<Collapsible.Root bind:open>
			<Collapsible.Content id="{id}-options" class="ml-7 divide-y border-t">
				{#each info.options as option (option.key)}
					<OptionEditor
						{option}
						bind:value={values[option.key]}
						bind:files
						{ondeletefile}
						warning={patch.options.find((o) => o.key === option.key)?.warning ?? null}
						{profileId}
						id="{id}-{option.key}"
					/>
				{/each}
			</Collapsible.Content>
		</Collapsible.Root>
	{/if}
</div>
