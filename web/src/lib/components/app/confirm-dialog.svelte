<script lang="ts">
	import type { Snippet } from 'svelte';
	import * as Dialog from '#lib/components/ui/alert-dialog/index.js';

	let {
		open = $bindable(false),
		title,
		description,
		confirm,
		destructive = false,
		busy = false,
		onconfirm,
		children
	}: {
		open?: boolean;
		title: string;
		description: string;
		confirm: string;
		destructive?: boolean;
		busy?: boolean;
		onconfirm: () => void;
		children?: Snippet;
	} = $props();
</script>

<Dialog.Root bind:open>
	{@render children?.()}
	<Dialog.Content class="sm:max-w-md">
		<Dialog.Header>
			<Dialog.Title>{title}</Dialog.Title>
			<Dialog.Description>{description}</Dialog.Description>
		</Dialog.Header>
		<Dialog.Footer>
			<Dialog.Cancel disabled={busy}>Cancel</Dialog.Cancel>
			<Dialog.Action variant={destructive ? 'destructive' : 'default'} disabled={busy} onclick={onconfirm}>{confirm}</Dialog.Action>
		</Dialog.Footer>
	</Dialog.Content>
</Dialog.Root>
