<script lang="ts">
	import { goto } from '$app/navigation';
	import * as Card from '#lib/components/ui/card/index.js';
	import CredentialsForm from '#lib/components/app/credentials-form.svelte';
	import { api } from '#lib/api/client.js';
	import type { Credentials } from '#lib/api/gen/Credentials.js';

	async function setup(c: Credentials) {
		await api().setup(c);
		await goto('/');
	}
</script>

<Card.Root>
	<Card.Header>
		<Card.Title class="text-xl">Welcome to SuperMorph</Card.Title>
		<Card.Description>Create the admin account. You'll use it to manage apps, patches and builds.</Card.Description>
	</Card.Header>
	<Card.Content>
		<CredentialsForm submitLabel="Create admin account" confirmPassword onsubmit={setup} />
	</Card.Content>
</Card.Root>
