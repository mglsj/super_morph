<script lang="ts">
	import { identifier } from '#lib/forms.js';
	import * as Card from '#lib/components/ui/card/index.js';
	import * as RadioGroup from '#lib/components/ui/radio-group/index.js';
	import { Checkbox } from '#lib/components/ui/checkbox/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import { Switch } from '#lib/components/ui/switch/index.js';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { api } from '#lib/api/client.js';
	import { withToast } from '#lib/toast.js';
	import type { Abi } from '#lib/api/gen/Abi.js';
	import type { ProfileSelection } from '#lib/api/gen/ProfileSelection.js';
	import type { ProfileUpdate } from '#lib/api/gen/ProfileUpdate.js';
	import type { ProfileView } from '#lib/api/gen/ProfileView.js';
	import type { SourceView } from '#lib/api/gen/SourceView.js';

	let {
		selection,
		sources,
		onchange
	}: { selection: ProfileSelection; sources: SourceView[]; onchange: (p: ProfileView) => void } = $props();

	const profile = $derived(selection.profile);
	const ABIS: { abi: Abi; note: string }[] = [
		{ abi: 'arm64-v8a', note: 'Most phones' },
		{ abi: 'armeabi-v7a', note: 'Older 32-bit phones' },
		{ abi: 'x86_64', note: 'Emulators, Chromebooks' },
		{ abi: 'x86', note: 'Old emulators' }
	];

	let pinnedText = $derived(profile.pinned_version ?? selection.recommended_version ?? '');

	async function save(u: ProfileUpdate) {
		const updated = await withToast(() => api().updateProfile(profile.id, u));
		if (updated) onchange(updated);
	}

	function setMode(mode: string) {
		if (mode === 'pinned') {
			const v = pinnedText.trim();
			if (v) save({ version_mode: 'pinned', pinned_version: v });
			else save({ version_mode: 'pinned' }); // shows "choose the version to pin"
		} else {
			save({ version_mode: 'recommended' });
		}
	}

	function savePinned() {
		const v = pinnedText.trim();
		if (v && v !== profile.pinned_version) save({ version_mode: 'pinned', pinned_version: v });
	}

	function toggleAbi(abi: Abi, on: boolean) {
		const abis = on ? [...profile.abis, abi] : profile.abis.filter((a) => a !== abi);
		save({ abis: ABIS.map((a) => a.abi).filter((a) => abis.includes(a)) });
	}

	function toggleSource(id: number, on: boolean) {
		save({ source_ids: on ? [...profile.source_ids, id] : profile.source_ids.filter((s) => s !== id) });
	}
</script>

