<script lang="ts">
	import { encode } from 'uqr';
	import * as Dialog from '#lib/components/ui/dialog/index.js';
	import { Button, type ButtonSize, type ButtonVariant } from '#lib/components/ui/button/index.js';
	import QrCode from '@lucide/svelte/icons/qr-code';

	let {
		value,
		title,
		description,
		label = 'QR code',
		variant = 'outline',
		size = 'default'
	}: {
		/** What the code holds: a link the phone opens. */
		value: string;
		title: string;
		description: string;
		label?: string;
		variant?: ButtonVariant;
		size?: ButtonSize;
	} = $props();

	// Black on white with its own quiet zone, so it scans in either theme.
	const qr = $derived(encode(value, { border: 2 }));
	/** One square per dark module. */
	const path = $derived(
		qr.data.flatMap((row, y) => row.flatMap((dark, x) => (dark ? [`M${x},${y}h1v1h-1z`] : []))).join('')
	);
</script>

<Dialog.Root>
	<Dialog.Trigger>
		{#snippet child({ props })}
			<Button {...props} {variant} {size}><QrCode data-icon="inline-start" /> {label}</Button>
		{/snippet}
	</Dialog.Trigger>
	<Dialog.Content class="sm:max-w-md">
		<Dialog.Header>
			<Dialog.Title>{title}</Dialog.Title>
			<Dialog.Description>{description}</Dialog.Description>
		</Dialog.Header>
		<svg
			viewBox="0 0 {qr.size} {qr.size}"
			class="mx-auto w-full max-w-96 rounded-md"
			shape-rendering="crispEdges"
			role="img"
			aria-label="QR code for {value}"
		>
			<rect width={qr.size} height={qr.size} fill="white" />
			<path d={path} fill="black" />
		</svg>
		<p class="text-muted-foreground font-mono text-xs break-all">{value}</p>
	</Dialog.Content>
</Dialog.Root>
