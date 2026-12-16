<script lang="ts">
	import * as NativeSelect from '#lib/components/ui/native-select/index.js';
	import { Slider } from '#lib/components/ui/slider/index.js';
	import { Checkbox } from '#lib/components/ui/checkbox/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import * as Collapsible from '#lib/components/ui/collapsible/index.js';
	import * as ToggleGroup from '#lib/components/ui/toggle-group/index.js';
	import { identifier } from '#lib/forms.js';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Switch } from '#lib/components/ui/switch/index.js';
	import { Textarea } from '#lib/components/ui/textarea/index.js';
	import { api } from '#lib/api/client.js';
	import { withToast } from '#lib/toast.js';
	import { formatBytes } from '#lib/format.js';
	import { showValue } from '#lib/patches.js';
	import {
		editorFor,
		isEmpty,
		isNullable,
		listText,
		parseList,
		parseNumber,
		sameValue,
		baseType,
		isIntegerType,
		listItemType
	} from '#lib/selection.js';
	import type { OptionFileView } from '#lib/api/gen/OptionFileView.js';
	import type { PatchOption } from '#lib/api/gen/PatchOption.js';
	import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
	import X from '@lucide/svelte/icons/x';
	import Upload from '@lucide/svelte/icons/upload';
	import TriangleAlert from '@lucide/svelte/icons/triangle-alert';

	let {
		option,
		value = $bindable(),
		warning,
		profileId,
		files = $bindable(),
		ondeletefile,
		id
	}: {
		option: PatchOption;
		value: unknown;
		warning: string | null;
		profileId: number;
		files: OptionFileView[];
		/** Deletes an upload; the page also clears it from every option. */
		ondeletefile: (file: OptionFileView) => void;
		id: string;
	} = $props();

	const editor = $derived(editorFor(option));
	const changed = $derived(!sameValue(value, option.default));
	const nullable = $derived(isNullable(option));
	let error = $state<string | null>(null);
	let uploading = $state(false);

	const isHex = (v: unknown): v is string => typeof v === 'string' && /^#[0-9a-f]{6}([0-9a-f]{2})?$/i.test(v);
	const accept = $derived(option.allowedExtensions?.map((e) => (e.startsWith('.') ? e : `.${e}`)).join(','));

	function setNumber(text: string, type: string) {
		if (text.trim() === '' && nullable) {
			value = null;
			error = null;
			return;
		}
		const n = parseNumber(text, type);
		error = n === null ? (isIntegerType(baseType(type)) ? 'Enter a whole number' : 'Enter a number') : null;
		if (n !== null) value = n;
	}

	function setList(text: string) {
		const r = parseList(text, option.type);
		if ('error' in r) error = r.error;
		else {
			error = null;
			value = r.value;
		}
	}

	function setJson(text: string) {
		try {
			value = JSON.parse(text);
			error = null;
		} catch {
			error = 'Not valid JSON';
		}
	}

	function setRange(i: 0 | 1, text: string) {
		const type = listItemType(option.type);
		const n = parseNumber(text, type);
		if (n === null) {
			error = 'Enter a number';
			return;
		}
		const pair = Array.isArray(value) ? [...value] : [option.min ?? 0, option.max ?? 0];
		pair[i] = n;
		error = pair[0] > pair[1] ? 'The start must not be after the end' : null;
		value = pair;
	}

	async function upload(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		const file = input.files?.[0];
		input.value = '';
		if (!file) return;
		uploading = true;
		const f = await withToast(() => api().uploadOptionFile(profileId, file));
		uploading = false;
		if (!f) return;
		files = [...files, f];
		value = editor === 'files' ? [...(Array.isArray(value) ? value : []), f.marker] : f.marker;
	}

	function reset() {
		value = structuredClone($state.snapshot(option.default));
		error = null;
	}
</script>

