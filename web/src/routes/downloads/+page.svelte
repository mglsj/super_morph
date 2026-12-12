<script lang="ts">
	import * as Card from '#lib/components/ui/card/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import AppIcon from '#lib/components/apps/app-icon.svelte';
	import { formatBytes, timeAgo } from '#lib/format.js';
	import Download from '@lucide/svelte/icons/download';

	let { data } = $props();

	/** Downloads grouped by app, in the server's order. */
	const apps = $derived.by(() => {
		const byApp = new Map<string, typeof data.downloads>();
		for (const d of data.downloads) byApp.set(d.package_name, [...(byApp.get(d.package_name) ?? []), d]);
		return [...byApp.values()];
	});
</script>

<svelte:head><title>Downloads · SuperMorph</title></svelte:head>

<main class="mx-auto grid max-w-3xl gap-6 p-6 sm:p-10">
	<div>
		<h1 class="text-2xl font-semibold tracking-tight">Downloads</h1>
		<p class="text-muted-foreground text-sm">The latest patched build of each app.</p>
	</div>

	{#if apps.length === 0}
		<p class="text-muted-foreground">Nothing has been built yet.</p>
	{/if}

	{#each apps as builds (builds[0].package_name)}
		{@const app = builds[0]}
		<Card.Root>
			<Card.Header class="flex items-center gap-3">
				<AppIcon name={app.app_name} color={app.icon_color} class="size-10" />
				<div>
					<Card.Title>{app.app_name}</Card.Title>
					<Card.Description class="font-mono text-xs">{app.package_name}</Card.Description>
				</div>
			</Card.Header>
			<Card.Content class="divide-y">
				{#each builds as d (d.build_id)}
					<div class="flex flex-wrap items-center gap-3 py-3 first:pt-0 last:pb-0">
						<div class="min-w-0 flex-1">
							<div class="font-medium">
								{d.app_version}
								{#if builds.length > 1}
									<span class="text-muted-foreground font-normal">· {d.profile_name}</span>
								{/if}
							</div>
							<div class="text-muted-foreground text-xs">
								{formatBytes(d.size)} · built {timeAgo(d.built_at)}
							</div>
							<div class="text-muted-foreground truncate font-mono text-xs" title="SHA-256">{d.sha256}</div>
						</div>
						<Button href={d.url} download><Download class="size-4" /> Download</Button>
					</div>
				{/each}
			</Card.Content>
		</Card.Root>
	{/each}
</main>
