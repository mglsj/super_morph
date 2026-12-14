<script lang="ts">
	import * as Collapsible from '#lib/components/ui/collapsible/index.js';
	import CopyButton from '#lib/components/app/copy-button.svelte';
	import { formatDuration } from '#lib/builds.js';
	import type { StepStatus } from '#lib/build-log.js';
	import { cn } from '#lib/utils.js';
	import ChevronRight from '@lucide/svelte/icons/chevron-right';
	import Circle from '@lucide/svelte/icons/circle';
	import CircleCheck from '@lucide/svelte/icons/circle-check';
	import CircleSlash from '@lucide/svelte/icons/circle-slash';
	import CircleX from '@lucide/svelte/icons/circle-x';
	import LoaderCircle from '@lucide/svelte/icons/loader-circle';

	/** One step of a build, GitHub Actions style: a row that opens to the step's log. */
	let {
		name,
		lines,
		status,
		seconds,
		open,
		onopenchange
	}: {
		name: string;
		lines: string[];
		status: StepStatus;
		seconds: number | null;
		open: boolean;
		onopenchange: (open: boolean) => void;
	} = $props();

	const look = {
		pending: { icon: Circle, class: 'text-muted-foreground/60', label: 'Not started' },
		running: { icon: LoaderCircle, class: 'text-info animate-spin', label: 'Running' },
		succeeded: { icon: CircleCheck, class: 'text-success', label: 'Succeeded' },
		failed: { icon: CircleX, class: 'text-destructive', label: 'Failed' },
		cancelled: { icon: CircleSlash, class: 'text-muted-foreground', label: 'Cancelled' }
	} as const;
	const l = $derived(look[status]);
	const empty = $derived(lines.length === 0);

	// Follow a running step's log while the reader is at its end.
	let follow = $state(true);
	function followEnd(el: HTMLElement) {
		void lines.length;
		if (status === 'running' && follow) el.scrollTop = el.scrollHeight;
	}
</script>

<Collapsible.Root open={open && !empty} onOpenChange={onopenchange}>
	<Collapsible.Trigger
		disabled={empty}
		class={cn(
			'flex w-full items-center gap-2 px-4 py-2.5 text-left text-sm',
			!empty && 'hover:bg-muted/50',
			status === 'pending' && 'text-muted-foreground'
		)}
	>
		<ChevronRight
			class={cn('text-muted-foreground size-4 shrink-0 transition-transform', open && !empty && 'rotate-90', empty && 'invisible')}
		/>
		<l.icon class={cn('size-4 shrink-0', l.class)} aria-label={l.label} />
		<span class={cn('flex-1', status === 'failed' && 'font-medium')}>{name}</span>
		{#if seconds !== null}
			<span class="text-muted-foreground text-xs tabular-nums">{formatDuration(seconds)}</span>
		{/if}
	</Collapsible.Trigger>
	<Collapsible.Content>
		<div class="bg-muted/40 relative border-t">
			<div class="absolute top-2 right-3">
				<CopyButton text={() => lines.join('\n')} title="Copy this step's log" variant="ghost" />
			</div>
			<div
				{@attach followEnd}
				onscroll={(e) => {
					const el = e.currentTarget;
					follow = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
				}}
				class="max-h-96 overflow-auto py-2 font-mono text-xs leading-relaxed"
			>
				{#each lines as line, i (i)}
					<div class="hover:bg-muted flex gap-4 pr-12 pl-4">
						<span class="text-muted-foreground w-8 shrink-0 text-right tabular-nums select-none">{i + 1}</span>
						<span class="min-w-0 break-words whitespace-pre-wrap">{line}</span>
					</div>
				{/each}
			</div>
		</div>
	</Collapsible.Content>
</Collapsible.Root>