<div class="grid gap-2 py-3 text-sm">
	<div class="flex flex-wrap items-center gap-2">
		<Label for={id} class="font-medium">{option.title ?? option.key}</Label>
		{#if option.required}
			<Badge variant={isEmpty(value) ? 'destructive' : 'outline'}>Required</Badge>
		{/if}
		{#if changed}
			<Button type="button" variant="ghost" size="xs" onclick={reset} title="Reset to the default">
				<Badge variant="secondary" class="hover:bg-secondary/70 cursor-pointer">
					Changed <RotateCcw class="size-3" />
				</Badge>
			</Button>
		{/if}
	</div>
	{#if option.description}<p class="text-muted-foreground -mt-1">{option.description}</p>{/if}

	{#if option.values?.length}
		<ToggleGroup.Root
			type="single" variant="outline" size="sm" spacing={1} class="max-w-full flex-wrap"
			aria-label={option.title ?? option.key}
			bind:value={() => option.values?.find(p => sameValue(p.value, value))?.label ?? '', (label: string) => {
				const preset = option.values?.find(p => p.label === label);
				if (preset) value = structuredClone($state.snapshot(preset.value));
			}}
		>
			{#each option.values as preset (preset.label)}
				<ToggleGroup.Item class="h-auto min-h-8 max-w-full whitespace-normal [overflow-wrap:anywhere]" value={preset.label} title={showValue(preset.value)}>
					{#if isHex(preset.value)}
						<span class="size-3 rounded-sm border" style:background-color={preset.value}></span>
					{/if}
					{preset.label}
				</ToggleGroup.Item>
			{/each}
		</ToggleGroup.Root>
	{/if}

	{#if editor === 'switch'}
		<Switch {id} checked={value === true} onCheckedChange={(v) => (value = v)} />
	{:else if editor === 'text'}
		<Input
			{id}
			value={typeof value === 'string' ? value : ''}
			placeholder={nullable ? 'Not set' : ''}
			oninput={(e) => {
				const t = e.currentTarget.value;
				value = t === '' && nullable ? null : t;
			}}
		/>
	{:else if editor === 'number'}
		<Input
			{id}
			type="number"
			class="max-w-48"
			step={isIntegerType(baseType(option.type)) ? 1 : 'any'}
			value={typeof value === 'number' ? value : ''}
			placeholder={nullable ? 'Not set' : ''}
			oninput={(e) => setNumber(e.currentTarget.value, option.type)}
		/>
	{:else if editor === 'slider'}
		<div class="flex items-center gap-3">
			<Slider
				{id}
				type="single"
				aria-label={option.title ?? option.key}
				class="w-full max-w-md"
				min={option.min ?? 0}
				max={option.max ?? 100}
				step={option.step ?? (option.kind === 'IntSlider' ? 1 : 0.1)}
				value={typeof value === 'number' ? value : (option.min ?? 0)}
				onValueChange={(v) => (value = v)}
			/>
			<span class="w-14 text-right font-mono">{showValue(value)}</span>
		</div>
	{:else if editor === 'range'}
		{@const pair = Array.isArray(value) ? value : [null, null]}
		<div class="flex items-center gap-2">
			<Input {id} type="number" class="w-28" value={pair[0] ?? ''} oninput={(e) => setRange(0, e.currentTarget.value)} />
			<span class="text-muted-foreground">to</span>
			<Input type="number" class="w-28" value={pair[1] ?? ''} oninput={(e) => setRange(1, e.currentTarget.value)} />
			{#if option.min !== null && option.max !== null}
				<span class="text-muted-foreground text-xs">within {option.min}–{option.max}</span>
			{/if}
		</div>
	{:else if editor === 'color'}
		<div class="flex items-center gap-2">
			<input
				type="color"
				class="h-9 w-12 cursor-pointer rounded-md border bg-transparent"
				value={isHex(value) ? value.slice(0, 7) : '#000000'}
				oninput={(e) => {
					// Keep an alpha channel the value already had.
					const alpha = isHex(value) && value.length === 9 ? value.slice(7) : '';
					value = e.currentTarget.value.toUpperCase() + alpha;
					error = null;
				}}
				aria-label="Pick a colour"
			/>
			<Input
				{id}
				class="w-36 font-mono"
				{...identifier}
				value={typeof value === 'string' ? value : ''}
				oninput={(e) => {
					const t = e.currentTarget.value.trim();
					if (isHex(t) || /^@\S+$/.test(t)) {
						value = t;
						error = null;
					} else error = 'Use #RRGGBB, #AARRGGBB or a resource like @android:color/black';
				}}
			/>
		</div>
	{:else if editor === 'list'}
		<Textarea
			{id}
			rows={Math.min(8, Math.max(3, Array.isArray(value) ? value.length + 1 : 3))}
			class="font-mono text-xs"
			placeholder="One item per line"
			value={listText(value)}
			oninput={(e) => setList(e.currentTarget.value)}
		/>
	{:else if editor === 'file' || editor === 'files'}
		<div class="grid gap-2">
			{#if editor === 'file'}
				<NativeSelect.Root class="w-full max-w-md"
					{id}
					value={typeof value === 'string' ? value : ''}
					onchange={(e) => (value = e.currentTarget.value || (nullable ? null : option.default))}
				>
					<NativeSelect.Option value="">{option.default === null ? 'No file' : `Default (${showValue(option.default)})`}</NativeSelect.Option>
					{#each files as f (f.id)}
						<NativeSelect.Option value={f.marker}>{f.original_name} · {formatBytes(f.size)}</NativeSelect.Option>
					{/each}
				</NativeSelect.Root>
			{:else}
				{@const chosen = Array.isArray(value) ? value : []}
				<div class="grid gap-1">
					{#each files as f (f.id)}
						<label class="flex items-center gap-2">
							<Checkbox
								checked={chosen.includes(f.marker)}
								onCheckedChange={(checked) =>
									(value = checked
										? [...chosen, f.marker]
										: chosen.filter((m) => m !== f.marker))}
							/>
							{f.original_name} <span class="text-muted-foreground text-xs">{formatBytes(f.size)}</span>
						</label>
					{:else}
						<span class="text-muted-foreground">No files uploaded yet.</span>
					{/each}
				</div>
			{/if}
			{#if files.length}
				<Collapsible.Root class="text-xs">
					<Collapsible.Trigger class="text-muted-foreground hover:text-foreground w-fit cursor-pointer">
						Uploaded files for this profile ({files.length})
					</Collapsible.Trigger>
					<Collapsible.Content>
					<ul class="mt-1 grid gap-0.5">
						{#each files as f (f.id)}
							<li class="flex items-center gap-2">
								{f.original_name}
								<span class="text-muted-foreground">{formatBytes(f.size)}</span>
								<Button
									variant="ghost"
									size="icon"
									class="size-6"
									aria-label="Delete {f.original_name}"
									title="Delete. Options using it go back to their default."
									onclick={() => ondeletefile(f)}
								>
									<X class="size-3.5" />
								</Button>
							</li>
						{/each}
					</ul>
					</Collapsible.Content>
				</Collapsible.Root>
			{/if}
			<div class="flex flex-wrap items-center gap-2">
				<Button variant="outline" size="sm" disabled={uploading} onclick={() => document.getElementById(`${id}-upload`)?.click()}>
					<Upload data-icon="inline-start" />
					{uploading ? 'Uploading…' : 'Upload file'}
				</Button>
				<input id="{id}-upload" type="file" class="hidden" {accept} onchange={upload} />
				{#if option.allowedExtensions?.length}
					<span class="text-muted-foreground text-xs">{option.allowedExtensions.join(', ')}</span>
				{/if}
				{#if option.recommendedSize}
					<span class="text-muted-foreground text-xs">
						· {option.recommendedSize.width}×{option.recommendedSize.height} px recommended
					</span>
				{/if}
				{#if option.kind === 'Folder'}
					<span class="text-muted-foreground text-xs">· upload a .zip of the folder</span>
				{/if}
			</div>
		</div>
	{:else}
		<Textarea
			{id}
			rows={3}
			class="font-mono text-xs"
			value={JSON.stringify(value, null, 2)}
			oninput={(e) => setJson(e.currentTarget.value)}
		/>
		<span class="text-muted-foreground text-xs">Type {option.type}, as JSON.</span>
	{/if}

	{#if !changed && editor !== 'switch'}
		<span class="text-muted-foreground text-xs">Default: {showValue(option.default)}</span>
	{/if}
	{#if error}<span class="text-destructive text-xs">{error}</span>{/if}
	{#if warning}
		<span class="flex items-center gap-1 text-xs text-warning">
			<TriangleAlert class="size-3" />
			{warning}
		</span>
	{/if}
</div>
