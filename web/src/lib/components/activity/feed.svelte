<script lang="ts">
	import * as Tabs from '#lib/components/ui/tabs/index.js';
	import * as Empty from '#lib/components/ui/empty/index.js';
	import { ScrollArea } from '#lib/components/ui/scroll-area/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Spinner } from '#lib/components/ui/spinner/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import * as Dropdown from '#lib/components/ui/dropdown-menu/index.js';
	import { api, type Feed } from '#lib/api/client.js';
	import { onServerEvent, touchesNotifications } from '#lib/events.js';
	import { timeAgo } from '#lib/format.js';
	import { withToast } from '#lib/toast.js';
	import CircleCheck from '@lucide/svelte/icons/circle-check';
	import CircleAlert from '@lucide/svelte/icons/circle-alert';
	import ArrowUpCircle from '@lucide/svelte/icons/arrow-up-circle';
	import Ellipsis from '@lucide/svelte/icons/ellipsis';
	import Inbox from '@lucide/svelte/icons/inbox';

	let { compact = false, close = () => {} }: { compact?: boolean; close?: () => void } = $props();
	let feed = $state<Feed>();
	let view = $state('all');
	let search = $state('');
	let offset = $state(0);
	let revision = $state(0);
	let failed = $state(false);
	const tabs = [['all', 'All'], ['unread', 'Unread'], ['attention', 'Needs attention'], ['dismissed', 'Dismissed']];
	const actions: Record<string,string> = {
		failure: 'View logs and retry', apk: 'Upload APK', key: 'Back up key', signer: 'Review app',
		patches: 'Review patches', update: 'Review update', success: 'View build', recovery: 'View build',
		refresh: 'Review source', automatic: 'View builds', store: 'Review connection', check: 'Review check'
	};

	$effect(() => onServerEvent(e => {
		if (touchesNotifications(e)) revision++;
	}));
	$effect(() => {
		void revision;
		const [filter, q, start] = [view, search, offset] as const;
		let stale = false;
		const timer = setTimeout(async () => {
			const data = await api().notifications(filter, q, start).catch(() => null);
			if (stale) return;
			failed = !data;
			if (data && start && !data.items.length) offset = Math.max(0, start - 30);
			else if (data) feed = data;
		}, q ? 200 : 40);
		return () => { stale = true; clearTimeout(timer); };
	});

	async function change(action: string, id?: number) {
		if (await withToast(() => api().changeNotice(action,id))) revision++;
	}
</script>

{#snippet rows()}
	{#if failed}
		<Button variant="outline" class="m-4" onclick={() => revision++}>Retry loading notifications</Button>
	{:else if !feed}
		<Spinner class="mx-auto my-8" />
	{:else}
		{#each feed.items as item (item.id)}
			{@const unread = !item.read_at && !item.resolved_at}
			<div class="hover:bg-muted/40 flex gap-2 border-b px-4 py-3 last:border-0">
				{#if item.resolved_at || ['success','recovery'].includes(item.kind)}
					<CircleCheck class="text-success mt-1 size-4 shrink-0" />
				{:else if item.attention}
					<CircleAlert class="text-destructive mt-1 size-4 shrink-0" />
				{:else}
					<ArrowUpCircle class="text-muted-foreground mt-1 size-4 shrink-0" />
				{/if}
				<div class="min-w-0 flex-1 text-sm [overflow-wrap:anywhere]">
					<div class="flex flex-wrap items-center gap-x-2">
						<span class={unread ? 'font-semibold' : 'font-medium'}>{item.title}</span>
						{#if unread}<span class="bg-info size-2 rounded-full"><span class="sr-only">Unread</span></span>{/if}
						<span class="text-muted-foreground text-xs">{timeAgo(item.updated_at)}</span>
					</div>
					<p class="text-muted-foreground my-1">{item.detail}</p>
					{#if item.resolved_at}
						<span class="text-success text-xs">Resolved</span>
					{:else}
						<a class="text-xs font-medium underline underline-offset-4" href={item.href}
							onclick={() => { if (unread) void change('read',item.id); close(); }}>
							{actions[item.kind] ?? 'View details'}
						</a>
					{/if}
				</div>
				<Dropdown.Root>
					<Dropdown.Trigger aria-label="Actions for {item.title}" class="hover:bg-muted grid size-8 shrink-0 place-items-center rounded-md">
						<Ellipsis class="size-4" />
					</Dropdown.Trigger>
					<Dropdown.Content align="end">
						{#if !item.resolved_at && !item.dismissed_at}
							<Dropdown.Item onSelect={() => change(unread ? 'read' : 'unread',item.id)}>Mark {unread ? 'read' : 'unread'}</Dropdown.Item>
						{/if}
						<Dropdown.Item onSelect={() => change(item.dismissed_at ? 'restore' : 'dismiss', item.id)}>
							{item.dismissed_at ? 'Restore' : 'Dismiss'}
						</Dropdown.Item>
					</Dropdown.Content>
				</Dropdown.Root>
			</div>
		{:else}
			<Empty.Root>
				<Empty.Media variant="icon"><Inbox /></Empty.Media>
				<Empty.Title>{search ? 'No matches' : 'Nothing here yet'}</Empty.Title>
			</Empty.Root>
		{/each}
	{/if}
{/snippet}

<div class="flex flex-wrap items-center justify-between gap-2 p-3">
	<Tabs.Root value={view} onValueChange={v => {view = v; offset = 0;}}>
		<Tabs.List class="flex-wrap group-data-horizontal/tabs:h-auto">
			{#each tabs.slice(0, compact ? 3 : 4) as tab}
				<Tabs.Trigger value={tab[0]}>{tab[1]}</Tabs.Trigger>
			{/each}
		</Tabs.List>
	</Tabs.Root>
	<Button variant="ghost" size="sm" disabled={!feed?.unread} onclick={() => change('read_all')}>Mark all read</Button>
	{#if !compact}
		<Input type="search" placeholder="Search notifications" aria-label="Search notifications" bind:value={search} oninput={() => offset = 0} />
	{/if}
</div>
{#if compact}
	<ScrollArea class="min-h-0 border-y max-md:flex-1 md:[&_[data-slot=scroll-area-viewport]]:max-h-[55svh]">
		{@render rows()}
	</ScrollArea>
	<Button variant="ghost" class="m-2" href="/notifications" onclick={close}>View all notifications</Button>
{:else}
	<div class="border-t">{@render rows()}</div>
	{#if offset || feed?.more}
		<div class="flex justify-between border-t p-3">
			<Button variant="outline" disabled={!offset} onclick={() => offset -= 30}>Previous</Button>
			<Button variant="outline" disabled={!feed?.more} onclick={() => offset += 30}>Next</Button>
		</div>
	{/if}
{/if}
