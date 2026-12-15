<script lang="ts">
	import { onMount } from 'svelte';
	import * as Card from '#lib/components/ui/card/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import type { BuildView } from '#lib/api/gen/BuildView.js';
	import { plural } from '#lib/format.js';

	let { builds, limit }: { builds: BuildView[]; limit: number } = $props();
	let range = $state(7);
	let selected = $state<number | null>(null);
	let today = $state(new Date());
	onMount(() => {
		const timer = setInterval(() => (today = new Date()), 60000);
		return () => clearInterval(timer);
	});

	const dateLabel = new Intl.DateTimeFormat(undefined, { month: 'short', day: 'numeric' });
	const days = $derived(Array.from({ length: range }, (_, i) => {
		// Use local calendar days, including when the UTC offset changes.
		const start = new Date(today.getFullYear(), today.getMonth(), today.getDate() + i - range + 1);
		const end = new Date(start);
		end.setDate(end.getDate() + 1);
		const rows = builds.filter(b => b.queued_at * 1000 >= +start && b.queued_at * 1000 < +end);
		return {
			label: dateLabel.format(start),
			total: rows.length,
			succeeded: rows.filter(b => b.status === 'succeeded').length
		};
	}));
	const total = $derived(days.reduce((sum, d) => sum + d.total, 0));
	const peak = $derived(Math.max(1, ...days.map(d => d.total)));
	const current = $derived(selected === null ? null : days[selected]);
	const x = (i: number) => i * 100 / (range - 1);
	const y = (n: number) => 100 - n * 94 / peak;
	const ticks = $derived(Array.from({ length: 7 }, (_, i) => Math.round(i * (range - 1) / 6)));
	const points = $derived(days.map((d, i) => `${x(i)},${y(d.total)}`).join(' '));
</script>

<Card.Root class="gap-5 p-4 lg:p-5">
	<div class="flex flex-wrap items-center justify-between gap-3">
		<div>
			<h2 class="text-base font-semibold">Build activity</h2>
			<p class="text-muted-foreground text-sm">
				{plural(total, 'build')} in the last {range} days{builds.length >= limit ? ` · Latest ${limit} builds only` : ''}
			</p>
		</div>
		<div class="bg-muted flex rounded-lg p-1">
			{#each [7, 14, 30] as n}
				<Button size="sm" variant="ghost" aria-pressed={range === n}
					class="aria-pressed:bg-background aria-pressed:shadow-sm"
					onclick={() => { range = n; selected = null; }}>{n} days</Button>
			{/each}
		</div>
	</div>
	{#if total}
		<div class="relative mx-1 mt-2 mb-6 h-36 sm:h-44">
			<svg viewBox="0 0 100 100" preserveAspectRatio="none" class="size-full overflow-visible" aria-hidden="true">
				<defs>
					<linearGradient id="build-fill" x1="0" x2="0" y1="0" y2="1">
						<stop offset="0%" stop-color="currentColor" stop-opacity=".28" />
						<stop offset="100%" stop-color="currentColor" stop-opacity=".025" />
					</linearGradient>
				</defs>
				{#each [0, 25, 50, 75, 100] as line}
					<line x1="0" x2="100" y1={line} y2={line} class="stroke-border" vector-effect="non-scaling-stroke" />
				{/each}
				<polygon points="0,100 {points} 100,100" fill="url(#build-fill)" />
				<polyline {points} fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round" vector-effect="non-scaling-stroke" />
			</svg>
			{#each days as d, i}
				{#if d.total || selected === i}
					<span class="bg-foreground ring-background pointer-events-none absolute size-2 -translate-x-1/2 -translate-y-1/2 rounded-full ring-2"
						style:left="{x(i)}%" style:top="{y(d.total)}%"></span>
				{/if}
				<button
					class="absolute inset-y-0 hover:bg-foreground/5 focus-visible:ring-1"
					style:left="{Math.max(0, x(i - 0.5))}%"
					style:width="{(i === 0 || i === range - 1 ? 50 : 100) / (range - 1)}%"
					aria-label="{d.label}, {plural(d.total, 'build')}, {d.succeeded} succeeded"
					onkeydown={(event) => {
						if (event.key === 'Escape') selected = null;
					}}
					onfocus={() => selected = i} onblur={() => selected = null}
					onpointerenter={() => selected = i} onpointerleave={() => selected = null}
					onclick={() => selected = i}
				></button>
				{#if ticks.includes(i)}
					<span class={['text-muted-foreground absolute top-full mt-2 text-xs whitespace-nowrap', i !== 0 && i !== range - 1 && i !== Math.floor(range / 2) && '@max-2xl/main:hidden']}
						style:left="{x(i)}%" style:transform="translateX(-{i === 0 ? 0 : i === range - 1 ? 100 : 50}%)">{d.label}</span>
				{/if}
			{/each}
			{#if current && selected !== null}
				<div class="bg-popover text-popover-foreground pointer-events-none absolute top-0 rounded-lg border p-3 text-xs shadow-sm"
					style:left="clamp(0px, calc({x(selected)}% - 5rem), 100% - 10rem)" role="status">
					<div class="font-medium">{current.label}</div>
					{plural(current.total, 'build')} · {current.succeeded} succeeded
				</div>
			{/if}
		</div>
	{:else}
		<p class="text-muted-foreground grid h-32 place-items-center rounded-lg border border-dashed text-sm">No builds in this period.</p>
	{/if}
</Card.Root>
