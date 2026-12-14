<script lang="ts">
	import { identifier } from '#lib/forms.js';
	import * as Dialog from '#lib/components/ui/dialog/index.js';
	import * as Alert from '#lib/components/ui/alert/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import { Switch } from '#lib/components/ui/switch/index.js';
	import { api, errorMessage } from '#lib/api/client.js';
	import type { SourceView } from '#lib/api/gen/SourceView.js';
	import Plus from '@lucide/svelte/icons/plus';

	let { onadded }: { onadded: (s: SourceView) => void } = $props();

	let open = $state(false);
	let repo = $state('');
	let name = $state('');
	let prerelease = $state(false);
	let busy = $state(false);
	let error = $state<string | null>(null);

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		try {
			const s = await api().createSource({ repo, name: name || undefined, prerelease });
			open = false;
			repo = name = '';
			prerelease = false;
			onadded(s);
		} catch (err) {
			error = errorMessage(err);
		} finally {
			busy = false;
		}
	}
</script>

<Dialog.Root bind:open>
	<Dialog.Trigger>
		{#snippet child({ props })}
			<Button {...props}><Plus data-icon="inline-start" /> Add source</Button>
		{/snippet}
	</Dialog.Trigger>
	<Dialog.Content class="sm:max-w-md">
		<Dialog.Header>
			<Dialog.Title>Add patch source</Dialog.Title>
			<Dialog.Description>
				A GitHub repository that publishes Morphe <code>.mpp</code> bundles in its releases. Its signing
				key is pinned the first time it's fetched.
			</Dialog.Description>
		</Dialog.Header>
		<form class="grid gap-4" onsubmit={submit}>
			{#if error}
				<Alert.Root variant="destructive"><Alert.Description>{error}</Alert.Description></Alert.Root>
			{/if}
			<div class="grid gap-2">
				<Label for="repo">Repository</Label>
				<Input id="repo" {...identifier} placeholder="owner/name or https://github.com/owner/name" required bind:value={repo} />
			</div>
			<div class="grid gap-2">
				<Label for="name">Name <span class="text-muted-foreground">(optional)</span></Label>
				<Input id="name" bind:value={name} />
			</div>
			<div class="flex items-center gap-3">
				<Switch id="prerelease" bind:checked={prerelease} />
				<Label for="prerelease">Use pre-releases</Label>
			</div>
			<Dialog.Footer>
				<Button type="submit" disabled={busy}>Add source</Button>
			</Dialog.Footer>
		</form>
	</Dialog.Content>
</Dialog.Root>
