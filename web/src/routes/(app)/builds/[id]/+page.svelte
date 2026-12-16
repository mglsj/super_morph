<script lang="ts">
	import { goto } from '$app/navigation';
	import * as Card from '#lib/components/ui/card/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import ConfirmDialog from '#lib/components/app/confirm-dialog.svelte';
	import BuildStatus from '#lib/components/builds/build-status.svelte';
	import BuildStep from '#lib/components/builds/build-step.svelte';
	import CopyButton from '#lib/components/app/copy-button.svelte';
	import { logText, parseSteps, pendingSteps, stepSeconds, stepStatus } from '#lib/build-log.js';
	import { api } from '#lib/api/client.js';
	import { buildDuration, downloadUrl, formatDuration, isActive } from '#lib/builds.js';
	import { onServerEvent } from '#lib/events.js';
	import { formatBytes, plural, timeAgo } from '#lib/format.js';
	import { withToast } from '#lib/toast.js';
	import { apkMirrorUrl } from '#lib/stores.js';
	import * as Alert from '#lib/components/ui/alert/index.js';
	import ExternalLink from '@lucide/svelte/icons/external-link';
	import type { BuildView } from '#lib/api/gen/BuildView.js';
	import ArrowLeft from '@lucide/svelte/icons/arrow-left';
	import Download from '@lucide/svelte/icons/download';
	import RotateCw from '@lucide/svelte/icons/rotate-cw';
	import Square from '@lucide/svelte/icons/square';
	import Trash2 from '@lucide/svelte/icons/trash-2';

	let { data } = $props();

	let build = $state<BuildView>(null!);
	let log = $state<string[]>([]);
	/** Steps the reader opened or closed; the rest open while running or failed. */
	let toggled = $state<Record<string, boolean>>({});
	$effect.pre(() => {
		build = data.build;
		log = data.log;
		toggled = {};
	});

	let now = $state(Date.now());
	$effect(() => {
		if (build.status !== 'running') return;
		const t = setInterval(() => (now = Date.now()), 1000);
		return () => clearInterval(t);
	});

	async function refresh() {
		const [b, l] = await Promise.all([api().build(build.id), api().buildLog(build.id)]);
		build = b;
		log = l;
	}

	$effect(() => {
		const id = build.id;
		return onServerEvent((e) => {
			if (e.type === 'notifications') return;
			if (e.type === 'lagged') refresh();
			else if (e.id !== id) return;
			else if (e.type === 'build') refresh();
			else if (e.index === log.length) log.push(e.line);
			else if (e.index > log.length) refresh();
		});
	});

	const steps = $derived(parseSteps(log));
	const upcoming = $derived(isActive(build.status) ? pendingSteps(steps) : []);

	const duration = $derived(buildDuration(build, now));
	const url = $derived(downloadUrl(build));
	let deleteOpen = $state(false);
	let busy = $state(false);

	async function rebuild() {
		const b = await withToast(() => api().rebuild(build.id), 'Rebuild queued');
		if (b) await goto(`/builds/${b.id}`);
	}

	async function remove() {
		busy = true;
		if (await withToast(() => api().deleteBuild(build.id), 'Build deleted')) await goto('/builds');
		busy = false;
	}
</script>

