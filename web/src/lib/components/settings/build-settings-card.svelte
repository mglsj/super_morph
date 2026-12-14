<script lang="ts">
	import { identifier } from '#lib/forms.js';
	import * as Card from '#lib/components/ui/card/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import { api } from '#lib/api/client.js';
	import { withToast } from '#lib/toast.js';
	import type { BuildSettings } from '#lib/api/gen/BuildSettings.js';
	import Hammer from '@lucide/svelte/icons/hammer';

	let { saved }: { saved: BuildSettings } = $props();

	let current = $state<BuildSettings>() as BuildSettings;
	let form = $state<BuildSettings>() as BuildSettings;
	$effect.pre(() => {
		current = saved;
		form = { ...saved };
	});
	let saving = $state(false);
	const dirty = $derived(JSON.stringify(form) !== JSON.stringify(current));

	async function save(e: SubmitEvent) {
		e.preventDefault();
		saving = true;
		const s = await withToast(() => api().setBuildSettings(form), 'Saved');
		if (s) {
			current = s.builds;
			form = { ...s.builds };
		}
		saving = false;
	}
</script>

<Card.Root>
	<Card.Header>
		<Card.Title class="flex items-center gap-2"><Hammer class="size-4" /> Builds</Card.Title>
		<Card.Description>How much a build may use, and how many are kept.</Card.Description>
	</Card.Header>
	<Card.Content>
		<form class="grid gap-4" onsubmit={save}>
			<div class="flex items-center justify-between gap-4">
				<Label for="memory" class="grid gap-1 font-normal">
					<span class="font-medium">Java memory</span>
					<span class="text-muted-foreground text-sm">
						Heap for patching, like <code>2g</code> or <code>1536m</code>. Large apps such as YouTube need about 2g.
					</span>
				</Label>
				<Input id="memory" class="w-24" required {...identifier} bind:value={form.java_memory} />
			</div>
			<div class="flex items-center justify-between gap-4">
				<Label for="timeout" class="grid gap-1 font-normal">
					<span class="font-medium">Time limit</span>
					<span class="text-muted-foreground text-sm">A build running longer is stopped.</span>
				</Label>
				<div class="flex items-center gap-2">
					<Input id="timeout" type="number" min="1" max="1440" class="w-20" bind:value={form.timeout_minutes} />
					<span class="text-muted-foreground text-sm">minutes</span>
				</div>
			</div>
			<div class="flex items-center justify-between gap-4">
				<Label for="keep" class="grid gap-1 font-normal">
					<span class="font-medium">Builds kept per profile</span>
					<span class="text-muted-foreground text-sm">
						Older builds and downloaded APKs no build uses are deleted after each build. The latest successful
						build and the F-Droid repo's builds always stay. 0 keeps everything.
					</span>
				</Label>
				<Input id="keep" type="number" min="0" max="1000" class="w-20" bind:value={form.keep_builds} />
			</div>
			<div>
				<Button type="submit" disabled={!dirty || saving}>Save</Button>
			</div>
		</form>
	</Card.Content>
</Card.Root>
