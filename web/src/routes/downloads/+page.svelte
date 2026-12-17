<script lang="ts">
	import { tick } from 'svelte';
	import { copyText } from '#lib/clipboard.js';
	import * as Card from '#lib/components/ui/card/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import AppIcon from '#lib/components/apps/app-icon.svelte';
	import QrDialog from '#lib/components/downloads/qr-dialog.svelte';
	import LogIn from '@lucide/svelte/icons/log-in';
	import LayoutDashboard from '@lucide/svelte/icons/layout-dashboard';
	import { formatBytes, timeAgo } from '#lib/format.js';
	import Download from '@lucide/svelte/icons/download';
	import Copy from '@lucide/svelte/icons/copy';
	import Check from '@lucide/svelte/icons/check';
	import Package from '@lucide/svelte/icons/package';
	import TriangleAlert from '@lucide/svelte/icons/triangle-alert';

	let { data } = $props();

	/** Downloads grouped by app, in the server's order. */
	const apps = $derived.by(() => {
		const byApp = new Map<string, typeof data.downloads>();
		for (const d of data.downloads) byApp.set(d.package_name, [...(byApp.get(d.package_name) ?? []), d]);
		return [...byApp.values()];
	});

	/** The repo entry a download's build is listed under, if any. */
	const repoApp = (buildId: number) => data.repo?.apps.find((a) => a.build_ids.includes(buildId));
	/** The app icon the repo has for these builds, if any. */
	const iconOf = (builds: { build_id: number }[]) => {
		const icon = builds.map((d) => repoApp(d.build_id)).find((a) => a?.icon)?.icon;
		return icon ? `/repo/icons/${icon}` : null;
	};

	/** `AB12 CD34 …`, as F-Droid shows fingerprints. */
	const grouped = (hex: string) => hex.match(/.{1,4}/g)?.join(' ') ?? hex;

	/** Result of the last copy, shown and announced for a moment. */
	let copyResult = $state<'Copied' | 'Copy failed' | ''>('');
	let copyTimer: ReturnType<typeof setTimeout> | undefined;
	async function copyAddress() {
		if (!data.repo) return;
		clearTimeout(copyTimer);
		copyResult = '';
		await tick(); // so a repeated result is announced again
		copyResult = (await copyText(data.repo.share_url)) ? 'Copied' : 'Copy failed';
		copyTimer = setTimeout(() => (copyResult = ''), 2000);
	}
</script>

<svelte:head><title>Downloads · SuperMorph</title></svelte:head>

