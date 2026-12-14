<script lang="ts">
	import * as Dialog from '#lib/components/ui/dialog/index.js';
	import * as Alert from '#lib/components/ui/alert/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import { api, errorMessage } from '#lib/api/client.js';
	import type { ProfileView } from '#lib/api/gen/ProfileView.js';
	import Plus from '@lucide/svelte/icons/plus';

	let {
		appId,
		profiles,
		onadded
	}: { appId: number; profiles: ProfileView[]; onadded: (p: ProfileView) => void } = $props();

	let open = $state(false);
	let name = $state('');
	let copyFrom = $state<string>('');
	let busy = $state(false);
	let error = $state<string | null>(null);

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		try {
			const p = await api().createProfile(appId, { name, copy_from: copyFrom ? Number(copyFrom) : undefined });
			open = false;
			name = copyFrom = '';
			onadded(p);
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
			<Button {...props} variant="outline" size="sm"><Plus data-icon="inline-start" /> New profile</Button>
		{/snippet}
	</Dialog.Trigger>
	<Dialog.Content class="sm:max-w-md">
		<Dialog.Header>
			<Dialog.Title>New profile</Dialog.Title>
			<Dialog.Description>
				Another build of this app, e.g. one with different patches, or a smaller arm64-only APK.
			</Dialog.Description>
		</Dialog.Header>
		<form class="grid gap-4" onsubmit={submit}>
			{#if error}
				<Alert.Root variant="destructive"><Alert.Description>{error}</Alert.Description></Alert.Root>
			{/if}
			<div class="grid gap-2">
				<Label for="profile-name">Name</Label>
				<Input id="profile-name" required maxlength={100} bind:value={name} />
			</div>
			<div class="grid gap-2">
				<Label for="copy-from">Start from</Label>
				<select
					id="copy-from"
					bind:value={copyFrom}
					class="border-input bg-background h-9 rounded-md border px-3 text-sm shadow-xs"
				>
					<option value="">Default patches and settings</option>
					{#each profiles as p (p.id)}<option value={String(p.id)}>A copy of {p.name}</option>{/each}
				</select>
			</div>
			<Dialog.Footer>
				<Button type="submit" disabled={busy}>Create profile</Button>
			</Dialog.Footer>
		</form>
	</Dialog.Content>
</Dialog.Root>
