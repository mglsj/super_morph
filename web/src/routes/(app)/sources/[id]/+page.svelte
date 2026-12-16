<script lang="ts">
	import * as InputGroup from '#lib/components/ui/input-group/index.js';
	import * as ToggleGroup from '#lib/components/ui/toggle-group/index.js';
	import { identifier } from '#lib/forms.js';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import PatchCard from '#lib/components/patches/patch-card.svelte';
	import { isUniversal, sections, type PackageFilter } from '#lib/patches.js';
	import ArrowLeft from '@lucide/svelte/icons/arrow-left';
	import Search from '@lucide/svelte/icons/search';
	import Globe from '@lucide/svelte/icons/globe';

	let { data } = $props();
	const bundle = $derived(data.bundle);

	let filter = $state<PackageFilter>({ kind: 'all' });
	let query = $state('');

	const universalCount = $derived(bundle.patches.filter(isUniversal).length);
	const shown = $derived(sections(bundle.patches, filter, query));
	const shownCount = $derived(shown.reduce((n, s) => n + s.patches.length, 0));
	const selectedName = $derived(filter.kind === 'package' ? filter.name : null);
	const selectedPackage = $derived(bundle.packages.find((p) => p.package_name === selectedName) ?? null);

	const groupValue = $derived(filter.kind === 'package' ? 'pkg:' + filter.name : filter.kind);
	function choose(value: string) {
		if (value === 'all' || value === 'universal') filter = { kind: value };
		else if (value.startsWith('pkg:')) filter = { kind: 'package', name: value.slice(4) };
	}
</script>

<div class="mx-auto grid max-w-5xl gap-6">
	<div>
		<a href="/sources" class="text-muted-foreground hover:text-foreground inline-flex items-center gap-1 text-sm">
			<ArrowLeft class="size-4" /> Patch sources
		</a>
		<h1 class="mt-2 text-2xl font-semibold tracking-tight">
			{bundle.manifest?.name ?? bundle.source.name}
			<span class="text-muted-foreground font-normal">{bundle.source.bundle?.version}</span>
		</h1>
		{#if bundle.manifest?.description}
			<p class="text-muted-foreground mt-1">{bundle.manifest.description}</p>
		{/if}
	</div>

	<ToggleGroup.Root type="single" variant="outline" spacing={2} class="max-w-full flex-wrap"
		aria-label="Filter packages" bind:value={() => groupValue, choose}>
		<ToggleGroup.Item value="all">
			All <span class="opacity-70">{bundle.patches.length}</span>
		</ToggleGroup.Item>
		{#each bundle.packages as pkg (pkg.package_name)}
			<ToggleGroup.Item class="h-auto min-h-8 max-w-full whitespace-normal [overflow-wrap:anywhere]" value={"pkg:" + pkg.package_name} title={pkg.package_name}
			>
				<span class="size-2.5 rounded-full" style:background-color={pkg.icon_color ?? 'currentColor'}></span>
				{pkg.name ?? pkg.package_name}
				<span class="opacity-70">{pkg.patch_count}</span>
			</ToggleGroup.Item>
		{/each}
		{#if universalCount}
			<ToggleGroup.Item value="universal">
				<Globe class="size-3.5" /> Universal <span class="opacity-70">{universalCount}</span>
			</ToggleGroup.Item>
		{/if}
	</ToggleGroup.Root>

	{#if selectedPackage}
		<div class="bg-muted/40 flex flex-wrap items-center gap-x-6 gap-y-2 rounded-lg border px-4 py-3 text-sm">
			<span><span class="text-muted-foreground">Package</span> <code>{selectedPackage.package_name}</code></span>
			<span>
				<span class="text-muted-foreground">Recommended version</span>
				<strong>{selectedPackage.recommended_version ?? 'any'}</strong>
			</span>
			<span class="flex flex-wrap items-center gap-1">
				<span class="text-muted-foreground">Also supported</span>
				{#each selectedPackage.versions.filter((v) => v.version !== selectedPackage.recommended_version).slice(0, 5) as v (v.version)}
					<Badge variant="outline" class={v.experimental ? 'border-dashed' : ''}>
						{v.version}{v.experimental ? ' · exp' : ''}
					</Badge>
				{/each}
			</span>
		</div>
	{/if}

	<search class="relative">
		<InputGroup.Root>
			<InputGroup.Input type="search"
				placeholder="Search patches by name or description"
				aria-label="Search patches"
				enterkeyhint="search"
				{...identifier}
				bind:value={query}
			/>
			<InputGroup.Addon><Search /></InputGroup.Addon>
		</InputGroup.Root>
	</search>

	{#if shownCount === 0}
		<p class="text-muted-foreground py-10 text-center text-sm">No patches match.</p>
	{/if}
	{#each shown as section (section.title)}
		<section class="grid gap-3">
			{#if section.title}
				<h2 class="text-muted-foreground text-sm font-medium tracking-wide uppercase">
					{section.title} <span class="opacity-70">· {section.patches.length}</span>
				</h2>
			{/if}
			{#each section.patches as patch (patch)}
				<PatchCard {patch} packageName={selectedName} />
			{/each}
		</section>
	{/each}
</div>
