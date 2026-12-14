<script lang="ts">
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { setMode, userPrefersMode } from 'mode-watcher';
	import { Button } from '#lib/components/ui/button/index.js';
	import { api } from '#lib/api/client.js';
	import { cn } from '#lib/utils.js';
	import { toast } from 'svelte-sonner';
	import LayoutDashboard from '@lucide/svelte/icons/layout-dashboard';
	import Smartphone from '@lucide/svelte/icons/smartphone';
	import Package from '@lucide/svelte/icons/package';
	import Hammer from '@lucide/svelte/icons/hammer';
	import Settings from '@lucide/svelte/icons/settings';
	import LogOut from '@lucide/svelte/icons/log-out';
	import SunMoon from '@lucide/svelte/icons/sun-moon';
	import Sun from '@lucide/svelte/icons/sun';
	import Moon from '@lucide/svelte/icons/moon';
	import Download from '@lucide/svelte/icons/download';

	let { data, children } = $props();

	/** The theme button cycles: follow the system, then light, then dark. */
	const themes = {
		system: { label: 'System', icon: SunMoon, next: 'light' },
		light: { label: 'Light', icon: Sun, next: 'dark' },
		dark: { label: 'Dark', icon: Moon, next: 'system' }
	} as const;
	const theme = $derived(themes[userPrefersMode.current]);

	const nav = [
		{ href: '/', label: 'Dashboard', icon: LayoutDashboard },
		{ href: '/apps', label: 'Apps', icon: Smartphone },
		{ href: '/sources', label: 'Patch sources', icon: Package },
		{ href: '/builds', label: 'Builds', icon: Hammer },
		{ href: '/settings', label: 'Settings', icon: Settings }
	];

	const active = (href: string) =>
		href === '/' ? page.url.pathname === '/' : page.url.pathname.startsWith(href);

	async function logout() {
		try {
			await api().logout();
		} catch {
			toast.error('Sign-out failed on the server; your session may still be active.');
		}
		await goto('/login');
	}
</script>

<div class="flex min-h-svh">
	<aside
		class="bg-sidebar text-sidebar-foreground sticky top-0 flex h-svh w-60 shrink-0 flex-col overflow-y-auto border-r p-3"
	>
		<div class="px-2 py-3 text-lg font-semibold tracking-tight">SuperMorph</div>
		<nav class="mt-2 grid gap-1">
			{#each nav as item (item.href)}
				<a
					href={item.href}
					class={cn(
						'flex items-center gap-2 rounded-md px-2 py-1.5 text-sm transition-colors',
						active(item.href)
							? 'bg-sidebar-accent text-sidebar-accent-foreground font-medium'
							: 'text-muted-foreground hover:bg-sidebar-accent/60 hover:text-sidebar-foreground'
					)}
				>
					<item.icon class="size-4" />
					{item.label}
				</a>
			{/each}
		</nav>
		<a
			href="/downloads"
			target="_blank"
			class="text-muted-foreground hover:bg-sidebar-accent/60 hover:text-sidebar-foreground mt-4 flex items-center gap-2 rounded-md px-2 py-1.5 text-sm"
		>
			<Download class="size-4" />
			Public downloads
		</a>
		<div class="mt-auto flex items-center justify-between gap-2 border-t px-2 pt-3">
			<span class="text-muted-foreground truncate text-sm">{data.me.username}</span>
			<div class="flex">
				<Button
					variant="ghost"
					size="icon"
					onclick={() => setMode(theme.next)}
					aria-label="Theme: {theme.label}. Switch to {themes[theme.next].label}"
					title="Theme: {theme.label}"
				>
					<theme.icon />
				</Button>
				<Button variant="ghost" size="icon" onclick={logout} aria-label="Sign out">
					<LogOut />
				</Button>
			</div>
		</div>
	</aside>
	<main class="min-w-0 flex-1 p-8">{@render children()}</main>
</div>
