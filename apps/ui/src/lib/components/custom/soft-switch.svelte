<script lang="ts">
	import { Switch as SwitchPrimitive } from 'bits-ui';
	import { cn, type WithoutChildrenOrChild } from '#lib/utils.js';

	let {
		ref = $bindable(null),
		class: className,
		checked = $bindable(false),
		size = 'default',
		...restProps
	}: WithoutChildrenOrChild<SwitchPrimitive.RootProps> & {
		size?: 'sm' | 'default';
	} = $props();
</script>

<SwitchPrimitive.Root
	bind:ref
	bind:checked
	data-slot="switch"
	data-size={size}
	class={cn(
		'peer lp-choice [--travel:1rem] data-[size=sm]:[--travel:0.75rem] inline-flex h-6 w-10 items-center rounded-full p-0.75 data-[size=sm]:h-5 data-[size=sm]:w-8',
		className,
	)}
	{...restProps}>
	<span aria-hidden="true" class="absolute -inset-x-3 -inset-y-2"></span>
	<SwitchPrimitive.Thumb
		data-slot="switch-thumb"
		class="relative aspect-square h-full rounded-full bg-white shadow-[inset_0_-1px_2px_rgb(0_0_0/0.14),0_1px_3px_rgb(0_0_0/0.28)] transition-transform duration-200 ease-(--lp-ease) data-[state=checked]:translate-x-(--travel) rtl:data-[state=checked]:-translate-x-(--travel)" />
</SwitchPrimitive.Root>