<div class="mx-auto grid max-w-5xl gap-6">
	<a href="/builds" class="text-muted-foreground hover:text-foreground flex w-fit items-center gap-1 text-sm">
		<ArrowLeft class="size-4" /> Builds
	</a>

	<div class="flex flex-wrap items-center gap-3">
		<div class="min-w-0 flex-1">
			<h1 class="flex items-center gap-3 text-2xl font-semibold tracking-tight">
				Build #{build.id}
				<BuildStatus status={build.status} />
			</h1>
			<p class="text-muted-foreground text-sm">
				<a class="hover:underline" href="/apps/{build.app_id}?profile={build.profile_id}">
					{build.app_name} · {build.profile_name}
				</a>
				· queued {timeAgo(build.queued_at, now)}
				{#if build.trigger !== 'manual'}· {build.trigger}{/if}
			</p>
		</div>
		{#if url}
			<Button href={url} download><Download data-icon="inline-start" /> Download</Button>
		{/if}
		{#if isActive(build.status)}
			<Button variant="outline" onclick={() => withToast(() => api().cancelBuild(build.id))}>
				<Square data-icon="inline-start" /> Cancel
			</Button>
		{:else}
			<Button variant="outline" onclick={rebuild}><RotateCw data-icon="inline-start" /> Rebuild</Button>
			<Button variant="ghost" size="icon" aria-label="Delete build" onclick={() => (deleteOpen = true)}>
				<Trash2 />
			</Button>
		{/if}
	</div>

	{#if build.error}
		<div class="grid gap-3">
			<Alert.Root variant="destructive">
				<Alert.Description>{build.error}</Alert.Description>
			</Alert.Root>
			{#if build.missing_apk !== null}
				<!-- No store had the APK: get it from a mirror and upload it, as the Morphe app suggests. -->
				<div class="flex flex-wrap gap-2">
					<Button
						variant="outline"
						size="sm"
						href={apkMirrorUrl(build.package_name, build.missing_apk)}
						target="_blank"
						rel="noopener noreferrer"
					>
						Find {build.missing_apk || 'the APK'} on APKMirror
						<ExternalLink data-icon="inline-end" />
					</Button>
					<Button variant="outline" size="sm" href="/apps/{build.app_id}">Upload it on the app page</Button>
				</div>
			{/if}
		</div>
	{/if}

	<Card.Root>
		<Card.Content>
			<dl class="grid gap-x-8 gap-y-3 text-sm sm:grid-cols-2 lg:grid-cols-3">
				<div>
					<dt class="text-muted-foreground">App version</dt>
					<dd class="font-medium">
						{build.app_version ?? '—'}
						{#if build.version_code}<span class="text-muted-foreground font-normal" title="Version code: raised for each rebuild of a version, so phones see it as an update">· code {build.version_code}</span>{/if}
					</dd>
				</div>
				<div>
					<dt class="text-muted-foreground">Patch bundles</dt>
					<dd class="font-medium">
						{build.plan?.bundles.map((b) => `${b.source_name} ${b.version}`).join(', ') || '—'}
					</dd>
				</div>
				<div>
					<dt class="text-muted-foreground">morphe-desktop</dt>
					<dd class="font-medium">{build.tool_version ?? '—'}</dd>
				</div>
				<div>
					<dt class="text-muted-foreground">Architectures</dt>
					<dd class="font-medium">{build.plan ? (build.plan.abis?.join(', ') ?? 'all') : '—'}</dd>
				</div>
				<div>
					<dt class="text-muted-foreground">Duration</dt>
					<dd class="font-medium">{duration === null ? '—' : formatDuration(duration)}</dd>
				</div>
				<div>
					<dt class="text-muted-foreground">Output</dt>
					<dd class="font-medium">
						{#if build.size !== null}{formatBytes(build.size)}{:else}—{/if}
					</dd>
				</div>
				{#if build.sha256}
					<div class="sm:col-span-2 lg:col-span-3">
						<dt class="text-muted-foreground">SHA-256</dt>
						<dd class="font-mono text-xs break-all">{build.sha256}</dd>
					</div>
				{/if}
			</dl>
		</Card.Content>
	</Card.Root>

	<section class="grid gap-2">
		<div class="flex items-center justify-between gap-2">
			<h2 class="text-lg font-semibold tracking-tight">Steps</h2>
			{#if log.length}<CopyButton text={() => logText(steps)} label="Copy log" />{/if}
		</div>
		<div class="divide-y overflow-hidden rounded-lg border">
			{#each steps as s, i (s.name)}
				{@const status = stepStatus(i, steps.length, build.status)}
				<BuildStep
					name={s.name}
					lines={s.lines}
					{status}
					seconds={stepSeconds(steps, i, build.finished_at, now)}
					open={toggled[s.name] ?? (s.start === null || status === 'running' || status === 'failed')}
					onopenchange={(o) => (toggled[s.name] = o)}
				/>
			{/each}
			{#each upcoming as name (name)}
				<BuildStep {name} lines={[]} status="pending" seconds={null} open={false} onopenchange={() => {}} />
			{/each}
			{#if steps.length === 0 && upcoming.length === 0}
				<p class="text-muted-foreground px-4 py-3 text-sm">No log.</p>
			{/if}
		</div>
	</section>

	{#if build.plan}
		{@const applied = new Set(build.report?.applied_patches ?? [])}
		<Card.Root>
			<Card.Header>
				<Card.Title>{plural(build.plan.patches.length, 'patch', 'patches')}</Card.Title>
				{#if build.plan.force}<Card.Description>Forced: version checks were skipped.</Card.Description>{/if}
			</Card.Header>
			<Card.Content class="grid gap-2 text-sm">
				{#each build.plan.patches as p, i (`${p.source_id}:${p.name}:${i}`)}
					{@const opts = Object.entries(p.options)}
					<div>
						<div class="flex items-center gap-2 font-medium">
							{p.name}
							{#if build.report && !applied.has(p.name)}<Badge variant="destructive">not applied</Badge>{/if}
						</div>
						{#if opts.length}
							<div class="text-muted-foreground font-mono text-xs">
								{opts.map(([k, v]) => `${k}=${JSON.stringify(v)}`).join('  ')}
							</div>
						{/if}
					</div>
				{/each}
				{#if build.plan.skipped.length}
					<p class="text-muted-foreground border-t pt-2">
						Skipped, not made for {build.app_version}: {build.plan.skipped.join(', ')}
					</p>
				{/if}
			</Card.Content>
		</Card.Root>
	{/if}

</div>

<ConfirmDialog
	bind:open={deleteOpen}
	title="Delete build #{build.id}?"
	description="The patched APK and its log are deleted."
	confirm="Delete build"
	destructive
	{busy}
	onconfirm={remove}
/>
