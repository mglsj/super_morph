<script lang="ts">
	import * as Breadcrumb from '#lib/components/ui/breadcrumb/index.js';
	import { Separator } from '#lib/components/ui/separator/index.js';
	import NotificationBell from '#lib/components/activity/notification-bell.svelte';
	import { afterNavigate } from '$app/navigation';
	import type { Snapshot } from '@sveltejs/kit';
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
		notifications: 'Notifications', apps: 'Apps', sources: 'Patch sources', builds: 'Builds', settings: 'Settings'
	};
	const section = $derived(sections[page.url.pathname.split('/')[1]] ?? 'Dashboard');
	const parts = $derived(page.url.pathname.split('/'));
	const detail = $derived(parts[3] === 'profiles' ? 'Patches' : parts[2] ? '#' + parts[2] : null);
	let open = $state(initiallyOpen);
	let content: HTMLDivElement;

	// Pages scroll inside `content`, not the window, so SvelteKit's own scroll
	// restoration doesn't apply: keep the position per history entry here.
	export const snapshot: Snapshot<number> = {
		capture: () => content?.scrollTop ?? 0,
		restore: (y) => holdScroll(y, 1500)
	};
	/**
	 * Pages that load data after mounting grow for a moment, and scroll
	 * anchoring then moves the position: hold it for `ms`, until the reader
	 * scrolls.
	 */
	function holdScroll(y: number, ms: number) {
		const until = performance.now() + ms;
		const events = ['wheel', 'touchstart', 'keydown', 'pointerdown'] as const;
		let held = true;
		const release = () => {
			held = false;
			for (const e of events) content?.removeEventListener(e, release);
		};
		for (const e of events) content?.addEventListener(e, release, { passive: true });
		const step = () => {
			if (!held || !content) return;
			content.scrollTop = y;
			if (performance.now() < until) requestAnimationFrame(step);
			else release();
		};
		step();
	}

	afterNavigate(({ from, to, type }) => {
		if (type === 'popstate') return;
		if (to && !to.url.hash && from?.url.pathname !== to.url.pathname) {
			content.scrollTop = 0;
		}
	});
</script>

<Sidebar.Provider bind:open class="h-dvh min-h-0 overflow-hidden" style="--sidebar-width: 17rem;">
	<AppSidebar username={data.me.username} />
	<Sidebar.Inset class="min-h-0 min-w-0 overflow-hidden">
		<header class="flex h-14 shrink-0 items-center gap-3 border-b px-4 lg:px-6">
			<Sidebar.Trigger aria-label="Menu" class="-ml-2 size-10 md:hidden" />
			<Sidebar.Trigger aria-label="Toggle sidebar" aria-expanded={open} class="-ml-1 hidden md:inline-flex" />
			<Separator orientation="vertical" class="data-vertical:h-4 data-vertical:self-center" />
			<Breadcrumb.Root class="flex-1">
				<Breadcrumb.List>
					{#if detail}
						<Breadcrumb.Item><Breadcrumb.Link href={'/' + parts[1]}>{section}</Breadcrumb.Link></Breadcrumb.Item>
						<Breadcrumb.Separator />
					{/if}
					<Breadcrumb.Item><Breadcrumb.Page class="font-medium">{detail ?? section}</Breadcrumb.Page></Breadcrumb.Item>
				</Breadcrumb.List>
			</Breadcrumb.Root>
			<NotificationBell />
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
		<div bind:this={content} data-slot="page-content" class="@container/main min-h-0 flex-1 overflow-y-auto p-4 lg:p-6">
			{@render children()}
		</div>
	</Sidebar.Inset>
</Sidebar.Provider>
