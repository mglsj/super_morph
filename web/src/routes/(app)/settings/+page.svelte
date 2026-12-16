<script lang="ts">
	import ActivitySettings from '#lib/components/activity/activity-settings.svelte';
	import * as Card from '#lib/components/ui/card/index.js';
	import * as RadioGroup from '#lib/components/ui/radio-group/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import { Switch } from '#lib/components/ui/switch/index.js';
	import { Textarea } from '#lib/components/ui/textarea/index.js';
	import ConfirmDialog from '#lib/components/app/confirm-dialog.svelte';
	import BuildSettingsCard from '#lib/components/settings/build-settings-card.svelte';
	import DesktopCard from '#lib/components/settings/desktop-card.svelte';
	import KeysCard from '#lib/components/settings/keys-card.svelte';
	import BackupCard from '#lib/components/settings/backup-card.svelte';
	import PlayTokenDialog from '#lib/components/settings/play-token-dialog.svelte';
	import type { KeystoreStatus } from '#lib/api/gen/KeystoreStatus.js';
	import { api } from '#lib/api/client.js';
	import { withToast } from '#lib/toast.js';
	import { plural, timeAgo } from '#lib/format.js';
	import type { SettingsView } from '#lib/api/gen/SettingsView.js';
	import type { Automation } from '#lib/api/gen/Automation.js';
	import type { RepoSettings } from '#lib/api/gen/RepoSettings.js';
	import RefreshCw from '@lucide/svelte/icons/refresh-cw';
	import CalendarClock from '@lucide/svelte/icons/calendar-clock';
	import Store from '@lucide/svelte/icons/store';
	import Package from '@lucide/svelte/icons/package';

	let { data } = $props();

	let settings = $derived<SettingsView>(data.settings);
	let keystore = $derived<KeystoreStatus>(data.keystore);
	// Form copies, edited field by field (so deeply reactive state, not deriveds).
	let automation = $state<Automation>() as Automation;
	let repo = $state<RepoSettings>() as RepoSettings;
	$effect.pre(() => {
		automation = { ...data.settings.automation };
		repo = { ...data.settings.repo };
	});
	let savingRepo = $state(false);
	const repoDirty = $derived(JSON.stringify(repo) !== JSON.stringify(settings.repo));

	async function saveRepo(e: SubmitEvent) {
		e.preventDefault();
		savingRepo = true;
		const r = await withToast(() => api().setRepoSettings(repo), 'Saved');
		if (r) {
			settings = { ...settings, repo: r };
			repo = { ...r };
		}
		savingRepo = false;
	}

	let email = $state('');
	let token = $state('');
	let device = $state('px_9a');
	let connecting = $state(false);
	let removeOpen = $state(false);
	let busy = $state(false);
	let saving = $state(false);
	let checking = $state(false);

	const dirty = $derived(JSON.stringify(automation) !== JSON.stringify(settings.automation));
	const report = $derived(settings.last_check);

	async function connect(e: SubmitEvent) {
		e.preventDefault();
		connecting = true;
		const s = await withToast(
			() => api().setPlay({ email, oauth_token: token, device }),
			'Signed in to Google Play'
		);
		if (s) {
			settings = s;
			token = '';
		}
		connecting = false;
	}

	async function disconnect() {
		busy = true;
		const s = await withToast(() => api().removePlay(), 'Google Play account removed');
		if (s) {
			settings = s;
			removeOpen = false;
		}
		busy = false;
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		saving = true;
		const s = await withToast(() => api().setAutomation(automation), 'Saved');
		if (s) {
			settings = s;
			automation = { ...s.automation };
		}
		saving = false;
	}

	async function checkNow() {
		checking = true;
		const r = await withToast(() => api().check());
		if (r) settings = { ...settings, last_check: r };
		checking = false;
	}
</script>

