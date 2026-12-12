<script lang="ts">
	import * as Collapsible from '#lib/components/ui/collapsible/index.js';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import OptionDetails from './option-details.svelte';
	import VersionBadges from './version-badges.svelte';
	import { targetsFor } from '#lib/patches.js';
	import { plural } from '#lib/format.js';
	import type { PatchInfo } from '#lib/api/gen/PatchInfo.js';
	import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal';
	import ChevronDown from '@lucide/svelte/icons/chevron-down';

	let { patch, packageName }: { patch: PatchInfo; packageName: string | null } = $props();

	let optionsOpen = $state(false);

	const targets = $derived(packageName ? targetsFor(patch, packageName) : null);
	const apps = $derived(
		packageName || !patch.compatiblePackages ? [] : patch.compatiblePackages.map((c) => c.name ?? c.packageName ?? '?')
	);
</script>

<div class="bg-card grid gap-2 rounded-lg border p-4">
	<div class="flex flex-wrap items-start justify-between gap-2">
		<div class="grid gap-1">
			<h3 class="leading-tight font-medium">{patch.name}</h3>
			{#if patch.description}<p class="text-muted-foreground text-sm">{patch.description}</p>{/if}
		</div>
		<div class="flex flex-wrap gap-1.5">
			{#if !patch.default}
				<Badge variant="outline" class="border-amber-500/40 text-amber-600 dark:text-amber-400" title="Not applied unless you turn it on">
					Off by default
				</Badge>
			{/if}
		</div>
	</div>

	<div class="flex flex-wrap items-center gap-1.5 text-xs">
		{#each apps as app (app)}<Badge variant="secondary">{app}</Badge>{/each}
		{#if packageName && patch.compatiblePackages}<VersionBadges {targets} />{/if}
		{#if patch.dependencies.length}
			<span class="text-muted-foreground">· needs {patch.dependencies.join(', ')}</span>
		{/if}
	</div>

	{#if patch.options.length}
		<Collapsible.Root bind:open={optionsOpen}>
			<Collapsible.Trigger>
				{#snippet child({ props })}
					<Button {...props} variant="ghost" size="sm" class="-ml-2 h-7">
						<SlidersHorizontal class="size-3.5" />
						{plural(patch.options.length, 'option')}
						<ChevronDown class={`size-3.5 transition-transform ${optionsOpen ? 'rotate-180' : ''}`} />
					</Button>
				{/snippet}
			</Collapsible.Trigger>
			<Collapsible.Content class="divide-y border-t">
				{#each patch.options as option (option.key)}
					<OptionDetails {option} />
				{/each}
			</Collapsible.Content>
		</Collapsible.Root>
	{/if}
</div>
