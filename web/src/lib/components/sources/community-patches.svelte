<script lang="ts">
	import { Button, type ButtonSize, type ButtonVariant } from '#lib/components/ui/button/index.js';
	import ConfirmDialog from '#lib/components/app/confirm-dialog.svelte';
	import { communityPatchesUrl } from '#lib/stores.js';
	import ExternalLink from '@lucide/svelte/icons/external-link';

	let {
		search = '',
		label = 'Community patches',
		variant = 'outline',
		size = 'default'
	}: {
		/** Opens the site on a search for this (an app name or package). */
		search?: string;
		label?: string;
		variant?: ButtonVariant;
		size?: ButtonSize;
	} = $props();

	let open = $state(false);

	// Like the Morphe app: say whose bundles these are before leaving for the site.
	function go() {
		window.open(communityPatchesUrl(search), '_blank', 'noopener,noreferrer');
		open = false;
	}
</script>

<Button {variant} {size} onclick={() => (open = true)}>
	{label}
	<ExternalLink data-icon="inline-end" />
</Button>
<ConfirmDialog
	bind:open
	title="Third-party patch sources"
	description="Community bundles are made and maintained by their own authors, not by Morphe or SuperMorph. Their patches run inside the apps you build, so only add sources you trust. To add one, copy its repository into Add source."
	confirm="Open community patches"
	onconfirm={go}
/>
