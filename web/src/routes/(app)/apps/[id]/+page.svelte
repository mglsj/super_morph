<script lang="ts">
	import { goto } from '$app/navigation';
	import * as Tabs from '#lib/components/ui/tabs/index.js';
	import * as Card from '#lib/components/ui/card/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Switch } from '#lib/components/ui/switch/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import AppIcon from '#lib/components/apps/app-icon.svelte';
	import { appIconUrl } from '#lib/apps.js';
	import ProfileSettings from '#lib/components/apps/profile-settings.svelte';
	import NewProfileDialog from '#lib/components/apps/new-profile-dialog.svelte';
	import ConfirmDialog from '#lib/components/app/confirm-dialog.svelte';
	import ApkFiles from '#lib/components/apps/apk-files.svelte';
	import AppSource from '#lib/components/apps/app-source.svelte';
	import type { AppView } from '#lib/api/gen/AppView.js';
	import type { AppVersions } from '#lib/api/gen/AppVersions.js';
	import BuildList from '#lib/components/builds/build-list.svelte';
	import type { ApkFileView } from '#lib/api/gen/ApkFileView.js';
	import type { BuildView } from '#lib/api/gen/BuildView.js';
	import { api } from '#lib/api/client.js';
	import { withToast } from '#lib/toast.js';
	import { plural } from '#lib/format.js';
	import { selectionStats } from '#lib/selection.js';
	import { isActive } from '#lib/builds.js';
	import { _RECENT } from './+page.js';
	import type { ProfileView } from '#lib/api/gen/ProfileView.js';
	import type { ProfileSelection } from '#lib/api/gen/ProfileSelection.js';
	import ArrowLeft from '@lucide/svelte/icons/arrow-left';
	import Hammer from '@lucide/svelte/icons/hammer';
	import ListChecks from '@lucide/svelte/icons/list-checks';
	import Trash2 from '@lucide/svelte/icons/trash-2';
	import TriangleAlert from '@lucide/svelte/icons/triangle-alert';

	let { data } = $props();

	// Reset from `data` on navigation; reassigned as things change here.
	let selections = $derived<ProfileSelection[]>(data.selections);
	let apks = $derived<ApkFileView[]>(data.apks);
	let builds = $derived<BuildView[]>(data.builds);
	let app = $derived<AppView>(data.app);
	let versions = $derived<AppVersions>(data.versions);
	let tab = $derived(String(data.profileId ?? ''));
	const targets = $derived([
		...new Set(selections.map((s) => s.target_version).filter((v): v is string => v !== null))
	]);
	let starting = $state<number | null>(null);

	async function build(s: ProfileSelection) {
		starting = s.profile.id;
		const b = await withToast(() => api().startBuild(s.profile.id), 'Build queued');
		if (b) builds = [b, ...builds.filter((x) => x.id !== b.id)];
		starting = null;
	}

	let deleteApp = $state(false);
	let deleteProfile = $state<ProfileView | null>(null);
	let deleteProfileOpen = $state(false);
	let busy = $state(false);

	async function changed(p: ProfileView) {
		// Sources or version changes alter what the selector resolves.
		const fresh = await withToast(() => api().selection(p.id));
		if (fresh) selections = selections.map((s) => (s.profile.id === p.id ? fresh : s));
	}

	function selectTab(v: string) {
		tab = v;
		history.replaceState(history.state, '', `?profile=${v}`);
	}

	async function added(p: ProfileView) {
		await goto(`/apps/${data.app.id}?profile=${p.id}`, { invalidateAll: true });
	}

	async function removeProfile() {
		if (!deleteProfile) return;
		busy = true;
		if (await withToast(() => api().deleteProfile(deleteProfile!.id), 'Profile deleted')) {
			deleteProfileOpen = false;
			await goto(`/apps/${data.app.id}`, { invalidateAll: true });
		}
		busy = false;
	}

	async function removeApp() {
		busy = true;
		if (await withToast(() => api().deleteApp(data.app.id), `${data.app.name} removed`)) await goto('/apps');
		busy = false;
	}
</script>

