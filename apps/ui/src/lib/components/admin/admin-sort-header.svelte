<script lang="ts">
	import { Button } from '#lib/components/ui/button/index.js';
	import ArrowDownIcon from '@lucide/svelte/icons/arrow-down';
	import ArrowUpIcon from '@lucide/svelte/icons/arrow-up';

	let {
		label,
		direction,
		onclick,
	}: {
		label: string;
		direction?: 'ascending' | 'descending';
		onclick: () => void;
	} = $props();
</script>

<th scope="col" class="p-2 font-medium" aria-sort={direction}>
	<Button variant="ghost" size="sm" class="px-1 {direction ? 'text-foreground' : ''}" {onclick}>
		{label}
		{#if direction === 'descending'}
			<ArrowDownIcon class="size-3.5" aria-hidden="true" />
		{:else if direction === 'ascending'}
			<ArrowUpIcon class="size-3.5" aria-hidden="true" />
		{/if}
	</Button>
</th>
