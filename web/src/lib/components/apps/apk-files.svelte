<script lang="ts">
	import * as Card from '#lib/components/ui/card/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import ConfirmDialog from '#lib/components/app/confirm-dialog.svelte';
	import { api, errorMessage, uploadApk } from '#lib/api/client.js';
	import { APK_EXTENSIONS } from '#lib/builds.js';
	import { formatBytes, timeAgo } from '#lib/format.js';
	import { withToast } from '#lib/toast.js';
	import { ORIGIN_LABELS, apkMirrorUrl } from '#lib/stores.js';
	import { toast } from 'svelte-sonner';
	import type { ApkFileView } from '#lib/api/gen/ApkFileView.js';
	import Upload from '@lucide/svelte/icons/upload';
	import Trash2 from '@lucide/svelte/icons/trash-2';
	import FileBox from '@lucide/svelte/icons/file-box';
	import ExternalLink from '@lucide/svelte/icons/external-link';

	let {
		appId,
		packageName,
		files = $bindable([]),
		targets,
		offered = [],
		onadded
	}: {
		appId: number;
		/** For the mirror link offered when no store has a target version. */
		packageName: string;
		files?: ApkFileView[];
		/** Versions the app's profiles build, to flag which uploads they use. */
		targets: string[];
		/** Versions the app's stores offer: downloaded when a build needs them. */
		offered?: string[];
		onadded?: () => void;
	} = $props();

	let input = $state<HTMLInputElement>();
	let progress = $state<number | null>(null);
	let uploading = $state('');
	let removing = $state<ApkFileView | null>(null);
	let removeOpen = $state(false);
	let busy = $state(false);

	const missing = $derived(
		targets.filter((v) => !files.some((f) => f.version === v) && !offered.includes(v))
	);

	async function upload(file: File) {
		uploading = file.name;
		progress = 0;
		try {
			const added = await uploadApk(appId, file, (p) => (progress = p));
			toast.success(`${added.original_name}: version ${added.version}`);
			files = await api().apks(appId);
			onadded?.();
		} catch (e) {
			toast.error(errorMessage(e));
		} finally {
			progress = null;
			if (input) input.value = '';
		}
	}

	async function remove() {
		if (!removing) return;
		busy = true;
		if (await withToast(() => api().deleteApk(removing!.id), 'APK deleted')) {
			files = files.filter((f) => f.id !== removing!.id);
			removeOpen = false;
		}
		busy = false;
	}
</script>

<Card.Root>
	<Card.Header>
		<Card.Title>Original APKs</Card.Title>
		<Card.Description>
			The app to patch: an .apk, or a split bundle (.apkm, .xapk, .apks), uploaded or downloaded from a store.
			Builds use the newest one of the profile's target version. Every APK must carry the app's signing key.
		</Card.Description>
		<Card.Action>
			<input
				bind:this={input}
				type="file"
				accept={APK_EXTENSIONS.join(',')}
				class="hidden"
				onchange={(e) => {
					const f = e.currentTarget.files?.[0];
					if (f) upload(f);
				}}
			/>
			<Button variant="outline" disabled={progress !== null} onclick={() => input?.click()}>
				<Upload data-icon="inline-start" /> Upload
			</Button>
		</Card.Action>
	</Card.Header>
	<Card.Content class="grid gap-3">
		{#if progress !== null}
			<div class="grid gap-1 text-sm">
				<div class="flex justify-between">
					<span class="truncate">{uploading}</span>
					<span class="text-muted-foreground">
						{progress < 1 ? `${Math.round(progress * 100)}%` : 'Reading the APK…'}
					</span>
				</div>
				<div class="bg-muted h-1.5 overflow-hidden rounded-full">
					<div class="bg-primary h-full transition-[width]" style="width: {progress * 100}%"></div>
				</div>
			</div>
		{/if}
		{#if missing.length}
			<div class="grid gap-2 text-sm">
				<p class="text-warning">
					No APK yet of version {missing.join(', ')}, which {missing.length === 1 ? 'a profile targets' : 'profiles target'},
					and no store offers it: download it from a mirror and upload it here.
				</p>
				<div class="flex flex-wrap gap-2">
					{#each missing as version (version)}
						<Button variant="outline" size="sm" href={apkMirrorUrl(packageName, version)} target="_blank" rel="noopener noreferrer">
							Find {version} on APKMirror
							<ExternalLink data-icon="inline-end" />
						</Button>
					{/each}
				</div>
			</div>
		{/if}
		{#if files.length === 0}
			<p class="text-muted-foreground text-sm">No APKs yet.</p>
		{:else}
			<div class="divide-y rounded-lg border">
				{#each files as f (f.id)}
					<div class="flex items-center gap-3 px-4 py-2.5">
						<FileBox class="text-muted-foreground size-4 shrink-0" />
						<div class="min-w-0 flex-1">
							<div class="flex flex-wrap items-center gap-2 text-sm font-medium">
								{f.version}
								{#if targets.includes(f.version)}<Badge variant="secondary">target</Badge>{/if}
								{#if f.is_bundle}<Badge variant="outline">split</Badge>{/if}
								{#if f.origin !== 'upload'}<Badge variant="outline">{ORIGIN_LABELS[f.origin]}</Badge>{/if}
							</div>
							<div class="text-muted-foreground truncate text-xs [contain:inline-size]">
								{f.original_name} · {formatBytes(f.size)} · {f.architectures.join(', ')} · {timeAgo(f.uploaded_at)}
							</div>
						</div>
						<Button
							variant="ghost"
							size="icon"
							aria-label="Delete {f.original_name}"
							onclick={() => {
								removing = f;
								removeOpen = true;
							}}
						>
							<Trash2 />
						</Button>
					</div>
				{/each}
			</div>
		{/if}
	</Card.Content>
</Card.Root>

<ConfirmDialog
	bind:open={removeOpen}
	title="Delete {removing?.original_name}?"
	description="Builds already made from it are kept."
	confirm="Delete"
	destructive
	{busy}
	onconfirm={remove}
/>
