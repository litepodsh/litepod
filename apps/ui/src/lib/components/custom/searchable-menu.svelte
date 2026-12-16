<script lang="ts">
	import type { Snippet } from 'svelte';
	import * as Command from '#lib/components/ui/command/index.js';
	import * as Popover from '#lib/components/ui/popover/index.js';

	let {
		placeholder,
		onSearch,
		side = 'bottom',
		children,
	}: {
		placeholder: string;
		/** Manual filters return the first visible value for keyboard selection. */
		onSearch?: (query: string) => string;
		side?: 'bottom' | 'left' | 'right';
		children: Snippet;
	} = $props();
	let highlighted = $state('');
</script>

<Popover.Content
	{side}
	align="start"
	sideOffset={6}
	collisionPadding={8}
	onOpenAutoFocus={() => {
		if (onSearch) highlighted = onSearch('');
	}}
	class="w-[max(18rem,var(--bits-popover-anchor-width))] max-w-[calc(100vw-1rem)] p-0">
	<Command.Root
		bind:value={highlighted}
		shouldFilter={!onSearch}
		class="max-h-(--bits-popover-content-available-height) gap-1">
		<Command.Input
			oninput={(event) => {
				if (onSearch) highlighted = onSearch(event.currentTarget.value);
			}}
			{placeholder}
			aria-label={placeholder} />
		<Command.List
			class="max-h-80 [&_[data-slot=command-item]]:min-h-11 md:[&_[data-slot=command-item]]:min-h-9">
			{@render children()}
		</Command.List>
	</Command.Root>
</Popover.Content>
