<script lang="ts">
	import { cn } from '#lib/utils.js';

	let {
		name,
		color,
		src,
		class: className
	}: { name: string; color: string | null; src?: string | null; class?: string } = $props();
	// Set when the picture can't load; a new `src` gets its own chance.
	let failed = $derived((void src, false));
</script>

{#if src && !failed}
	<img
		{src}
		alt=""
		class={cn('size-10 shrink-0 rounded-xl object-cover shadow-sm', className)}
		onerror={() => (failed = true)}
	/>
{:else}
	<div
		class={cn(
			'flex size-10 shrink-0 items-center justify-center rounded-xl text-base font-semibold text-white shadow-sm',
			!color && 'bg-muted-foreground',
			className
		)}
		style:background-color={color}
		aria-hidden="true"
	>
		{name.slice(0, 1).toUpperCase()}
	</div>
{/if}
