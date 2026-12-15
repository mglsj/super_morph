<script lang="ts">
	import { Button } from '#lib/components/ui/button/index.js';
	import BuildStatus from './build-status.svelte';
	import { api } from '#lib/api/client.js';
	import { buildDuration, downloadUrl, formatDuration, isActive } from '#lib/builds.js';
	import { onServerEvent } from '#lib/events.js';
	import { formatBytes, timeAgo } from '#lib/format.js';
	import { withToast } from '#lib/toast.js';
	import type { BuildFilter } from '#lib/api/gen/BuildFilter.js';
	import type { BuildView } from '#lib/api/gen/BuildView.js';
	import Download from '@lucide/svelte/icons/download';
	import RotateCw from '@lucide/svelte/icons/rotate-cw';
	import Square from '@lucide/svelte/icons/square';

	let {
		builds = $bindable([]),
		filter = {},
		showApp = true,
		visibleRows,
		empty = 'No builds yet.'
	}: {
		builds?: BuildView[];
		/** Which builds the list shows; also used to refetch on events. */
		filter?: BuildFilter;
		showApp?: boolean;
		visibleRows?: number;
		empty?: string;
	} = $props();

	let now = $state(Date.now());
	let timer: ReturnType<typeof setInterval> | undefined;

	async function refresh() {
		const fresh = await withToast(() => api().builds(filter));
		if (fresh) builds = fresh;
	}

	$effect(() => {
		// Any build change may add, move or update a row; refetching is simplest.
		let pending: ReturnType<typeof setTimeout> | undefined;
		const off = onServerEvent((e) => {
			if (e.type === 'build_log') return;
			clearTimeout(pending);
			pending = setTimeout(refresh, 150);
		});
		return () => {
			off();
			clearTimeout(pending);
		};
	});

	$effect(() => {
		const ticking = builds.some((b) => b.status === 'running');
		clearInterval(timer);
		if (ticking) timer = setInterval(() => (now = Date.now()), 1000);
		return () => clearInterval(timer);
	});

	async function rebuild(b: BuildView) {
		await withToast(() => api().rebuild(b.id), 'Rebuild queued');
	}

	async function cancel(b: BuildView) {
		await withToast(() => api().cancelBuild(b.id));
	}
</script>

{#if builds.length === 0}
	<p class="text-muted-foreground text-sm">{empty}</p>
{:else}
	<div class="@container divide-y overflow-hidden rounded-xl border">
		<div class="bg-muted/60 text-muted-foreground hidden grid-cols-[minmax(0,1fr)_7rem_6rem_5rem] items-center gap-4 px-4 py-2.5 text-xs font-medium @2xl:grid">
			<span>Build</span><span>Status</span><span>Queued</span><span class="text-right">Actions</span>
		</div>
		{#each builds.slice(0, visibleRows) as b (b.id)}
			{@const d = buildDuration(b, now)}
			{@const url = downloadUrl(b)}
			<div class="hover:bg-muted/30 flex flex-wrap items-center gap-x-4 gap-y-2 px-4 py-3 text-sm @2xl:grid @2xl:grid-cols-[minmax(0,1fr)_7rem_6rem_5rem]">
				<a href="/builds/{b.id}" class="min-w-0 basis-full @lg:flex-1">
					<div class="flex flex-wrap items-baseline gap-x-2 font-medium [overflow-wrap:anywhere]">
						<span class="text-muted-foreground font-mono text-xs">#{b.id}</span>
						{#if showApp}{b.app_name} ·{/if}
						{b.profile_name}
						{#if b.app_version}<span class="text-muted-foreground font-normal">{b.app_version}</span>{/if}
					</div>
					<!-- contain: a long one-line error must not widen the page to its own length. -->
					<div class="text-muted-foreground truncate text-sm [contain:inline-size]">
						{#if b.status === 'failed' && b.error}
							{b.error}
						{:else}
							{@const details = [
								d !== null ? formatDuration(d) : null,
								b.size !== null ? formatBytes(b.size) : null,
								b.trigger !== 'manual' ? b.trigger : null
							].filter(Boolean).join(' · ')}
							<span class="@2xl:hidden">{timeAgo(b.queued_at, now)}{details ? ' · ' : ''}</span>{details}
						{/if}
					</div>
				</a>
				<BuildStatus status={b.status} quiet />
				<span class="text-muted-foreground hidden text-xs @2xl:block">{timeAgo(b.queued_at, now)}</span>
				<div class="ml-auto flex gap-2 @2xl:justify-end">
					{#if url}
						<Button variant="ghost" size="icon" href={url} download aria-label="Download {b.artifact_name}">
							<Download />
						</Button>
					{/if}
					{#if isActive(b.status)}
						<Button variant="ghost" size="icon" onclick={() => cancel(b)} aria-label="Cancel build #{b.id}">
							<Square />
						</Button>
					{:else}
						<Button variant="ghost" size="icon" onclick={() => rebuild(b)} aria-label="Rebuild #{b.id}">
							<RotateCw />
						</Button>
					{/if}
				</div>
			</div>
		{/each}
	</div>
{/if}