<main class="mx-auto grid max-w-3xl gap-6 p-6 sm:p-10">
	<div class="flex flex-wrap items-start justify-between gap-4">
		<div>
			<h1 class="text-2xl font-semibold tracking-tight">Downloads</h1>
			<p class="text-muted-foreground mt-1 text-sm">The latest patched build of each app.</p>
		</div>
		{#if data.signedIn}
			<Button variant="outline" href="/"><LayoutDashboard data-icon="inline-start" /> Dashboard</Button>
		{:else}
			<Button variant="outline" href="/login"><LogIn data-icon="inline-start" /> Admin sign in</Button>
		{/if}
	</div>

	{#if data.repo}
		{@const repo = data.repo}
		<Card.Root>
			<Card.Header>
				<Card.Title class="flex items-center gap-2"><Package class="size-4" /> Get updates automatically</Card.Title>
				<Card.Description>
				Add this server to an app store on your phone and it offers every new build as an update.
				</Card.Description>
			</Card.Header>
			<Card.Content class="grid gap-5">
				<div class="grid gap-2">
					<div class="font-medium">F-Droid, Droid-ify or Neo Store</div>
					<div class="flex flex-wrap gap-2">
						<Button href={repo.fdroid_link}>Add the repository</Button>
						<QrDialog
							value={repo.fdroid_link}
							title="Add the repository"
							description="Scan with your phone's camera to open the repository in F-Droid, Droid-ify or Neo Store."
						/>
						<Button variant="outline" onclick={copyAddress}>
							{#if copyResult === 'Copied'}<Check data-icon="inline-start" />{:else}<Copy data-icon="inline-start" />{/if}
							Copy address
						</Button>
						<!-- Visible and announced; outside the button, whose content isn't read as a live region. -->
						<span
							role="status"
							class={['self-center text-sm', copyResult === 'Copy failed' ? 'text-destructive' : 'text-muted-foreground']}
						>
							{copyResult}
						</span>
					</div>
					{#if repo.address.startsWith('http://')}
						<!-- F-Droid opens only fdroidrepos:// links and refuses cleartext HTTP to anything but .onion. -->
						<div class="text-warning flex items-start gap-2 text-sm">
							<TriangleAlert class="mt-0.5 size-4 shrink-0" />
							<span>
								This server uses plain HTTP, which the F-Droid app doesn't accept. Use Droid-ify or Neo Store and
								paste the address, or serve SuperMorph over HTTPS and set BASE_URL to the HTTPS address.
							</span>
						</div>
					{/if}
					<div class="text-muted-foreground text-sm">
						Or add it by hand: <span class="text-foreground font-mono break-all">{repo.address}</span>, and check the
						fingerprint:
					</div>
					<div class="bg-muted rounded-md px-3 py-2 font-mono text-xs break-all" title="SHA-256 of the repository's signing key">
						{grouped(repo.fingerprint)}
					</div>
				</div>
				<div class="grid gap-2 border-t pt-4">
					<div class="font-medium">Obtainium</div>
					<div class="text-muted-foreground text-sm">
						Use “Add to Obtainium” on an app below, or import all of them (Obtainium: Import/Export, Obtainium
						import).
					</div>
					<div>
						<Button variant="outline" href={repo.obtainium_url} download><Download data-icon="inline-start" /> Obtainium import file</Button>
					</div>
				</div>
				{#each repo.conflicts as conflict, i (i)}
					<div class="flex items-start gap-2 text-sm text-warning">
						<TriangleAlert class="mt-0.5 size-4 shrink-0" />
						{conflict}
					</div>
				{/each}
			</Card.Content>
		</Card.Root>
	{:else}
		<!-- Say so rather than hide it: the cause is in the server log. -->
		<p class="text-muted-foreground flex items-start gap-2 text-sm">
			<TriangleAlert class="mt-0.5 size-4 shrink-0" />
			<span>
				The F-Droid repository and Obtainium links aren't available right now.
				{#if data.signedIn}The server log says why.{/if}
			</span>
		</p>
	{/if}

	{#if apps.length === 0}
		<p class="text-muted-foreground">Nothing has been built yet.</p>
	{/if}

	{#each apps as builds (builds[0].package_name)}
		{@const app = builds[0]}
		<Card.Root>
			<Card.Header class="flex items-center gap-3">
				<AppIcon name={app.app_name} color={app.icon_color} src={iconOf(builds)} class="size-10" />
				<div>
					<Card.Title>{app.app_name}</Card.Title>
					<Card.Description class="font-mono text-xs">{app.package_name}</Card.Description>
				</div>
			</Card.Header>
			<Card.Content class="divide-y">
				{#each builds as d (d.build_id)}
					<div class="flex flex-wrap items-center gap-3 py-3 first:pt-0 last:pb-0">
						<div class="min-w-0 flex-1">
							<div class="font-medium">
								{d.app_version}
								{#if builds.length > 1}
									<span class="text-muted-foreground font-normal">· {d.profile_name}</span>
								{/if}
							</div>
							<div class="text-muted-foreground text-xs">
								{formatBytes(d.size)} · built {timeAgo(d.built_at)}
							</div>
							<div class="text-muted-foreground truncate font-mono text-xs [contain:inline-size]" title="SHA-256">{d.sha256}</div>
						</div>
						{#if repoApp(d.build_id)}
							{@const link = repoApp(d.build_id)?.obtainium_link ?? ''}
							<Button variant="outline" href={link}>Add to Obtainium</Button>
							<QrDialog
								value={link}
								title="Add {app.app_name} to Obtainium"
								description="Scan with your phone's camera to open it in Obtainium."
								label="QR"
							/>
						{/if}
						<Button href={d.url} download><Download data-icon="inline-start" /> Download</Button>
					</div>
				{/each}
			</Card.Content>
		</Card.Root>
	{/each}
</main>
