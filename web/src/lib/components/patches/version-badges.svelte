<script lang="ts">
	import { Button } from '#lib/components/ui/button/index.js';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import type { AppTarget } from '#lib/api/gen/AppTarget.js';

	/** Versions a patch supports (`null`: any version), first one shown with a "+N" toggle. */
	let { targets, highlight = null }: { targets: AppTarget[] | null; highlight?: string | null } = $props();

	let showAll = $state(false);
	const shown = $derived(targets ? (showAll ? targets : targets.slice(0, 1)) : []);
</script>

{#if targets === null}
	<Badge variant="secondary">Any version</Badge>
{:else}
	{#each shown as t (t.version)}
		<Badge
			variant={t.version === highlight ? 'default' : 'outline'}
			class={t.isExperimental ? 'border-dashed' : ''}
			title={t.isExperimental ? 'Experimental' : ''}
		>
			{t.version ?? 'Any version'}{t.isExperimental ? ' · exp' : ''}
		</Badge>
	{/each}
	{#if targets.length > 1}
		<Button variant="ghost" size="xs" aria-expanded={showAll} type="button" class="text-muted-foreground hover:text-foreground" onclick={() => (showAll = !showAll)}>
			{showAll ? 'less' : `+${targets.length - 1}`}
		</Button>
	{/if}
{/if}
