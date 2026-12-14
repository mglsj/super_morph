<script lang="ts">
	import * as Card from '#lib/components/ui/card/index.js';
	import * as RadioGroup from '#lib/components/ui/radio-group/index.js';
	import * as Alert from '#lib/components/ui/alert/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import ConfirmDialog from '#lib/components/app/confirm-dialog.svelte';
	import { api } from '#lib/api/client.js';
	import { withToast } from '#lib/toast.js';
	import { plural, timeAgo } from '#lib/format.js';
	import { STORE_LABELS, apkMirrorUrl } from '#lib/stores.js';
	import type { AppView } from '#lib/api/gen/AppView.js';
	import type { AppVersions } from '#lib/api/gen/AppVersions.js';
	import type { ApkSource } from '#lib/api/gen/ApkSource.js';
	import RefreshCw from '@lucide/svelte/icons/refresh-cw';
	import KeyRound from '@lucide/svelte/icons/key-round';
	import TriangleAlert from '@lucide/svelte/icons/triangle-alert';
	import ExternalLink from '@lucide/svelte/icons/external-link';

	let {
		app = $bindable(),
		versions = $bindable(),
		targets
	}: {
		app: AppView;
		versions: AppVersions;
		/** Versions the app's profiles build. */
		targets: string[];
	} = $props();

	const SOURCES: { value: ApkSource; title: string; description: string }[] = [
		{ value: 'upload', title: 'Uploads only', description: 'You upload every version.' },
		{
			value: 'auto',
			title: 'Google Play, then APKPure',
			description: 'Play when it has the version, otherwise APKPure.'
		},
		{
			value: 'play',
			title: 'Google Play',
			description: 'Only the latest version. Needs an account (Settings).'
		},
		{ value: 'apkpure', title: 'APKPure', description: 'Older versions too. An unofficial mirror.' }
	];

	let checking = $state(false);
	let showAll = $state(false);
	let forgetOpen = $state(false);
	let busy = $state(false);

	const usesStores = $derived(app.apk_source !== 'upload');
	const relevant = $derived(
		versions.versions.filter((v) => v.patch_count > 0 || v.stored || targets.includes(v.version))
	);
	const shown = $derived(showAll ? versions.versions : relevant);
	/**
	 * The version to look for on APKMirror: the bundle's recommended one while it isn't
	 * stored (it's the one worth getting), else the target when all profiles share one.
	 */
	const recommended = $derived(versions.versions.find((v) => v.recommended && !v.stored)?.version ?? null);
	const mirrorVersion = $derived(recommended ?? (targets.length === 1 ? targets[0] : null));

	async function setSource(value: string) {
		const updated = await withToast(() => api().updateApp(app.id, { apk_source: value as ApkSource }));
		if (!updated) return;
		app = updated;
		if (usesStores) await check();
		else versions = (await withToast(() => api().appVersions(app.id))) ?? versions;
	}

	async function check() {
		checking = true;
		const v = await withToast(() => api().checkApp(app.id));
		if (v) {
			versions = v;
			app.checked_at = v.checked_at;
			app.check_error = v.check_error;
		}
		checking = false;
	}

	async function forget() {
		busy = true;
		const updated = await withToast(() => api().clearSigner(app.id), 'Signing key forgotten');
		if (updated) {
			app = updated;
			forgetOpen = false;
		}
		busy = false;
	}
</script>

