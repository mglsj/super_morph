<script lang="ts">
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { showValue } from '#lib/patches.js';
	import type { PatchOption } from '#lib/api/gen/PatchOption.js';

	let { option }: { option: PatchOption } = $props();

	const isColor = (v: unknown): v is string => typeof v === 'string' && /^#[0-9a-f]{6,8}$/i.test(v);
</script>

<div class="grid gap-1.5 py-3 text-sm">
	<div class="flex flex-wrap items-center gap-2">
		<span class="font-medium">{option.title ?? option.key}</span>
		<code class="text-muted-foreground text-xs">{option.key}</code>
		<Badge variant="outline" class="font-mono text-[11px]">{option.type}</Badge>
		{#if option.kind}<Badge variant="secondary">{option.kind}</Badge>{/if}
		{#if option.required}<Badge variant="destructive">Required</Badge>{/if}
	</div>
	{#if option.description}
		<p class="text-muted-foreground">{option.description}</p>
	{/if}
	<div class="flex flex-wrap items-center gap-1.5">
		<span class="text-muted-foreground">Default:</span>
		{#if isColor(option.default)}
			<span class="size-3.5 rounded-sm border" style:background-color={option.default}></span>
		{/if}
		<code class="bg-muted rounded px-1.5 py-0.5 text-xs break-all">{showValue(option.default)}</code>
		{#if option.min !== null && option.max !== null}
			<span class="text-muted-foreground">· range {option.min}–{option.max}{option.step ? `, step ${option.step}` : ''}</span>
		{/if}
		{#if option.allowedExtensions?.length}
			<span class="text-muted-foreground">· {option.allowedExtensions.join(', ')}</span>
		{/if}
	</div>
	{#if option.values?.length}
		<div class="flex flex-wrap gap-1.5">
			{#each option.values as preset (preset.label)}
				<Badge
					variant={JSON.stringify(preset.value) === JSON.stringify(option.default) ? 'default' : 'outline'}
					title={showValue(preset.value)}
				>
					{#if isColor(preset.value)}
						<span class="size-2.5 rounded-sm" style:background-color={preset.value}></span>
					{/if}
					{preset.label}
				</Badge>
			{/each}
		</div>
	{/if}
</div>
