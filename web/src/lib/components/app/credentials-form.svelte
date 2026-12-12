<script lang="ts">
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import * as Alert from '#lib/components/ui/alert/index.js';
	import type { Credentials } from '#lib/api/gen/Credentials.js';

	let {
		submitLabel,
		confirmPassword = false,
		onsubmit
	}: {
		submitLabel: string;
		confirmPassword?: boolean;
		onsubmit: (c: Credentials) => Promise<void>;
	} = $props();

	let username = $state('admin');
	let password = $state('');
	let confirm = $state('');
	let error = $state<string | null>(null);
	let busy = $state(false);

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		error = null;
		if (confirmPassword && password !== confirm) {
			error = 'Passwords do not match.';
			return;
		}
		busy = true;
		try {
			await onsubmit({ username, password });
		} catch (err) {
			error = err instanceof Error ? err.message : String(err);
		} finally {
			busy = false;
		}
	}
</script>

<form class="grid gap-4" onsubmit={submit}>
	{#if error}
		<Alert.Root variant="destructive">
			<Alert.Description>{error}</Alert.Description>
		</Alert.Root>
	{/if}
	<div class="grid gap-2">
		<Label for="username">Username</Label>
		<Input id="username" autocomplete="username" required bind:value={username} />
	</div>
	<div class="grid gap-2">
		<Label for="password">Password</Label>
		<Input
			id="password"
			type="password"
			autocomplete={confirmPassword ? 'new-password' : 'current-password'}
			required
			minlength={confirmPassword ? 8 : undefined}
			bind:value={password}
		/>
	</div>
	{#if confirmPassword}
		<div class="grid gap-2">
			<Label for="confirm">Confirm password</Label>
			<Input id="confirm" type="password" autocomplete="new-password" required bind:value={confirm} />
		</div>
	{/if}
	<Button type="submit" disabled={busy}>{submitLabel}</Button>
</form>