<div class="mx-auto grid max-w-3xl gap-6">
	<div>
		<h1 class="text-2xl font-semibold tracking-tight">Settings</h1>
		<p class="text-muted-foreground mt-1 text-sm">
			Update checks, builds, the Google Play account, the F-Droid repo, signing keys and backups.
		</p>
	</div>

	<ActivitySettings />
	<Card.Root>
		<Card.Header>
			<Card.Title class="flex items-center gap-2"><CalendarClock class="size-4" /> Update checks</Card.Title>
			<Card.Description>
				Looks for new patch bundle releases and app versions, and builds the profiles whose target version or
				bundles changed. A failed build is retried only after something changes again.
			</Card.Description>
			<Card.Action>
				<Button variant="outline" disabled={checking} onclick={checkNow}>
					<RefreshCw class={[checking && 'animate-spin']} data-icon="inline-start" /> Check now
				</Button>
			</Card.Action>
		</Card.Header>
		<Card.Content>
			<form class="grid gap-4" onsubmit={save}>
				<div class="flex items-center justify-between gap-4">
					<Label for="hours" class="grid gap-1 font-normal">
						<span class="font-medium">Check every</span>
						<span class="text-muted-foreground text-sm">Hours between checks; 0 turns them off.</span>
					</Label>
					<div class="flex items-center gap-2">
						<Input id="hours" type="number" min="0" max="168" class="w-20" bind:value={automation.check_every_hours} />
						<span class="text-muted-foreground text-sm">hours</span>
					</div>
				</div>
				<div class="flex items-center justify-between gap-4">
					<Label for="apply" class="grid gap-1 font-normal">
						<span class="font-medium">Apply patch bundle updates</span>
						<span class="text-muted-foreground text-sm">
							Move sources to new releases on their own (the signer is still checked). Off: they wait on the
							Patch sources page.
						</span>
					</Label>
					<Switch id="apply" bind:checked={automation.apply_source_updates} />
				</div>
				<div class="flex items-center justify-between gap-4">
					<Label for="auto" class="grid gap-1 font-normal">
						<span class="font-medium">Build automatically</span>
						<span class="text-muted-foreground text-sm">Queue builds of enabled profiles when something changed.</span>
					</Label>
					<Switch id="auto" bind:checked={automation.auto_build} />
				</div>
				<div>
					<Button type="submit" disabled={!dirty || saving}>Save</Button>
				</div>
			</form>
		</Card.Content>
		<Card.Footer class="text-muted-foreground grid gap-1 border-t text-sm">
			{#if report}
				<div>
					Last check {timeAgo(report.finished_at)}: {plural(report.apps_checked, 'app')} looked up,
					{plural(report.builds_queued.length, 'build')} queued{#if report.sources_updated.length}, updated {report.sources_updated.join(
							', '
						)}{/if}.
					{#if report.builds_queued.length}<a class="underline" href="/builds">See builds</a>{/if}
				</div>
				{#if report.updates_available.length}
					<div>
						Waiting: {report.updates_available.join(', ')} (<a class="underline" href="/sources">apply</a>).
					</div>
				{/if}
				{#each report.errors as error, i (i)}
					<div class="text-destructive">{error}</div>
				{/each}
			{:else}
				No check has run yet.
			{/if}
		</Card.Footer>
	</Card.Root>

	<BuildSettingsCard saved={settings.builds} />

	<Card.Root>
		<Card.Header>
			<Card.Title class="flex items-center gap-2"><Store class="size-4" /> Google Play</Card.Title>
			<Card.Description>
				Downloads the latest version of apps set to Google Play. Use a spare Google account, not your own: Google
				can lock accounts used this way.
			</Card.Description>
		</Card.Header>
		<Card.Content>
			{#if settings.play}
				<div class="flex flex-wrap items-center gap-3 text-sm">
					<div class="flex-1">
						<div class="font-medium">{settings.play.email}</div>
						<div class="text-muted-foreground">
							As a {settings.play_devices.find((d) => d.id === settings.play?.device)?.label ?? settings.play.device}
						</div>
					</div>
					<div class="flex flex-wrap gap-2">
						<PlayTokenDialog />
						<Button variant="outline" onclick={() => (removeOpen = true)}>Remove</Button>
					</div>
				</div>
			{:else}
				<form class="grid gap-4" onsubmit={connect}>
					<ol class="text-muted-foreground flex list-decimal flex-col gap-1 pl-5 text-sm">
						<li>
							In a private browser window, open
							<a class="underline" href="https://accounts.google.com/EmbeddedSetup" target="_blank" rel="noreferrer"
								>accounts.google.com/EmbeddedSetup</a
							>, sign in with the spare account and accept the terms.
						</li>
						<li>
							Open the developer tools, find the cookies of accounts.google.com and copy the value of
							<code>oauth_token</code> (it starts with <code>oauth2_4/</code>).
						</li>
						<li>Paste it below within a few minutes: it works once, and is exchanged for a lasting token.</li>
					</ol>
					<div class="grid gap-2">
						<Label for="email">Email</Label>
						<Input id="email" type="email" autocomplete="off" required bind:value={email} />
					</div>
					<div class="grid gap-2">
						<Label for="token">oauth_token</Label>
						<Input id="token" type="password" autocomplete="off" required placeholder="oauth2_4/…" bind:value={token} />
					</div>
					<div class="grid gap-2">
						<Label>Device</Label>
						<p class="text-muted-foreground text-sm">
							Play sends the split APKs this device needs (CPU, screen density). Pick one like the phones you
							install on.
						</p>
						<RadioGroup.Root bind:value={device} class="grid gap-2 sm:grid-cols-2">
							{#each settings.play_devices as d (d.id)}
								<div class="flex items-center gap-2">
									<RadioGroup.Item value={d.id} id="dev-{d.id}" />
									<Label for="dev-{d.id}" class="font-normal">{d.label}</Label>
								</div>
							{/each}
						</RadioGroup.Root>
					</div>
					<div>
						<Button type="submit" disabled={connecting}>{connecting ? 'Signing in…' : 'Sign in'}</Button>
					</div>
				</form>
			{/if}
		</Card.Content>
	</Card.Root>

	<Card.Root>
		<Card.Header>
			<Card.Title class="flex items-center gap-2"><Package class="size-4" /> F-Droid repo</Card.Title>
			<Card.Description>
				Phones follow the published profile of each app through F-Droid, Droid-ify, Neo Store or Obtainium, and
				get every rebuild as an update. Its address and fingerprint are on the
				<a class="underline" href="/downloads">Downloads</a> page.
			</Card.Description>
		</Card.Header>
		<Card.Content>
			<form class="grid gap-4" onsubmit={saveRepo}>
				<div class="grid gap-2">
					<Label for="repo-name">Name</Label>
					<Input id="repo-name" required maxlength={60} bind:value={repo.name} />
				</div>
				<div class="grid gap-2">
					<Label for="repo-description">Description</Label>
					<Textarea id="repo-description" maxlength={500} rows={2} bind:value={repo.description} />
				</div>
				<div>
					<Button type="submit" disabled={!repoDirty || savingRepo}>Save</Button>
				</div>
			</form>
		</Card.Content>
	</Card.Root>

	<KeysCard bind:keystore />

	<BackupCard
		onbackup={async () => {
			keystore = await api().keystore();
		}}
	/>

	<DesktopCard />
</div>

<ConfirmDialog
	bind:open={removeOpen}
	title="Remove the Google Play account?"
	description="Apps set to Google Play can't download until another account is added. Downloaded APKs are kept."
	confirm="Remove"
	destructive
	{busy}
	onconfirm={disconnect}
/>
