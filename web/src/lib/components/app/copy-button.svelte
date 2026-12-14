<script lang="ts">
	import { toast } from 'svelte-sonner';
	import { Button, type ButtonSize, type ButtonVariant } from '#lib/components/ui/button/index.js';
	import { copyText } from '#lib/clipboard.js';
	import Check from '@lucide/svelte/icons/check';
	import Copy from '@lucide/svelte/icons/copy';

	/** `text` is read on click, so a long log is only joined when copied. With no `label`, an icon button. */
	let {
		text,
		label,
		title = 'Copy',
		variant = 'outline',
		size = 'sm'
	}: {
		text: () => string;
		label?: string;
		title?: string;
		variant?: ButtonVariant;
		size?: ButtonSize;
	} = $props();

	let copied = $state(false);
	let timer: ReturnType<typeof setTimeout> | undefined;

	async function copy(e: MouseEvent) {
		// Inside a step header: don't also toggle the step.
		e.stopPropagation();
		if (!(await copyText(text()))) {
			toast.error('Could not copy');
			return;
		}
		copied = true;
		clearTimeout(timer);
		timer = setTimeout(() => (copied = false), 2000);
	}
</script>

<Button
	{variant}
	size={label ? size : size === 'sm' ? 'icon-sm' : 'icon'}
	onclick={copy}
	title={label ? undefined : title}
	aria-label={label ? undefined : title}
>
	{#if copied}<Check data-icon={label ? 'inline-start' : undefined} />{:else}<Copy
			data-icon={label ? 'inline-start' : undefined}
		/>{/if}
	{#if label}{copied ? 'Copied' : label}{/if}
	<span class="sr-only" aria-live="polite">{copied ? 'Copied' : ''}</span>
</Button>
