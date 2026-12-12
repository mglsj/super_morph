<script lang="ts">
	let { title, description, step }: { title: string; description: string; step: number } = $props();
</script>

<h1 class="text-2xl font-semibold tracking-tight">{title}</h1>
<p class="text-muted-foreground mt-1">{description}</p>
<div class="text-muted-foreground mt-8 rounded-lg border border-dashed p-10 text-center text-sm">
	Arrives in build step {step} of the plan.
</div>
