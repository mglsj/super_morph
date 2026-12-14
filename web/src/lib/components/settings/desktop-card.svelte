<script lang="ts">
	import * as Card from '#lib/components/ui/card/index.js';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Skeleton } from '#lib/components/ui/skeleton/index.js';
	import { api, errorMessage } from '#lib/api/client.js';
	import { withToast } from '#lib/toast.js';
	import { timeAgo } from '#lib/format.js';
	import type { DesktopStatus } from '#lib/api/gen/DesktopStatus.js';
	import Cpu from '@lucide/svelte/icons/cpu';

	let status = $state<DesktopStatus | null>(null);
	let loadError = $state('');
	let busy = $state(false);

	$effect(() => {
		api()
			.desktop()
			.then((s) => (status = s))
			.catch((e) => (loadError = errorMessage(e)));
	});

	const active = $derived(status?.installed.find((v) => v.active));
	const updateAvailable = $derived(
		!!status?.latest && !status.fixed_jar && !status.installed.some((v) => v.version === status?.latest)
	);

	async function update() {
		busy = true;
		const s = await withToast(() => api().updateDesktop(), 'Builds now use the new version');
		if (s) status = s;
		busy = false;
	}

	async function activate(version: string) {
		busy = true;
		const s = await withToast(() => api().activateDesktop(version), `Builds now use ${version}`);
		if (s) status = s;
		busy = false;
	}
</script>

<Card.Root>
	<Card.Header>
		<Card.Title class="flex items-center gap-2"><Cpu class="size-4" /> morphe-desktop</Card.Title>
		<Card.Description>
			The Morphe patcher builds run. It only changes when you update it here; earlier versions are kept to go back
			to if a new one misbehaves.
		</Card.Description>
		{#if updateAvailable}
			<Card.Action>
				<Button disabled={busy} onclick={update}>Update to {status?.latest}</Button>
			</Card.Action>
		{/if}
	</Card.Header>
	<Card.Content class="grid gap-3 text-sm">
		{#if loadError}
			<p class="text-destructive">{loadError}</p>
		{:else if !status}
			<Skeleton class="h-10 w-full" />
		{:else if status.fixed_jar}
			<p>
				Fixed by <code>MORPHE_DESKTOP_JAR</code>: <span class="font-mono break-all">{status.fixed_jar}</span>
			</p>
		{:else}
			{#if status.installed.length === 0}
				<p class="text-muted-foreground">Nothing installed yet: the first build downloads the latest version.</p>
			{/if}
			{#each status.installed as v (v.version)}
				<div class="flex items-center gap-3">
					<div class="flex-1">
						<span class="font-medium">{v.version}</span>
						{#if v.active}<Badge variant="secondary" class="ml-2">In use</Badge>{/if}
						<span class="text-muted-foreground ml-2">installed {timeAgo(v.installed_at)}</span>
					</div>
					{#if !v.active}
						<Button variant="outline" size="sm" disabled={busy} onclick={() => activate(v.version)}>Use this</Button>
					{/if}
				</div>
			{/each}
			<p class="text-muted-foreground">
				{#if status.latest_error}
					Couldn't look up the latest release: {status.latest_error}
				{:else if status.latest && status.latest === active?.version}
					{status.latest} is the latest release.
				{:else if status.latest}
					Latest release: {status.latest}.
				{/if}
			</p>
		{/if}
	</Card.Content>
</Card.Root>
