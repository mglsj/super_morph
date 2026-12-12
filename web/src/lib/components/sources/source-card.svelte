<script lang="ts">
	import * as Card from '#lib/components/ui/card/index.js';
	import * as Alert from '#lib/components/ui/alert/index.js';
	import * as Dialog from '#lib/components/ui/dialog/index.js';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import { Switch } from '#lib/components/ui/switch/index.js';
	import { api } from '#lib/api/client.js';
	import { withToast } from '#lib/toast.js';
	import { formatBytes, shortKey, timeAgo } from '#lib/format.js';
	import type { SourceView } from '#lib/api/gen/SourceView.js';
	import RefreshCw from '@lucide/svelte/icons/refresh-cw';
	import ShieldCheck from '@lucide/svelte/icons/shield-check';
	import ShieldAlert from '@lucide/svelte/icons/shield-alert';
	import ArrowUpCircle from '@lucide/svelte/icons/circle-arrow-up';
	import Trash2 from '@lucide/svelte/icons/trash-2';
	import ListTree from '@lucide/svelte/icons/list-tree';

	let {
		source,
		onchange,
		ondelete
	}: { source: SourceView; onchange: (s: SourceView) => void; ondelete: (id: number) => void } = $props();

	let busy = $state<null | 'refresh' | 'update' | 'delete'>(null);
	let confirmDelete = $state(false);

	async function run(kind: 'refresh' | 'update', f: () => Promise<SourceView>, done: string) {
		busy = kind;
		const updated = await withToast(f, done);
		// On failure the server records the error on the source; reload it to show that.
		const shown = updated ?? (await api().source(source.id).catch(() => undefined));
		if (shown) onchange(shown);
		busy = null;
	}

	const refresh = () => run('refresh', () => api().refreshSource(source.id), `${source.name} is up to date`);
	const applyUpdate = () =>
		run('update', () => api().applySourceUpdate(source.id), `${source.name} updated to ${source.latest_tag}`);

	async function toggle(field: 'enabled' | 'prerelease', value: boolean) {
		const updated = await withToast(() => api().updateSource(source.id, { [field]: value }));
		if (updated) onchange(updated);
	}

	async function remove() {
		busy = 'delete';
		if (await withToast(() => api().deleteSource(source.id))) {
			confirmDelete = false;
			ondelete(source.id);
		}
		busy = null;
	}
</script>

<Card.Root class={source.enabled ? '' : 'opacity-70'}>
	<Card.Header>
		<Card.Title class="flex flex-wrap items-center gap-2">
			{source.name}
			{#if source.official}<Badge variant="secondary">Official</Badge>{/if}
			{#if !source.enabled}<Badge variant="outline">Disabled</Badge>{/if}
		</Card.Title>
		<Card.Description>
			<a class="hover:underline" href={`https://github.com/${source.repo}`} target="_blank" rel="noreferrer">
				{source.repo}
			</a>
		</Card.Description>
		<Card.Action class="flex gap-1">
			{#if source.bundle}
				<Button variant="outline" size="sm" href={`/sources/${source.id}`}>
					<ListTree class="size-4" /> Browse patches
				</Button>
			{/if}
			<Button variant="outline" size="sm" onclick={refresh} disabled={busy !== null}>
				<RefreshCw class={busy === 'refresh' ? 'size-4 animate-spin' : 'size-4'} />
				{busy === 'refresh' ? 'Checking…' : 'Refresh'}
			</Button>
			{#if !source.official}
				<Button variant="ghost" size="icon-sm" aria-label="Delete source" onclick={() => (confirmDelete = true)}>
					<Trash2 class="size-4" />
				</Button>
			{/if}
		</Card.Action>
	</Card.Header>
	<Card.Content class="grid gap-4">
		{#if source.last_error}
			<Alert.Root variant="destructive">
				<Alert.Description>{source.last_error}</Alert.Description>
			</Alert.Root>
		{/if}

		{#if source.update_available}
			<div class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-sky-500/30 bg-sky-500/10 px-3 py-2 text-sm">
				<span class="flex items-center gap-2">
					<ArrowUpCircle class="size-4 text-sky-500" />
					New release <strong>{source.latest_tag}</strong> is available.
				</span>
				<Button size="sm" onclick={applyUpdate} disabled={busy !== null}>
					{busy === 'update' ? 'Updating…' : `Use ${source.latest_tag}`}
				</Button>
			</div>
		{/if}

		<dl class="grid grid-cols-2 gap-x-6 gap-y-3 text-sm sm:grid-cols-4">
			<div>
				<dt class="text-muted-foreground">Pinned release</dt>
				<dd class="font-medium">{source.bundle?.version ?? source.pinned_tag ?? 'None yet'}</dd>
			</div>
			<div>
				<dt class="text-muted-foreground">Patches</dt>
				<dd class="font-medium">
					{source.bundle ? `${source.bundle.patch_count} · ${formatBytes(source.bundle.size)}` : '—'}
				</dd>
			</div>
			<div>
				<dt class="text-muted-foreground">Signature</dt>
				<dd class="flex items-center gap-1.5 font-medium">
					{#if source.pinned_signer}
						<ShieldCheck class="size-4 text-emerald-500" />
						<span title={`Pinned key: ${source.pinned_signer}\nThis bundle: ${source.bundle?.signer ?? 'not downloaded'}`}>
							{source.official ? 'Morphe key' : `Pinned ${shortKey(source.pinned_signer)}`}
						</span>
					{:else if source.bundle}
						<ShieldAlert class="size-4 text-amber-500" /> Unsigned
					{:else}
						—
					{/if}
				</dd>
			</div>
			<div>
				<dt class="text-muted-foreground">Last checked</dt>
				<dd class="font-medium">{source.last_checked_at ? timeAgo(source.last_checked_at) : 'Never'}</dd>
			</div>
		</dl>
		{#if !source.bundle && !source.last_error}
			<p class="text-muted-foreground text-sm">Press <strong>Refresh</strong> to download the latest release.</p>
		{/if}
	</Card.Content>
	<Card.Footer class="flex flex-wrap gap-6 border-t">
		<div class="flex items-center gap-2">
			<Switch
				id={`enabled-${source.id}`}
				checked={source.enabled}
				onCheckedChange={(v) => toggle('enabled', v)}
			/>
			<Label for={`enabled-${source.id}`}>Enabled</Label>
		</div>
		<div class="flex items-center gap-2">
			<Switch
				id={`pre-${source.id}`}
				checked={source.prerelease}
				onCheckedChange={(v) => toggle('prerelease', v)}
			/>
			<Label for={`pre-${source.id}`}>Pre-releases</Label>
		</div>
	</Card.Footer>
</Card.Root>

<Dialog.Root bind:open={confirmDelete}>
	<Dialog.Content class="sm:max-w-sm">
		<Dialog.Header>
			<Dialog.Title>Delete {source.name}?</Dialog.Title>
			<Dialog.Description>Its downloaded bundles are removed too.</Dialog.Description>
		</Dialog.Header>
		<Dialog.Footer>
			<Button variant="outline" onclick={() => (confirmDelete = false)}>Cancel</Button>
			<Button variant="destructive" onclick={remove} disabled={busy !== null}>Delete</Button>
		</Dialog.Footer>
	</Dialog.Content>
</Dialog.Root>
