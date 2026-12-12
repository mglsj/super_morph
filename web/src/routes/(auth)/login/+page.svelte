<script lang="ts">
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import * as Card from '#lib/components/ui/card/index.js';
	import CredentialsForm from '#lib/components/app/credentials-form.svelte';
	import { api, ApiError } from '#lib/api/client.js';
	import type { Credentials } from '#lib/api/gen/Credentials.js';

	/** Only same-origin paths: no `//host` or `/\host` tricks. */
	const safeNext = (next: string | null) => (next && /^\/(?![/\\])/.test(next) ? next : '/');

	async function login(c: Credentials) {
		try {
			await api().login(c);
		} catch (e: unknown) {
			if (e instanceof ApiError && e.status === 401) throw new Error('Wrong username or password.');
			throw e;
		}
		await goto(safeNext(page.url.searchParams.get('next')));
	}
</script>

<Card.Root>
	<Card.Header>
		<Card.Title class="text-xl">SuperMorph</Card.Title>
		<Card.Description>Sign in to manage your patched apps.</Card.Description>
	</Card.Header>
	<Card.Content>
		<CredentialsForm submitLabel="Sign in" onsubmit={login} />
	</Card.Content>
</Card.Root>