<div class="grid gap-4 lg:grid-cols-2">
	<Card.Root>
		<Card.Header>
			<Card.Title>App version</Card.Title>
			<Card.Description>Which version of the app builds patch.</Card.Description>
		</Card.Header>
		<Card.Content class="grid gap-4">
			<RadioGroup.Root value={profile.version_mode} onValueChange={setMode} class="grid gap-3">
				<div class="flex items-start gap-3">
					<RadioGroup.Item value="recommended" id="vm-rec-{profile.id}" class="mt-0.5" />
					<Label for="vm-rec-{profile.id}" class="grid gap-1 font-normal">
						<span class="font-medium">Recommended</span>
						<span class="text-muted-foreground text-sm">
							{selection.recommended_version
								? selection.target_version && selection.target_version !== selection.recommended_version
									? `The bundle recommends ${selection.recommended_version}, which no store offers yet, so ${selection.target_version} (the best version that can be had) is built.`
									: `Currently ${selection.recommended_version}. Follows the patch bundle when it moves on.`
								: 'The patches work with any version, so the newest available one is used.'}
						</span>
					</Label>
				</div>
				<div class="flex items-start gap-3">
					<RadioGroup.Item value="pinned" id="vm-pin-{profile.id}" class="mt-0.5" />
					<Label for="vm-pin-{profile.id}" class="grid gap-1 font-normal">
						<span class="font-medium">Pinned</span>
						<span class="text-muted-foreground text-sm">Always this version, until you change it.</span>
					</Label>
				</div>
			</RadioGroup.Root>
			{#if profile.version_mode === 'pinned'}
				<div class="grid gap-2 pl-7">
					<Input
						list="versions-{profile.id}"
						{...identifier}
						bind:value={pinnedText}
						onchange={savePinned}
						placeholder="e.g. 20.1.0"
						class="max-w-48"
					/>
					<datalist id="versions-{profile.id}">
						{#each selection.versions as v (v.version)}
							<option value={v.version}>{v.patch_count} patches{v.experimental ? ', experimental' : ''}</option>
						{/each}
					</datalist>
				</div>
			{/if}
			<div class="grid gap-3 border-t pt-4">
				<div class="flex items-center justify-between gap-4">
					<Label for="exp-{profile.id}" class="grid gap-1 font-normal">
						<span class="font-medium">Allow experimental versions</span>
						<span class="text-muted-foreground text-sm">Versions the bundle marks as experimental.</span>
					</Label>
					<Switch
						id="exp-{profile.id}"
						checked={profile.allow_experimental}
						onCheckedChange={(v) => save({ allow_experimental: v })}
					/>
				</div>
				<div class="flex items-center justify-between gap-4">
					<Label for="force-{profile.id}" class="grid gap-1 font-normal">
						<span class="font-medium">Force unsupported versions</span>
						<span class="text-muted-foreground text-sm">
							Patch even if no patch lists the version. Builds may fail or crash.
						</span>
					</Label>
					<Switch
						id="force-{profile.id}"
						checked={profile.allow_force}
						onCheckedChange={(v) => save({ allow_force: v })}
					/>
				</div>
			</div>
		</Card.Content>
	</Card.Root>

	<div class="grid content-start gap-4">
		<Card.Root>
			<Card.Header>
				<Card.Title>Architectures</Card.Title>
				<Card.Description>Native libraries kept in the APK. Fewer means a smaller download.</Card.Description>
			</Card.Header>
			<Card.Content class="grid gap-3 sm:grid-cols-2">
				{#each ABIS as { abi, note } (abi)}
					{@const on = profile.abis.includes(abi)}
					<div class="flex items-start gap-3">
						<Checkbox
							id="abi-{abi}-{profile.id}"
							checked={on}
							disabled={on && profile.abis.length === 1}
							onCheckedChange={(v) => toggleAbi(abi, v)}
							class="mt-0.5"
						/>
						<Label for="abi-{abi}-{profile.id}" class="grid gap-0.5 font-normal">
							<span class="font-mono text-sm">{abi}</span>
							<span class="text-muted-foreground text-xs">{note}</span>
						</Label>
					</div>
				{/each}
			</Card.Content>
		</Card.Root>

		<Card.Root>
			<Card.Header>
				<Card.Title>Patch sources</Card.Title>
				<Card.Description>Bundles this profile takes patches from.</Card.Description>
			</Card.Header>
			<Card.Content class="grid gap-3">
				{#each sources as s (s.id)}
					<div class="flex items-center gap-3">
						<Checkbox
							id="src-{s.id}-{profile.id}"
							checked={profile.source_ids.includes(s.id)}
							onCheckedChange={(v) => toggleSource(s.id, v)}
						/>
						<Label for="src-{s.id}-{profile.id}" class="flex flex-1 items-center gap-2 font-normal">
							{s.name}
							<span class="text-muted-foreground text-xs">{s.repo}</span>
							{#if !s.enabled}<Badge variant="outline">Disabled</Badge>{/if}
							{#if !s.pinned_tag}<Badge variant="outline">Not downloaded</Badge>{/if}
						</Label>
					</div>
				{/each}
			</Card.Content>
		</Card.Root>
	</div>
</div>
