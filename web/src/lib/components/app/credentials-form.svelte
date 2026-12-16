<script lang="ts">
	import * as Field from '#lib/components/ui/field/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Checkbox } from '#lib/components/ui/checkbox/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import * as Alert from '#lib/components/ui/alert/index.js';
	import { identifier } from '#lib/forms.js';
	import type { Credentials } from '#lib/api/gen/Credentials.js';

	let {
		submitLabel,
		newPassword = false,
		onsubmit
	}: {
		submitLabel: string;
		/** Choosing a password (setup) rather than signing in: the browser can suggest a strong one. */
		newPassword?: boolean;
		onsubmit: (c: Credentials) => Promise<void>;
	} = $props();

	let username = $state('admin');
	let password = $state('');
	let showPassword = $state(false);
	let error = $state<string | null>(null);
	let busy = $state(false);

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		error = null;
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

<form class="grid gap-4" method="POST" onsubmit={submit}>
	{#if error}
		<Alert.Root variant="destructive">
			<Alert.Description>{error}</Alert.Description>
		</Alert.Root>
	{/if}
	<Field.Field>
		<Label for="username">Username</Label>
		<Input
			id="username"
			name="username"
			autocomplete="username"
			enterkeyhint="next"
			required
			{...identifier}
			bind:value={username}
		/>
	</Field.Field>
	<Field.Field>
		<Label for="password">Password</Label>
		<Input
			id="password"
			name="password"
			type={showPassword ? 'text' : 'password'}
			autocomplete={newPassword ? 'new-password' : 'current-password'}
			enterkeyhint="done"
			required
			minlength={newPassword ? 8 : undefined}
			aria-describedby={newPassword ? 'password-hint' : undefined}
			{...identifier}
			bind:value={password}
		/>
		{#if newPassword}
			<Field.Description id="password-hint">At least 8 characters.</Field.Description>
		{/if}
		<div class="flex items-center gap-2">
			<Checkbox id="show-password" bind:checked={showPassword} />
			<Label for="show-password" class="font-normal">Show password</Label>
		</div>
	</Field.Field>
	<Button type="submit" disabled={busy}>{submitLabel}</Button>
</form>
