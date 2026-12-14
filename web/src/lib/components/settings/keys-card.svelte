<script lang="ts">
	import { identifier } from '#lib/forms.js';
	import * as Card from '#lib/components/ui/card/index.js';
	import * as Dialog from '#lib/components/ui/dialog/index.js';
	import * as Alert from '#lib/components/ui/alert/index.js';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import { api, saveFile, type KeyPurpose } from '#lib/api/client.js';
	import { withToast } from '#lib/toast.js';
	import { timeAgo } from '#lib/format.js';
	import type { KeystoreStatus } from '#lib/api/gen/KeystoreStatus.js';
	import type { KeystoreSecret } from '#lib/api/gen/KeystoreSecret.js';
	import KeyRound from '@lucide/svelte/icons/key-round';
	import TriangleAlert from '@lucide/svelte/icons/triangle-alert';

	let { keystore = $bindable() }: { keystore: KeystoreStatus } = $props();

	const keys: { purpose: KeyPurpose; title: string; about: string; replacing: string; missing: string }[] = [
		{
			purpose: 'apk',
			title: 'APK signing key',
			about: 'Signs every patched APK. Android installs an update only if it is signed with the same key.',
			replacing:
				'Apps installed from earlier builds will refuse updates signed with another key: they must be uninstalled (losing their data) and installed again. Only replace it to bring back a key you used before.',
			missing: 'Made by the first build, unless you upload one.'
		},
		{
			purpose: 'fdroid',
			title: 'F-Droid repo key',
			about: 'Signs the F-Droid repo index. Its fingerprint is how phones know the repo is yours.',
			replacing:
				'The repo fingerprint changes: phones that added the repo will reject it until it is removed and added again.',
			missing: 'Made when the repo is first opened, unless you upload one.'
		}
	];

	let secrets = $state<Partial<Record<KeyPurpose, KeystoreSecret>>>({});
	let replacing = $state<(typeof keys)[number] | null>(null);
	let file = $state<FileList>();
	let password = $state('');
	let keyPassword = $state('');
	let alias = $state('');
	let busy = $state(false);

	async function refresh() {
		const k = await withToast(() => api().keystore());
		if (k) keystore = k;
	}

	async function reveal(purpose: KeyPurpose) {
		const s = await withToast(() => api().keystoreSecret(purpose));
		if (s) secrets[purpose] = s;
	}

	async function download(purpose: KeyPurpose) {
		const blob = await withToast(() => api().keystoreFile(purpose));
		if (!blob) return;
		saveFile(blob, `supermorph-${purpose}.keystore`);
		// The download marked it backed up.
		await refresh();
	}

	function openReplace(k: (typeof keys)[number]) {
		replacing = k;
		file = undefined;
		password = keyPassword = alias = '';
	}

	async function upload(e: SubmitEvent) {
		e.preventDefault();
		const f = file?.[0];
		if (!replacing || !f) return;
		const form = new FormData();
		form.append('file', f);
		form.append('password', password);
		if (keyPassword) form.append('key_password', keyPassword);
		if (alias) form.append('alias', alias);
		busy = true;
		const purpose = replacing.purpose;
		const view = await withToast(() => api().uploadKeystore(purpose, form), 'Key replaced');
		if (view) {
			keystore[purpose] = view;
			delete secrets[purpose];
			replacing = null;
		}
		busy = false;
	}
</script>

<Card.Root id="keys">
	<Card.Header>
		<Card.Title class="flex items-center gap-2"><KeyRound class="size-4" /> Signing keys</Card.Title>
		<Card.Description>
			Keep a copy of both: without them a new server can't update the apps on your phones. A backup holds them too.
		</Card.Description>
	</Card.Header>
	<Card.Content class="grid gap-6 text-sm">
		{#each keys as k (k.purpose)}
			{@const view = keystore[k.purpose]}
			<div class="grid gap-2">
				<div class="flex flex-wrap items-center gap-2">
					<span class="font-medium">{k.title}</span>
					{#if view && view.backed_up_at === null}
						<Badge variant="destructive">Not backed up</Badge>
					{/if}
				</div>
				<p class="text-muted-foreground">{k.about}</p>
				{#if view}
					<div class="text-muted-foreground">
						Alias {view.alias}, since {timeAgo(view.created_at)}{#if view.backed_up_at !== null}, backed up {timeAgo(
								view.backed_up_at
							)}{/if}
					</div>
					<div class="font-mono text-xs break-all">SHA-256 {view.certificate_sha256}</div>
					{#if secrets[k.purpose]}
						{@const s = secrets[k.purpose]}
						<div class="bg-muted grid gap-1 rounded-md p-3 font-mono text-xs break-all">
							<div>Alias: {s?.alias}</div>
							<div>Keystore password: {s?.password}</div>
							{#if s?.key_password}<div>Key password: {s.key_password}</div>{/if}
						</div>
					{/if}
				{:else}
					<p class="text-muted-foreground">{k.missing}</p>
				{/if}
				<div class="flex flex-wrap gap-2">
					{#if view}
						<Button variant="outline" size="sm" onclick={() => download(k.purpose)}>Download keystore</Button>
						{#if !secrets[k.purpose]}
							<Button variant="outline" size="sm" onclick={() => reveal(k.purpose)}>Show password</Button>
						{/if}
					{/if}
					<Button variant="outline" size="sm" onclick={() => openReplace(k)}>
						{view ? 'Replace…' : 'Upload…'}
					</Button>
				</div>
			</div>
		{/each}
	</Card.Content>
</Card.Root>

<Dialog.Root open={replacing !== null} onOpenChange={(o) => !o && (replacing = null)}>
	<Dialog.Content class="sm:max-w-lg">
		<Dialog.Header>
			<Dialog.Title>{keystore[replacing?.purpose ?? 'apk'] ? 'Replace' : 'Upload'} the {replacing?.title}</Dialog.Title>
			<Dialog.Description>A PKCS12, JKS or BKS keystore. It is checked by signing with it first.</Dialog.Description>
		</Dialog.Header>
		<form class="grid gap-4" onsubmit={upload}>
			{#if replacing && keystore[replacing.purpose]}
				<Alert.Root variant="destructive">
					<TriangleAlert class="size-4" />
					<Alert.Description>{replacing.replacing}</Alert.Description>
				</Alert.Root>
			{/if}
			<div class="grid gap-2">
				<Label for="ks-file">Keystore</Label>
				<Input id="ks-file" type="file" required bind:files={file} />
			</div>
			<div class="grid gap-2">
				<Label for="ks-password">Keystore password</Label>
				<Input id="ks-password" type="password" autocomplete="off" required bind:value={password} />
			</div>
			<div class="grid gap-2">
				<Label for="ks-alias">Alias</Label>
				<Input id="ks-alias" autocomplete="off" {...identifier} placeholder="The keystore's only key" bind:value={alias} />
			</div>
			<div class="grid gap-2">
				<Label for="ks-keypass">Key password</Label>
				<Input
					id="ks-keypass"
					type="password"
					autocomplete="off"
					placeholder="Same as the keystore's"
					bind:value={keyPassword}
				/>
			</div>
			<Dialog.Footer>
				<Button variant="outline" type="button" onclick={() => (replacing = null)}>Cancel</Button>
				<Button type="submit" variant={replacing && keystore[replacing.purpose] ? 'destructive' : 'default'} disabled={busy}>
					{busy ? 'Checking…' : replacing && keystore[replacing.purpose] ? 'Replace the key' : 'Upload'}
				</Button>
			</Dialog.Footer>
		</form>
	</Dialog.Content>
</Dialog.Root>