<Card.Root>
	<Card.Header>
		<Card.Title>APK source</Card.Title>
		<Card.Description>
			Where builds get the original app. A stored APK of the right version is always used first; downloads are
			kept with the uploads.
		</Card.Description>
		{#if usesStores}
			<Card.Action>
				<Button variant="outline" disabled={checking} onclick={check}>
					<RefreshCw class={[checking && 'animate-spin']} data-icon="inline-start" /> Check now
				</Button>
			</Card.Action>
		{/if}
	</Card.Header>
	<Card.Content class="grid gap-5">
		<RadioGroup.Root value={app.apk_source} onValueChange={setSource} class="grid gap-3 sm:grid-cols-2">
			{#each SOURCES as s (s.value)}
				<div class="flex items-start gap-3">
					<RadioGroup.Item value={s.value} id="src-{s.value}" class="mt-0.5" />
					<Label for="src-{s.value}" class="grid gap-1 font-normal">
						<span class="font-medium">{s.title}</span>
						<span class="text-muted-foreground text-sm">{s.description}</span>
					</Label>
				</div>
			{/each}
		</RadioGroup.Root>

		<!-- Not a source builds download from: for getting an APK to upload, as in the Morphe app. -->
		<div class="text-muted-foreground flex flex-wrap items-center justify-between gap-2 text-sm">
			<span>Need an APK to upload?</span>
			<Button
				variant="outline"
				size="sm"
				href={apkMirrorUrl(app.package_name, mirrorVersion)}
				target="_blank"
				rel="noopener noreferrer"
			>
				{#if !mirrorVersion}
					Find on APKMirror
				{:else if mirrorVersion === recommended}
					Find recommended {mirrorVersion} on APKMirror
				{:else}
					Find {mirrorVersion} on APKMirror
				{/if}
				<ExternalLink data-icon="inline-end" />
			</Button>
		</div>

		{#if usesStores && app.check_error}
			<Alert.Root variant="destructive">
				<TriangleAlert />
				<Alert.Title>The last check failed</Alert.Title>
				<Alert.Description>{app.check_error}</Alert.Description>
			</Alert.Root>
		{/if}

		<div class="flex flex-wrap items-center gap-3 border-t pt-4 text-sm">
			<KeyRound class="text-muted-foreground size-4" />
			<div class="min-w-0 flex-1">
				<div class="font-medium">Signing key</div>
				{#if app.signer_sha256}
					<div class="text-muted-foreground truncate font-mono text-xs [contain:inline-size]" title={app.signer_sha256}>
						SHA-256 {app.signer_sha256}
					</div>
				{:else}
					<div class="text-muted-foreground">Not known yet: the first APK added sets it.</div>
				{/if}
			</div>
			{#if app.signer_sha256}
				<Button variant="ghost" size="sm" onclick={() => (forgetOpen = true)}>Forget</Button>
			{/if}
		</div>

		<div class="grid gap-2 border-t pt-4">
			<div class="flex flex-wrap items-baseline justify-between gap-2">
				<div class="text-sm font-medium">Versions</div>
				<div class="text-muted-foreground text-xs">
					{#if usesStores}
						{app.checked_at ? `Stores checked ${timeAgo(app.checked_at)}` : 'Stores not checked yet'}
					{:else}
						Supported by the patches, and uploaded
					{/if}
				</div>
			</div>
			{#if shown.length === 0}
				<p class="text-muted-foreground text-sm">The patches don't name versions of this app.</p>
			{:else}
				<div class="divide-y rounded-lg border">
					{#each shown as v (v.version)}
						<div class="flex flex-wrap items-center gap-2 px-4 py-2 text-sm">
							<span class="font-medium tabular-nums">{v.version}</span>
							{#if targets.includes(v.version)}<Badge variant="secondary">target</Badge>{/if}
							{#if v.recommended}<Badge variant="outline">recommended</Badge>{/if}
							{#if v.experimental}<Badge variant="outline">experimental</Badge>{/if}
							<span class="text-muted-foreground text-xs">
								{v.patch_count ? plural(v.patch_count, 'patch', 'patches') : 'no patches'}
							</span>
							<span class="flex-1"></span>
							{#if v.stored}<Badge variant="secondary">stored</Badge>{/if}
							{#each v.stores as store (store)}<Badge variant="outline">{STORE_LABELS[store]}</Badge>{/each}
							{#if !v.stored && v.stores.length === 0}
								<span class="text-muted-foreground ml-auto flex shrink-0 items-center gap-1 text-xs">
									not available ·
									<Button
										variant="ghost"
										size="xs"
										class="-mr-2"
										href={apkMirrorUrl(app.package_name, v.version)}
										target="_blank"
										rel="noopener noreferrer"
										aria-label="Find {v.version} on APKMirror"
									>
										APKMirror <ExternalLink data-icon="inline-end" />
									</Button>
								</span>
							{/if}
						</div>
					{/each}
				</div>
			{/if}
			{#if versions.versions.length > relevant.length}
				<Button variant="link" size="sm" class="w-fit px-0" onclick={() => (showAll = !showAll)}>
					{showAll ? 'Show only supported versions' : `Show all ${versions.versions.length} versions`}
				</Button>
			{/if}
		</div>
	</Card.Content>
</Card.Root>

<ConfirmDialog
	bind:open={forgetOpen}
	title="Forget the signing key?"
	description="The next APK added sets a new one. Only do this when the developer really changed keys: until then, an APK signed by anyone else is refused."
	confirm="Forget key"
	destructive
	{busy}
	onconfirm={forget}
/>
