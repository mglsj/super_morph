<script lang="ts">
	import { afterNavigate, goto } from '$app/navigation';
	import { page } from '$app/state';
	import AddAppDialog from './apps/add-app-dialog.svelte';
	import Layers from '@lucide/svelte/icons/layers';
	import { Button } from '#lib/components/ui/button/index.js';
	import { api } from '#lib/api/client.js';
	import * as Sidebar from '#lib/components/ui/sidebar/index.js';
	import { toast } from 'svelte-sonner';
	import LayoutDashboard from '@lucide/svelte/icons/layout-dashboard';
	import Smartphone from '@lucide/svelte/icons/smartphone';
	import Package from '@lucide/svelte/icons/package';
	import Hammer from '@lucide/svelte/icons/hammer';
	import Settings from '@lucide/svelte/icons/settings';
	import LogOut from '@lucide/svelte/icons/log-out';
	import ArrowUpRight from '@lucide/svelte/icons/arrow-up-right';
	import X from '@lucide/svelte/icons/x';
	import Download from '@lucide/svelte/icons/download';

	let { username }: { username: string } = $props();

	const sidebar = Sidebar.useSidebar();
	afterNavigate(() => sidebar.setOpenMobile(false));

	const nav = [
		{ href: '/', label: 'Dashboard', icon: LayoutDashboard },
		{ href: '/apps', label: 'Apps', icon: Smartphone },
		{ href: '/sources', label: 'Patch sources', icon: Package },
		{ href: '/builds', label: 'Builds', icon: Hammer },
		{ href: '/settings', label: 'Settings', icon: Settings },
		{ href: '/downloads', label: 'Public downloads', icon: Download }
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

<Sidebar.Root variant="inset" collapsible="icon">
	<Sidebar.Header class="h-14 flex-row items-center gap-2">
		<a href="/" aria-label="SuperMorph" class="flex items-center gap-2 text-lg font-semibold tracking-tight">
			<span class="bg-primary text-primary-foreground grid size-8 place-items-center rounded-lg"><Layers class="size-5" /></span>
			<span class="group-data-[collapsible=icon]:hidden">SuperMorph</span>
		</a>
		<Button
			variant="ghost"
			size="icon"
			class="ml-auto md:hidden"
			aria-label="Close menu"
			onclick={() => sidebar.setOpenMobile(false)}
		>
			<X />
		</Button>
	</Sidebar.Header>
	<Sidebar.Content>
		<Sidebar.Group class="flex-1">
			<AddAppDialog sidebar />

			<nav aria-label="Main" class="mt-4 flex flex-1 flex-col">
				<Sidebar.Menu class="flex-1">
					{#each nav as item (item.href)}
						{@const external = item.href === '/downloads'}
						<Sidebar.MenuItem class={item.href === '/settings' ? 'mt-auto' : ''}>
							<Sidebar.MenuButton
								isActive={active(item.href)}
								tooltipContent={item.label}
								class="h-11 gap-3 text-sidebar-foreground data-active:bg-sidebar-border/60 md:h-9"
							>
								{#snippet child({ props })}
									<a
										{...props}
										href={item.href}
										target={external ? '_blank' : undefined}
										aria-current={active(item.href) ? 'page' : undefined}
										aria-label={item.label}
									>
										<item.icon />
										<span class="group-data-[collapsible=icon]:hidden">{item.label}</span>
										{#if external}
											<ArrowUpRight class="ml-auto group-data-[collapsible=icon]:hidden" />
										{/if}
									</a>
								{/snippet}
							</Sidebar.MenuButton>
						</Sidebar.MenuItem>
					{/each}
				</Sidebar.Menu>
			</nav>
		</Sidebar.Group>
	</Sidebar.Content>
	<Sidebar.Footer class="flex-row items-center border-t group-data-[collapsible=icon]:flex-col">
		<span class="bg-sidebar-accent grid size-8 shrink-0 place-items-center rounded-full text-sm font-medium" title={username}>
			{username.slice(0, 2).toUpperCase()}
		</span>
		<span class="flex-1 truncate text-sm font-medium group-data-[collapsible=icon]:hidden">
			{username}
		</span>
		<Button variant="ghost" size="icon-sm" class="max-md:size-11" onclick={logout} aria-label="Sign out" title="Sign out">
			<LogOut />
		</Button>
	</Sidebar.Footer>
</Sidebar.Root>
