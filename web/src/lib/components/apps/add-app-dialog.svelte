<script lang="ts">
	import CommunityPatches from '#lib/components/sources/community-patches.svelte';
	import { identifier } from '#lib/forms.js';
	import { goto } from '$app/navigation';
	import * as Dialog from '#lib/components/ui/dialog/index.js';
	import * as Alert from '#lib/components/ui/alert/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Skeleton } from '#lib/components/ui/skeleton/index.js';
	import AppIcon from './app-icon.svelte';
	import { api, errorMessage } from '#lib/api/client.js';
	import type { AvailablePackage } from '#lib/api/gen/AvailablePackage.js';
	import Plus from '@lucide/svelte/icons/plus';
	import Search from '@lucide/svelte/icons/search';

	let { sidebar = false }: { sidebar?: boolean } = $props();
	let open = $state(false);
	let query = $state('');
	let available = $state<AvailablePackage[] | null>(null);
	let busy = $state<string | null>(null);
	let error = $state<string | null>(null);

	function load(opened: boolean) {
		if (!opened) return;
		error = null;
		api()
			.availableApps()
			.then((a) => (available = a))
			.catch((e) => (error = errorMessage(e)));
	}

	const looksLikePackage = (q: string) => /^[a-zA-Z][\w]*(\.[a-zA-Z][\w]*)+$/.test(q.trim());

	const shown = $derived.by(() => {
		const q = query.trim().toLowerCase();
		return (available ?? []).filter(
			(p) => !q || p.package_name.toLowerCase().includes(q) || (p.name ?? '').toLowerCase().includes(q)
		);
	});
	const customAllowed = $derived(
		looksLikePackage(query) && !(available ?? []).some((p) => p.package_name === query.trim())
	);

	async function add(packageName: string) {
		busy = packageName;
		error = null;
		try {
			const app = await api().createApp({ package_name: packageName });
			open = false;
			await goto(`/apps/${app.id}`);
		} catch (e) {
			error = errorMessage(e);
		} finally {
			busy = null;
		}
	}
</script>

<Dialog.Root bind:open onOpenChange={load}>
	<Dialog.Trigger>
		{#snippet child({ props })}
			<Button {...props} aria-label="Add app" title="Add app"
				class={sidebar ? 'h-11 w-full justify-start gap-2 group-data-[collapsible=icon]:size-8 group-data-[collapsible=icon]:p-2 md:h-9' : ''}>
				<Plus data-icon="inline-start" />
				<span class="group-data-[collapsible=icon]:hidden">Add app</span>
			</Button>
		{/snippet}
	</Dialog.Trigger>
	<Dialog.Content class="sm:max-w-lg">
		<Dialog.Header>
			<Dialog.Title>Add app</Dialog.Title>
			<Dialog.Description>
				Apps your patch sources have patches for. Any other app can be added by package name and gets
				universal patches only.
			</Dialog.Description>
		</Dialog.Header>
		{#if error}
			<Alert.Root variant="destructive"><Alert.Description>{error}</Alert.Description></Alert.Root>
		{/if}
		<search class="relative">
			<Search class="text-muted-foreground absolute top-2.5 left-2.5 size-4" />
			<Input
				type="search"
				class="pl-8"
				placeholder="Search or enter a package name"
				aria-label="Search apps or enter a package name"
				enterkeyhint="search"
				{...identifier}
				bind:value={query}
			/>
		</search>
		<div class="-mx-2 grid max-h-96 gap-1 overflow-y-auto px-2">
			{#if available === null && !error}
				{#each [1, 2, 3] as i (i)}<Skeleton class="h-14 w-full" />{/each}
			{:else}
				{#if customAllowed}
					<button
						class="hover:bg-accent flex items-center gap-3 rounded-md p-2 text-left disabled:opacity-50"
						disabled={busy !== null}
						onclick={() => add(query.trim())}
					>
						<div class="bg-muted flex size-10 items-center justify-center rounded-xl"><Plus class="size-4" /></div>
						<div class="min-w-0">
							<div class="font-medium">Add {query.trim()}</div>
							<div class="text-muted-foreground text-sm">Not in your patch sources: universal patches only</div>
						</div>
					</button>
				{/if}
				{#each shown as p (p.package_name)}
					<button
						class="hover:bg-accent flex items-center gap-3 rounded-md p-2 text-left disabled:opacity-50"
						disabled={p.added || busy !== null}
						onclick={() => add(p.package_name)}
					>
						<AppIcon name={p.name ?? p.package_name} color={p.icon_color} />
						<div class="min-w-0 flex-1">
							<div class="truncate font-medium">{p.name ?? p.package_name}</div>
							<div class="text-muted-foreground truncate text-xs">{p.package_name}</div>
						</div>
						<div class="flex shrink-0 flex-col items-end gap-1 text-xs">
							{#if p.added}
								<Badge variant="secondary">Added</Badge>
							{:else if p.recommended_version}
								<span class="text-muted-foreground">{p.recommended_version}</span>
							{/if}
							<span class="text-muted-foreground">
								{p.sources.reduce((n, s) => n + s.patch_count, 0)} patches
							</span>
						</div>
					</button>
				{:else}
					{#if !customAllowed}
						<p class="text-muted-foreground py-6 text-center text-sm">
							{available?.length
								? 'No match. Type a full package name to add it anyway.'
								: 'No patch bundles downloaded yet. Refresh a patch source first, or type a package name.'}
						</p>
					{/if}
				{/each}
			{/if}
		</div>
		{#if query.trim() && shown.length === 0}
			<!-- None of the downloaded bundles patches it: a community bundle may. -->
			<div class="text-muted-foreground flex flex-wrap items-center justify-between gap-2 border-t pt-3 text-sm">
				<span>No bundle here patches it?</span>
				<CommunityPatches search={query.trim()} size="sm" label="Search community patches" />
			</div>
		{/if}
	</Dialog.Content>
</Dialog.Root>
