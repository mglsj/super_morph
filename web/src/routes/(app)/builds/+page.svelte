<script lang="ts">
	import { Button } from '#lib/components/ui/button/index.js';
	import BuildList from '#lib/components/builds/build-list.svelte';
	import { api } from '#lib/api/client.js';
	import { withToast } from '#lib/toast.js';
	import type { BuildView } from '#lib/api/gen/BuildView.js';
	import { _PAGE as PAGE } from './+page.js';

	let { data } = $props();

	let builds = $state<BuildView[]>([]);
	let more = $state(false);
	$effect.pre(() => {
		builds = data.builds;
		more = data.builds.length === PAGE;
	});
	let loading = $state(false);

	async function loadMore() {
		loading = true;
		const before = builds.at(-1)?.id;
		const next = await withToast(() => api().builds({ app_id: data.appId, before, limit: PAGE }));
		if (next) {
			builds = [...builds, ...next];
			more = next.length === PAGE;
		}
		loading = false;
	}
</script>

<div class="mx-auto grid max-w-5xl gap-6">
	<div>
		<h1 class="text-2xl font-semibold tracking-tight">Builds</h1>
		<p class="text-muted-foreground text-sm">
			{#if data.app}
				Builds of {data.app.name}. <a class="underline" href="/builds">Show all</a>
			{:else}
				Every build, newest first. One runs at a time; the rest wait in the queue.
			{/if}
		</p>
	</div>
	<!-- Paging keeps only the first page live; older pages don't change. -->
	<BuildList
		bind:builds
		filter={{ app_id: data.appId, limit: Math.max(PAGE, builds.length) }}
		empty="No builds yet. Start one from an app's page."
	/>
	{#if more}
		<Button variant="outline" class="justify-self-center" disabled={loading} onclick={loadMore}>Load more</Button>
	{/if}
</div>
