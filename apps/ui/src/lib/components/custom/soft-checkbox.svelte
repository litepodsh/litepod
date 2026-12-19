<script lang="ts">
	import { Checkbox as CheckboxPrimitive } from 'bits-ui';
	import CheckIcon from '@lucide/svelte/icons/check';
	import MinusIcon from '@lucide/svelte/icons/minus';
	import { cn, type WithoutChildrenOrChild } from '#lib/utils.js';

	let {
		ref = $bindable(null),
		checked = $bindable(false),
		indeterminate = $bindable(false),
		class: className,
		...restProps
	}: WithoutChildrenOrChild<CheckboxPrimitive.RootProps> = $props();
</script>

<CheckboxPrimitive.Root
	bind:ref
	bind:checked
	bind:indeterminate
	data-slot="checkbox"
	class={cn(
		'peer lp-choice grid size-4 place-items-center rounded-[5px] text-primary-foreground group-has-disabled/field:opacity-50',
		className,
	)}
	{...restProps}>
	{#snippet children({ checked, indeterminate })}
		<span aria-hidden="true" class="absolute -inset-x-3 inset-y-(--hit-y,-0.5rem)"></span>
		<span
			data-slot="checkbox-indicator"
			class="relative transition-transform duration-200 ease-(--lp-ease) {checked || indeterminate
				? 'scale-100'
				: 'scale-0'}">
			{#if indeterminate}
				<MinusIcon class="size-3.5" strokeWidth={3} />
			{:else}
				<CheckIcon class="size-3.5" strokeWidth={3} />
			{/if}
		</span>
	{/snippet}
</CheckboxPrimitive.Root>
