<script lang="ts">
	import { page } from '$app/state';
	import { Button } from '#lib/components/ui/button/index.js';
	import { setMode, userPrefersMode } from 'mode-watcher';
	import SunMoon from '@lucide/svelte/icons/sun-moon';
	import Sun from '@lucide/svelte/icons/sun';
	import Moon from '@lucide/svelte/icons/moon';
	import AppSidebar from '#lib/components/app-sidebar.svelte';
	import * as Sidebar from '#lib/components/ui/sidebar/index.js';
	import { SIDEBAR_COOKIE_NAME } from '#lib/components/ui/sidebar/constants.js';

	let { data, children } = $props();
	const initiallyOpen = !document.cookie.split('; ').includes(`${SIDEBAR_COOKIE_NAME}=false`);

	/** The theme button cycles: follow the system, then light, then dark. */
	const themes = {
		system: { label: 'System', icon: SunMoon, next: 'light' },
		light: { label: 'Light', icon: Sun, next: 'dark' },
		dark: { label: 'Dark', icon: Moon, next: 'system' }
	} as const;
	const theme = $derived(themes[userPrefersMode.current]);

	const sections: Record<string, string> = {
		apps: 'Apps', sources: 'Patch sources', builds: 'Builds', settings: 'Settings'
	};
	const section = $derived(sections[page.url.pathname.split('/')[1]] ?? 'Dashboard');
	let open = $state(initiallyOpen);
</script>

<Sidebar.Provider bind:open style="--sidebar-width: 17rem;">
	<AppSidebar username={data.me.username} />
	<Sidebar.Inset class="min-w-0">
		<header class="flex h-14 shrink-0 items-center gap-3 border-b px-4 lg:px-6">
			<Sidebar.Trigger aria-label="Menu" class="-ml-2 size-10 md:hidden" />
			<Sidebar.Trigger aria-label="Toggle sidebar" aria-expanded={open} class="-ml-1 hidden md:inline-flex" />
			<div class="bg-border h-4 w-px"></div>
			<div class="flex-1 text-base font-medium">{section}</div>
			<Button
				variant="ghost"
				size="icon-sm"
				class="max-md:size-11"
				onclick={() => setMode(theme.next)}
				aria-label="Theme: {theme.label}. Switch to {themes[theme.next].label}"
				title="Theme: {theme.label}"
			>
				<theme.icon />
			</Button>
		</header>
		<div class="@container/main p-4 lg:p-6">{@render children()}</div>
	</Sidebar.Inset>
</Sidebar.Provider>
