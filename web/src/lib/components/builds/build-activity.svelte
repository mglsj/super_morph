<script lang="ts">
	import * as Chart from '#lib/components/ui/chart/index.js';
	import * as ToggleGroup from '#lib/components/ui/toggle-group/index.js';
	import * as Empty from '#lib/components/ui/empty/index.js';
	import * as Collapsible from '#lib/components/ui/collapsible/index.js';
	import { onMount } from 'svelte';
	import * as Card from '#lib/components/ui/card/index.js';
	import { AreaChart } from 'layerchart';
	import type { BuildView } from '#lib/api/gen/BuildView.js';
	import { plural } from '#lib/format.js';

	let { builds, limit }: { builds: BuildView[]; limit: number } = $props();
	let range = $state(7);
	let width = $state(0);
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
			index: i, label: dateLabel.format(start),
			total: rows.length,
			succeeded: rows.filter(b => b.status === 'succeeded').length
		};
	}));
	const total = $derived(days.reduce((sum, d) => sum + d.total, 0));
	const labels = $derived(width < 500 ? 3 : 7);
	const ticks = $derived(Array.from({ length: labels }, (_, i) => Math.round(i * (range - 1) / (labels - 1))));
	const config = {
		total: { label: 'Builds', color: 'var(--foreground)' },
		succeeded: { label: 'Succeeded', color: 'var(--success)' }
	} satisfies Chart.ChartConfig;
	const dayLabel = (index: number) => days[index]?.label ?? '';
</script>

<Card.Root class="gap-5 p-4 lg:p-5">
	<div class="flex flex-wrap items-center justify-between gap-3">
		<div>
			<h2 class="text-base font-semibold">Build activity</h2>
			<p class="text-muted-foreground text-sm">
				{plural(total, 'build')} in the last {range} days{builds.length >= limit ? ` · Latest ${limit} builds only` : ''}
			</p>
		</div>
		<ToggleGroup.Root type="single" variant="outline" size="sm" aria-label="Activity period"
			bind:value={() => String(range), (v: string) => { if (v) range = Number(v); }}>
			{#each [7, 14, 30] as n}
				<ToggleGroup.Item value={String(n)}>{n} days</ToggleGroup.Item>
			{/each}
		</ToggleGroup.Root>
	</div>
	{#if total}
		<div bind:clientWidth={width} class="min-w-0">
			<Chart.Container {config} class="h-48 w-full aspect-auto">
				<AreaChart
					data={days}
					x="index"
					yDomain={[0, Math.max(1, ...days.map(d => d.total))]}
					seriesLayout="overlap"
					series={[
						{ key: 'total', value: 'total', label: config.total.label, color: 'var(--color-total)' },
						{ key: 'succeeded', value: 'succeeded', label: config.succeeded.label, color: 'var(--color-succeeded)' }
					]}
					axis="x"
					padding={{ left: 22, right: 22, top: 8 }}
					props={{ xAxis: { ticks, format: dayLabel } }}
				>
					{#snippet tooltip()}
						<Chart.Tooltip labelFormatter={dayLabel} />
					{/snippet}
				</AreaChart>
			</Chart.Container>
		</div>
		<Collapsible.Root>
			<div class="flex flex-wrap items-center justify-between gap-2 text-xs">
				<div class="flex gap-3">
					<span class="flex items-center gap-1"><span class="bg-foreground size-2 rounded-full"></span>Builds</span>
					<span class="flex items-center gap-1"><span class="bg-success size-2 rounded-full"></span>Succeeded</span>
				</div>
				<Collapsible.Trigger class="text-muted-foreground hover:text-foreground underline underline-offset-4">Daily totals</Collapsible.Trigger>
			</div>
			<Collapsible.Content>
				<dl class="mt-2 grid gap-1 text-sm">
					{#each days as day}
						<div class="flex justify-between gap-2">
							<dt>{day.label}</dt><dd>{plural(day.total, 'build')} · {day.succeeded} succeeded</dd>
						</div>
					{/each}
				</dl>
			</Collapsible.Content>
		</Collapsible.Root>
	{:else}
		<Empty.Root class="border"><Empty.Description>No builds in this period.</Empty.Description></Empty.Root>
	{/if}
</Card.Root>
