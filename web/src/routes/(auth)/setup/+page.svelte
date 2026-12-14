<script lang="ts">
	import { goto } from '$app/navigation';
	import * as Card from '#lib/components/ui/card/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import CredentialsForm from '#lib/components/app/credentials-form.svelte';
	import { api } from '#lib/api/client.js';
	import { withToast } from '#lib/toast.js';
	import type { Credentials } from '#lib/api/gen/Credentials.js';

	async function setup(c: Credentials) {
		await api().setup(c);
		await goto('/');
	}

	let file = $state<FileList>();
	let passphrase = $state('');
	let restoring = $state(false);

	async function restore(e: SubmitEvent) {
		e.preventDefault();
		const f = file?.[0];
		if (!f) return;
		const form = new FormData();
		form.append('passphrase', passphrase);
		form.append('file', f);
		restoring = true;
		const ok = await withToast(() => api().restore(form), 'Restored: sign in with the backup\'s admin account');
		restoring = false;
		if (ok) await goto('/login');
	}
</script>

<div class="grid gap-6">
	<Card.Root>
		<Card.Header>
			<Card.Title class="text-xl">Welcome to SuperMorph</Card.Title>
			<Card.Description>Create the admin account. You'll use it to manage apps, patches and builds.</Card.Description>
		</Card.Header>
		<Card.Content>
			<CredentialsForm submitLabel="Create admin account" confirmPassword onsubmit={setup} />
		</Card.Content>
	</Card.Root>

	<Card.Root>
		<Card.Header>
			<Card.Title>Restore a backup</Card.Title>
			<Card.Description>
				Moving from another SuperMorph server? Restore its backup instead: apps, profiles, signing keys and its admin
				account come back, and the apps are built again.
			</Card.Description>
		</Card.Header>
		<Card.Content>
			<form class="grid gap-4" onsubmit={restore}>
				<div class="grid gap-2">
					<Label for="backup-file">Backup</Label>
					<Input id="backup-file" type="file" accept=".zip" required bind:files={file} />
				</div>
				<div class="grid gap-2">
					<Label for="backup-pass">Passphrase</Label>
					<Input id="backup-pass" type="password" autocomplete="off" required bind:value={passphrase} />
				</div>
				<div>
					<Button type="submit" variant="outline" disabled={restoring}>
						{restoring ? 'Restoring…' : 'Restore'}
					</Button>
				</div>
			</form>
		</Card.Content>
	</Card.Root>
</div>