<div class="mx-auto grid max-w-5xl gap-6">
	<a href="/apps" class="text-muted-foreground hover:text-foreground flex w-fit items-center gap-1 text-sm">
		<ArrowLeft class="size-4" /> Apps
	</a>

	<div class="flex flex-wrap items-center gap-4">
		<AppIcon name={data.app.name} color={data.app.icon_color} src={appIconUrl(data.app)} class="size-14 text-xl" />
		<div class="min-w-0 flex-1">
			<h1 class="text-2xl font-semibold tracking-tight">{data.app.name}</h1>
			<p class="text-muted-foreground mt-1 font-mono text-sm">{data.app.package_name}</p>
		</div>
		<ConfirmDialog
			bind:open={deleteApp}
			title="Remove {data.app.name}?"
			description="Its profiles, patch selections, uploaded APKs and option files, and builds are deleted."
			confirm="Remove app"
			destructive
			{busy}
			onconfirm={removeApp}
		/>
		<Button variant="ghost" size="sm" onclick={() => (deleteApp = true)}>
			<Trash2 data-icon="inline-start" /> Remove app
		</Button>
	</div>

	<Tabs.Root value={tab} onValueChange={selectTab}>
		<div class="flex flex-wrap items-center justify-between gap-3">
			<Tabs.List>
				{#each selections as s (s.profile.id)}
					<Tabs.Trigger value={String(s.profile.id)}>
						{s.profile.name}
						{#if !s.profile.enabled}<span class="text-muted-foreground text-xs">(off)</span>{/if}
					</Tabs.Trigger>
				{/each}
			</Tabs.List>
			<NewProfileDialog appId={data.app.id} profiles={selections.map((s) => s.profile)} onadded={added} />
		</div>

		{#each selections as s (s.profile.id)}
			{@const c = selectionStats(s)}
			<Tabs.Content value={String(s.profile.id)} class="mt-4 grid gap-4">
				<Card.Root>
					<Card.Content class="flex flex-wrap items-center gap-4">
						<div class="flex flex-1 items-center gap-3">
							<ListChecks class="text-muted-foreground size-5" />
							<div>
								<div class="font-medium">
									{c.selected} of {plural(c.total, 'patch', 'patches')}
									{#if c.changedOptions}<span class="text-muted-foreground font-normal">· {plural(c.changedOptions, 'option')} changed</span>{/if}
								</div>
								<div class="text-muted-foreground text-sm">
									Target version: {s.target_version ?? 'any'}
									{#if s.profile.version_mode === 'pinned'}<Badge variant="outline" class="ml-1">pinned</Badge>{/if}
								</div>
							</div>
						</div>
						{#if c.warnings}
							<Badge variant="outline" class="border-warning/40 text-warning">
								<TriangleAlert class="size-3" /> Needs review
							</Badge>
						{/if}
						<Button variant="outline" href="/apps/{data.app.id}/profiles/{s.profile.id}">Choose patches</Button>
						<Button
							disabled={starting === s.profile.id || builds.some((b) => b.profile_id === s.profile.id && isActive(b.status))}
							onclick={() => build(s)}
						>
							<Hammer data-icon="inline-start" /> Build
						</Button>
					</Card.Content>
					{#if c.missingBundles.length}
						<Card.Footer class="text-muted-foreground border-t text-sm">
							No bundle downloaded yet for {c.missingBundles.join(', ')}. Refresh it on the
							<a class="underline" href="/sources">Patch sources</a> page.
						</Card.Footer>
					{/if}
				</Card.Root>

				<ProfileSettings
					selection={s}
					sources={data.sources}
					onchange={(p) => {
						s.profile = p;
						changed(p);
					}}
				/>

				<div class="flex flex-wrap items-center justify-between gap-3 border-t pt-4">
					<div class="flex items-center gap-3">
						<Switch
							id="enabled-{s.profile.id}"
							checked={s.profile.enabled}
							onCheckedChange={async (v) => {
								const p = await withToast(() => api().updateProfile(s.profile.id, { enabled: v }));
								if (p) s.profile = p;
							}}
						/>
						<Label for="enabled-{s.profile.id}">Build this profile automatically</Label>
					</div>
					<div class="flex items-center gap-3">
						<Switch
							id="publish-{s.profile.id}"
							checked={s.profile.publish}
							onCheckedChange={async (v) => {
								const p = await withToast(() => api().updateProfile(s.profile.id, { publish: v }));
								if (!p) return;
								s.profile = p;
								// The server unpublishes the app's other profiles.
								if (v) for (const o of selections) if (o !== s) o.profile.publish = false;
							}}
						/>
						<Label for="publish-{s.profile.id}" title="Its last 3 builds are listed in the F-Droid repo, for F-Droid clients and Obtainium. One profile per app.">
							Publish to the F-Droid repo
						</Label>
					</div>
					<Button
						variant="ghost"
						size="sm"
						disabled={selections.length === 1}
						title={selections.length === 1 ? 'An app keeps at least one profile' : undefined}
						onclick={() => {
							deleteProfile = s.profile;
							deleteProfileOpen = true;
						}}
					>
						<Trash2 data-icon="inline-start" /> Delete profile
					</Button>
				</div>
			</Tabs.Content>
		{/each}
	</Tabs.Root>

	<AppSource bind:app bind:versions {targets} />

	<ApkFiles
		appId={data.app.id}
		packageName={data.app.package_name}
		bind:files={apks}
		{targets}
		offered={versions.versions.filter((v) => v.stores.length > 0).map((v) => v.version)}
		onadded={async () => {
			const [a, v] = await Promise.all([api().app(data.app.id), api().appVersions(data.app.id)]);
			app = a;
			versions = v;
		}}
	/>

	<section class="grid gap-3">
		<div class="flex items-center justify-between">
			<h2 class="text-lg font-semibold tracking-tight">Recent builds</h2>
			<Button variant="ghost" size="sm" href="/builds?app={data.app.id}">All builds</Button>
		</div>
		<BuildList bind:builds filter={{ app_id: data.app.id, limit: _RECENT }} showApp={false} />
	</section>
</div>

<ConfirmDialog
	bind:open={deleteProfileOpen}
	title="Delete profile {deleteProfile?.name}?"
	description="Its patch selection, options, uploaded files and builds are deleted."
	confirm="Delete profile"
	destructive
	{busy}
	onconfirm={removeProfile}
/>
