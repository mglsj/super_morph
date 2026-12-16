<script lang="ts">
	import * as Tooltip from '#lib/components/ui/tooltip/index.js';
	import * as Table from '#lib/components/ui/table/index.js';
	import * as Empty from '#lib/components/ui/empty/index.js';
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
			if (e.type === 'build_log' || e.type === 'notifications') return;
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
	<Empty.Root class="border"><Empty.Description>{empty}</Empty.Description></Empty.Root>
{:else}
	<div class="@container overflow-hidden rounded-xl border">
		<Table.Root aria-label="Build history" class="table-fixed">
			<Table.Header class="bg-muted/60 hidden @2xl:table-header-group">
				<Table.Row>
					<Table.Head class="pl-4">Build</Table.Head>
					<Table.Head class="w-32">Status</Table.Head>
					<Table.Head class="w-28">Queued</Table.Head>
					<Table.Head class="w-28 pr-4 text-right">Actions</Table.Head>
				</Table.Row>
			</Table.Header>
			<Table.Body>
				{#each builds.slice(0, visibleRows) as b (b.id)}
					{@const d = buildDuration(b, now)}
					{@const url = downloadUrl(b)}
					<Table.Row class="flex flex-wrap items-center @2xl:table-row">
						<Table.Cell class="w-full min-w-0 px-4 whitespace-normal">
							<a href="/builds/{b.id}" class="block min-w-0">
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
						</Table.Cell>
						<Table.Cell class="pl-4 @2xl:pl-2"><BuildStatus status={b.status} quiet /></Table.Cell>
						<Table.Cell class="text-muted-foreground hidden text-xs whitespace-normal @2xl:table-cell">{timeAgo(b.queued_at, now)}</Table.Cell>
						<Table.Cell class="ml-auto pr-4">
							<div class="ml-auto flex gap-2 @2xl:justify-end">
								{#if url}
									<Button variant="ghost" size="icon" href={url} download aria-label="Download {b.artifact_name}">
										<Download />
									</Button>
								{/if}
								{#if isActive(b.status)}
									<Tooltip.Root>
										<Tooltip.Trigger>
											{#snippet child({ props })}
												<Button {...props} variant="ghost" size="icon" onclick={() => cancel(b)} aria-label="Cancel build #{b.id}">
													<Square />
												</Button>
											{/snippet}
										</Tooltip.Trigger>
										<Tooltip.Content>Cancel build #{b.id}</Tooltip.Content>
									</Tooltip.Root>
								{:else}
									<Tooltip.Root>
										<Tooltip.Trigger>
											{#snippet child({ props })}
												<Button {...props} variant="ghost" size="icon" onclick={() => rebuild(b)} aria-label="Rebuild #{b.id}">
													<RotateCw />
												</Button>
											{/snippet}
										</Tooltip.Trigger>
										<Tooltip.Content>Rebuild #{b.id}</Tooltip.Content>
									</Tooltip.Root>
								{/if}
							</div>
						</Table.Cell>
					</Table.Row>
				{/each}
			</Table.Body>
		</Table.Root>
	</div>
{/if}
