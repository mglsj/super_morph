<script lang="ts">
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { statusLabel } from '#lib/builds.js';
	import { cn } from '#lib/utils.js';
	import type { BuildStatus } from '#lib/api/gen/BuildStatus.js';
	import CircleCheck from '@lucide/svelte/icons/circle-check';
	import CircleX from '@lucide/svelte/icons/circle-x';
	import CircleSlash from '@lucide/svelte/icons/circle-slash';
	import Clock from '@lucide/svelte/icons/clock';
	import LoaderCircle from '@lucide/svelte/icons/loader-circle';

	let { status }: { status: BuildStatus } = $props();

	const look = {
		queued: { icon: Clock, class: 'text-muted-foreground' },
		running: { icon: LoaderCircle, class: 'border-info/40 text-info' },
		succeeded: { icon: CircleCheck, class: 'border-success/40 text-success' },
		failed: { icon: CircleX, class: 'border-destructive/40 text-destructive' },
		cancelled: { icon: CircleSlash, class: 'text-muted-foreground' }
	} as const;
	const l = $derived(look[status]);
</script>

<Badge variant="outline" class={l.class}>
	<l.icon class={cn(status === 'running' && 'animate-spin')} />
	{statusLabel[status]}
</Badge>
