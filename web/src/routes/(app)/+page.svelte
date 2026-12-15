<script lang="ts">
	import * as Card from '#lib/components/ui/card/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import BuildList from '#lib/components/builds/build-list.svelte';
	import BuildActivity from '#lib/components/builds/build-activity.svelte';
	import Smartphone from '@lucide/svelte/icons/smartphone';
	import Hammer from '@lucide/svelte/icons/hammer';
	import CircleCheck from '@lucide/svelte/icons/circle-check';
	import CircleX from '@lucide/svelte/icons/circle-x';
	import ArrowRight from '@lucide/svelte/icons/arrow-right';
	import { isActive } from '#lib/builds.js';
	import { plural, timeAgo } from '#lib/format.js';
	import type { BuildView } from '#lib/api/gen/BuildView.js';
	import { _RECENT } from './+page.js';
	import KeyRound from '@lucide/svelte/icons/key-round';

	let { data } = $props();

	let builds = $derived<BuildView[]>(data.builds);
	const succeeded = $derived(builds.filter(b => b.status === 'succeeded').length);
	const failed = $derived(builds.filter(b => b.status === 'failed').length);
	const active = $derived(builds.filter(b => isActive(b.status)).length);
	const cards = $derived([
		{ label: 'Apps', value: data.appCount, icon: Smartphone, detail: plural(data.profileCount, 'build profile') },
		{ label: 'Recent builds', value: builds.length, icon: Hammer, detail: active ? `${active} queued or running` : builds.length === _RECENT ? `Latest ${_RECENT} only` : 'No active builds' },
		{ label: 'Succeeded', value: succeeded, icon: CircleCheck, detail: succeeded + failed ? `${Math.round(100 * succeeded / (succeeded + failed))}% success rate` : 'No results yet' },
		{ label: 'Failed', value: failed, icon: CircleX, detail: failed ? 'Check build logs' : builds.length ? 'No recent failures' : 'No builds yet' }
	]);
</script>

<div class="mx-auto grid max-w-screen-2xl min-w-0 grid-cols-1 gap-5 lg:gap-6">
	<h1 class="sr-only">Dashboard</h1>
	<section aria-label="Overview" class="grid grid-cols-2 gap-3 @3xl/main:grid-cols-4 lg:gap-4">
		{#each cards as card}
			<Card.Root class="from-primary/5 to-card dark:from-primary/10 gap-1 bg-gradient-to-t p-4 shadow-xs lg:p-5">
				<div class="text-muted-foreground flex items-center justify-between gap-1 text-sm">
					{card.label}
					<card.icon class="hidden size-4 shrink-0 @sm/main:block" />
				</div>
				<div class="text-2xl font-semibold tracking-tight tabular-nums lg:text-3xl">{card.value}</div>
				<div class="text-muted-foreground mt-2 text-xs">{card.detail}</div>
			</Card.Root>
		{/each}
	</section>

	{#if data.appCount === 0}
		<Card.Root>
			<Card.Content class="flex flex-wrap items-center justify-between gap-3">
				<p class="text-sm">Add an app, upload its APK and build it to get started.</p>
				<Button href="/apps">Add an app</Button>
			</Card.Content>
		</Card.Root>
	{/if}

	<BuildActivity {builds} limit={_RECENT} />

	<section class="grid min-w-0 grid-cols-1 gap-3">
		<div class="flex items-center justify-between">
			<h2 class="text-lg font-semibold tracking-tight">Recent builds</h2>
			<Button variant="outline" size="sm" href="/builds">All builds <ArrowRight /></Button>
		</div>
		<BuildList bind:builds visibleRows={8} filter={{ limit: _RECENT }} />
	</section>

	<Card.Root>
		<Card.Header>
			<Card.Title class="flex items-center gap-2"><KeyRound class="size-4" /> Signing key</Card.Title>
			<Card.Description>
				Every patched APK is signed with this key. Android only installs updates signed with the same key, so
				keep a copy of it.
			</Card.Description>
		</Card.Header>
		<Card.Content class="text-sm">
			{#if data.keystore.apk}
				<div class="text-muted-foreground">
					Alias {data.keystore.apk.alias}, created {timeAgo(data.keystore.apk.created_at)}
				</div>
				<div class="mt-1 font-mono text-xs break-all">SHA-256 {data.keystore.apk.certificate_sha256}</div>
				{#if data.keystore.apk.backed_up_at === null}
					<p class="text-destructive mt-3">
						Not backed up yet. If this server's data is lost, phones can't update the apps.
						<a class="underline" href="/settings#keys">Download it or make a backup</a>.
					</p>
				{/if}
			{:else}
				<p class="text-muted-foreground">Created by the first build.</p>
			{/if}
		</Card.Content>
	</Card.Root>
</div>
