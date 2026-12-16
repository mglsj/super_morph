<script lang="ts">
	import Feed from '#lib/components/activity/feed.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Card from '#lib/components/ui/card/index.js';
</script>

<div class="mx-auto grid max-w-3xl min-w-0 grid-cols-1 gap-5">
	<div class="flex flex-wrap items-center justify-between gap-2">
		<h1 class="text-2xl font-semibold tracking-tight">Notifications</h1>
		<Button href="/settings#notifications" variant="outline" size="sm">Preferences</Button>
	</div>
	<Card.Root class="gap-0 py-0"><Feed /></Card.Root>
</div>
