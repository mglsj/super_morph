<script lang="ts">
	import * as Dialog from '#lib/components/ui/dialog/index.js';
	import * as Alert from '#lib/components/ui/alert/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import CopyButton from '#lib/components/app/copy-button.svelte';
	import { api } from '#lib/api/client.js';
	import { withToast } from '#lib/toast.js';
	import type { PlayToken } from '#lib/api/gen/PlayToken.js';
	import KeyRound from '@lucide/svelte/icons/key-round';
	import TriangleAlert from '@lucide/svelte/icons/triangle-alert';

	let open = $state(false);
	let loading = $state(false);
	/** Fetched only when asked for, and dropped when the dialog closes. */
	let token = $state<PlayToken | null>(null);

	async function show() {
		loading = true;
		token = (await withToast(() => api().exportPlay())) ?? null;
		loading = false;
	}
</script>

<Dialog.Root
	bind:open
	onOpenChange={(o) => {
		if (!o) token = null;
	}}
>
	<Dialog.Trigger>
		{#snippet child({ props })}
			<Button {...props} variant="outline"><KeyRound data-icon="inline-start" /> Export token</Button>
		{/snippet}
	</Dialog.Trigger>
	<Dialog.Content class="sm:max-w-lg">
		<Dialog.Header>
			<Dialog.Title>Export the Google Play token</Dialog.Title>
			<Dialog.Description>
				The lasting AAS token the server got for this account, for tools such as apkeep
				(<code>--aas-token</code>). It works without the password.
			</Dialog.Description>
		</Dialog.Header>
		<Alert.Root>
			<TriangleAlert />
			<Alert.Description>
				Anyone with it can use the account. Keep it private. Removing the account here doesn't revoke it;
				sign out of the account's other sessions in Google's security settings to do that.
			</Alert.Description>
		</Alert.Root>
		{#if token}
			<dl class="grid gap-3 text-sm">
				<div class="grid gap-1">
					<dt class="text-muted-foreground">Email</dt>
					<dd class="flex items-center gap-2">
						<span class="min-w-0 flex-1 truncate">{token.email}</span>
						<CopyButton text={() => token?.email ?? ''} title="Copy the email" variant="ghost" />
					</dd>
				</div>
				<div class="grid gap-1">
					<dt class="text-muted-foreground">AAS token</dt>
					<dd class="flex items-start gap-2">
						<code class="bg-muted min-w-0 flex-1 rounded-md p-2 font-mono text-xs break-all">{token.aas_token}</code>
						<CopyButton text={() => token?.aas_token ?? ''} title="Copy the token" />
					</dd>
				</div>
				<div class="grid gap-1">
					<dt class="text-muted-foreground">Device profile</dt>
					<dd>{token.device}</dd>
				</div>
			</dl>
		{:else}
			<Dialog.Footer>
				<Button onclick={show} disabled={loading}>{loading ? 'Loading…' : 'Show token'}</Button>
			</Dialog.Footer>
		{/if}
	</Dialog.Content>
</Dialog.Root>
