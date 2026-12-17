<script lang="ts">
	import { afterNavigate } from '$app/navigation';
	import Bell from '@lucide/svelte/icons/bell';
	import { IsMobile } from '#lib/hooks/is-mobile.svelte.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Popover from '#lib/components/ui/popover/index.js';
	import * as Sheet from '#lib/components/ui/sheet/index.js';
	import { api } from '#lib/api/client.js';
	import { onServerEvent, touchesNotifications } from '#lib/events.js';
	import Feed from './feed.svelte';

	const mobile = new IsMobile();
	let open = $state(false);
	let unread = $state(0);
	afterNavigate(() => (open = false));

	$effect(() => {
		let version = 0;
		let timer: ReturnType<typeof setTimeout> | undefined;
		async function refresh() {
			const current = ++version;
			const result = await api().notifications('all', '', 0, 0).catch(() => null);
			if (current === version && result) unread = result.unread;
		}
		void refresh();
		// Changes come in bursts (a finished build, then the notices it settles): fetch once.
		const off = onServerEvent(e => {
			if (!touchesNotifications(e)) return;
			clearTimeout(timer);
			timer = setTimeout(refresh, 250);
		});
		return () => { off(); clearTimeout(timer); };
	});
</script>

{#snippet trigger(props: Record<string, unknown>)}
	<Button {...props} variant="ghost" size="icon" class="relative max-md:size-11" aria-label="Notifications" title="Notifications">
		<Bell />
		{#if unread}
			<span class="bg-primary text-primary-foreground absolute top-0 right-0 min-w-4 rounded-full px-1 text-[10px] leading-4 tabular-nums" data-unread={unread}>
				{unread > 99 ? '99+' : unread}
			</span>
		{/if}
	</Button>
{/snippet}

{#if mobile.current}
	<Sheet.Root bind:open>
		<Sheet.Trigger>{#snippet child({ props })}{@render trigger(props)}{/snippet}</Sheet.Trigger>
		<Sheet.Content side="right" class="data-[side=right]:w-full gap-0">
			<Sheet.Header>
				<Sheet.Title>Notifications</Sheet.Title>
				<Sheet.Description class="sr-only">Recent activity and issues</Sheet.Description>
			</Sheet.Header>
			<Feed compact close={() => (open = false)} />
		</Sheet.Content>
	</Sheet.Root>
{:else}
	<Popover.Root bind:open>
		<Popover.Trigger>{#snippet child({ props })}{@render trigger(props)}{/snippet}</Popover.Trigger>
		<Popover.Content align="end" class="w-[26rem] gap-0 p-0">
			<Popover.Title class="px-4 pt-4 font-semibold">Notifications</Popover.Title>
			<Feed compact close={() => (open = false)} />
		</Popover.Content>
	</Popover.Root>
{/if}
