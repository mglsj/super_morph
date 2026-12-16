<script lang="ts">
	import * as Empty from '#lib/components/ui/empty/index.js';
	import * as Item from '#lib/components/ui/item/index.js';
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
				<Item.Root variant="outline" class="hover:border-foreground/20 min-w-0 flex-nowrap">
					{#snippet child({ props })}
					<a {...props} href="/apps/{app.id}">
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
					{/snippet}
				</Item.Root>
			{/each}
		</div>
	{:else}
		<Empty.Root class="border">
			<Empty.Header>
				<Empty.Media variant="icon"><Smartphone /></Empty.Media>
				<Empty.Title>No apps yet</Empty.Title>
				<Empty.Description>Add an app to choose its patches.</Empty.Description>
			</Empty.Header>
			<AddAppDialog />
		</Empty.Root>
	{/if}
</div>
