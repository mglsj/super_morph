<script lang="ts">
	import { cn } from '#lib/utils.js';

	let { name, color, class: className }: { name: string; color: string | null; class?: string } = $props();
</script>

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
