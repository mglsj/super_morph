<script lang="ts">
	import * as Card from '#lib/components/ui/card/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import BuildList from '#lib/components/builds/build-list.svelte';
	import { timeAgo } from '#lib/format.js';
	import type { BuildView } from '#lib/api/gen/BuildView.js';
	import { _RECENT } from './+page.js';
	import KeyRound from '@lucide/svelte/icons/key-round';

	let { data } = $props();

	let builds = $state<BuildView[]>([]);
	$effect.pre(() => {
		builds = data.builds;
	});
</script>

<div class="mx-auto grid max-w-5xl gap-6">
	<div>
		<h1 class="text-2xl font-semibold tracking-tight">Dashboard</h1>
		<p class="text-muted-foreground text-sm">Latest builds and the key they are signed with.</p>
	</div>

	{#if data.appCount === 0}
		<Card.Root>
			<Card.Content class="flex flex-wrap items-center justify-between gap-3">
				<p class="text-sm">Add an app, upload its APK and build it to get started.</p>
				<Button href="/apps">Add an app</Button>
			</Card.Content>
		</Card.Root>
	{/if}

	<section class="grid gap-3">
		<div class="flex items-center justify-between">
			<h2 class="text-lg font-semibold tracking-tight">Recent builds</h2>
			<Button variant="ghost" size="sm" href="/builds">All builds</Button>
		</div>
		<BuildList bind:builds filter={{ limit: _RECENT }} />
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
