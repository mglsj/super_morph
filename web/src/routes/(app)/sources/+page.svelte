<script lang="ts">
	import CommunityPatches from '#lib/components/sources/community-patches.svelte';
	import SourceCard from '#lib/components/sources/source-card.svelte';
	import AddSourceDialog from '#lib/components/sources/add-source-dialog.svelte';
	import type { SourceView } from '#lib/api/gen/SourceView.js';

	let { data } = $props();
	let sources = $derived<SourceView[]>(data.sources);

	const replace = (s: SourceView) => (sources = sources.map((x) => (x.id === s.id ? s : x)));
</script>

<div class="mx-auto grid max-w-5xl gap-6">
	<div class="flex flex-wrap items-end justify-between gap-4">
		<div>
			<h1 class="text-2xl font-semibold tracking-tight">Patch sources</h1>
			<p class="text-muted-foreground mt-1 text-sm">
				Morphe patch bundles. Each source stays on its pinned release until you choose to update.
			</p>
		</div>
		<div class="flex flex-wrap gap-2">
			<CommunityPatches />
			<AddSourceDialog onadded={(s) => (sources = [...sources, s])} />
		</div>
	</div>
	{#each sources as source (source.id)}
		<SourceCard {source} onchange={replace} ondelete={(id) => (sources = sources.filter((s) => s.id !== id))} />
	{/each}
</div>
