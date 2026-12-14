<script lang="ts">
	import * as Card from '#lib/components/ui/card/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import { api, saveFile } from '#lib/api/client.js';
	import { withToast } from '#lib/toast.js';
	import DatabaseBackup from '@lucide/svelte/icons/database-backup';

	let { onbackup }: { onbackup?: () => void } = $props();

	let passphrase = $state('');
	let confirm = $state('');
	let busy = $state(false);
	const mismatch = $derived(confirm.length > 0 && confirm !== passphrase);

	async function backup(e: SubmitEvent) {
		e.preventDefault();
		if (passphrase !== confirm) return;
		busy = true;
		const blob = await withToast(() => api().backup(passphrase), 'Backup downloaded');
		if (blob) {
			saveFile(blob, `supermorph-backup-${new Date().toISOString().slice(0, 10)}.zip`);
			passphrase = confirm = '';
			onbackup?.();
		}
		busy = false;
	}
</script>

<Card.Root>
	<Card.Header>
		<Card.Title class="flex items-center gap-2"><DatabaseBackup class="size-4" /> Backup</Card.Title>
		<Card.Description>
			Everything needed to set this server up again: apps, profiles, patch choices, sources and their bundles,
			uploaded option files, the signing keys and the Google Play account. APKs and build files are left out; they
			are downloaded and built again. Restore it on the setup page of a new server.
		</Card.Description>
	</Card.Header>
	<Card.Content>
		<form class="grid gap-4" onsubmit={backup}>
			<p class="text-muted-foreground text-sm">
				The zip is encrypted with this passphrase (AES-256). Without it the backup can't be restored, and nobody
				holding the file can read your keys.
			</p>
			<div class="grid gap-2 sm:grid-cols-2">
				<div class="grid gap-2">
					<Label for="bk-pass">Passphrase</Label>
					<Input id="bk-pass" type="password" autocomplete="new-password" minlength={8} required bind:value={passphrase} />
				</div>
				<div class="grid gap-2">
					<Label for="bk-confirm">Again</Label>
					<Input
						id="bk-confirm"
						type="password"
						autocomplete="new-password"
						required
						aria-invalid={mismatch}
						bind:value={confirm}
					/>
				</div>
			</div>
			{#if mismatch}<p class="text-destructive text-sm">The passphrases differ.</p>{/if}
			<div>
				<Button type="submit" disabled={busy || passphrase.length < 8 || passphrase !== confirm}>
					{busy ? 'Making the backup…' : 'Download backup'}
				</Button>
			</div>
		</form>
	</Card.Content>
</Card.Root>
