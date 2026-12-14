<script lang="ts">
	import AddAppDialog from '#lib/components/apps/add-app-dialog.svelte';
	import AppIcon from '#lib/components/apps/app-icon.svelte';
	import { appIconUrl } from '#lib/apps.js';
	import { plural } from '#lib/format.js';
	import Smartphone from '@lucide/svelte/icons/smartphone';

	let { data } = $props();
</script>

<div class="mx-auto grid max-w-5xl gap-6">
	<div class="flex flex-wrap items-end justify-between gap-4">
		<div>
			<h1 class="text-2xl font-semibold tracking-tight">Apps</h1>
			<p class="text-muted-foreground mt-1 text-sm">
				Apps to patch. Each has one or more build profiles with their own patches, options and architectures.
			</p>
		</div>
		<AddAppDialog />
	</div>

	{#if data.apps.length}
		<div class="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
			{#each data.apps as app (app.id)}
				<a
					href="/apps/{app.id}"
					class="bg-card hover:border-foreground/20 flex items-center gap-3 rounded-lg border p-4 transition-colors"
				>
					<AppIcon name={app.name} color={app.icon_color} src={appIconUrl(app)} />
					<!-- The count shares the name's line, so the package name gets the full width. -->
					<div class="grid min-w-0 flex-1 gap-0.5">
						<div class="flex items-baseline justify-between gap-2">
							<span class="truncate font-medium">{app.name}</span>
							<span class="text-muted-foreground shrink-0 text-xs">{plural(app.profiles.length, 'profile')}</span>
						</div>
						<div class="text-muted-foreground truncate text-xs" title={app.package_name}>{app.package_name}</div>
					</div>
				</a>
			{/each}
		</div>
	{:else}
		<div class="grid place-items-center gap-3 rounded-lg border border-dashed py-16 text-center">
			<Smartphone class="text-muted-foreground size-8" />
			<div>
				<p class="font-medium">No apps yet</p>
				<p class="text-muted-foreground text-sm">Add an app to choose its patches.</p>
			</div>
			<AddAppDialog />
		</div>
	{/if}
</div>
