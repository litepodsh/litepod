<script lang="ts">
	let { items }: { items: { label: string; value: string; hint?: string }[] } = $props();
</script>

<div class="@container min-w-0">
	<dl
		class="grid grid-cols-2 gap-px overflow-hidden rounded-xl border bg-border tabular-nums @2xl:grid-flow-col @2xl:auto-cols-fr @2xl:grid-cols-none @2xl:grid-rows-[auto_auto_auto]">
		{#each items as item (item.label)}
			<div
				class="row-span-3 grid min-w-0 grid-rows-subgrid gap-y-1 bg-card px-4 py-3 @max-2xl:last:odd:col-span-2">
				<dt class="self-end text-[13px] text-muted-foreground">{item.label}</dt>
				<dd class="text-xl @3xl:text-2xl font-semibold tracking-tight">{item.value}</dd>
				{#if item.hint}<dd class="text-xs text-muted-foreground">{item.hint}</dd>{/if}
			</div>
		{/each}
	</dl>
</div>
