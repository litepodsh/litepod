<script lang="ts">
	import { PinInput as InputOTPPrimitive } from 'bits-ui';
	import { cn } from '#lib/utils.js';

	let {
		ref = $bindable(null),
		cell,
		class: className,
		...restProps
	}: InputOTPPrimitive.CellProps = $props();
</script>

<InputOTPPrimitive.Cell
	{cell}
	bind:ref
	data-slot="input-otp-slot"
	data-filled={cell.char ? '' : undefined}
	class={cn(
		'relative flex h-12 w-8 min-w-0 items-center justify-center rounded-xs border border-foreground/20 bg-muted font-mono text-xl tabular-nums data-filled:bg-card data-active:z-10 data-active:border-ring data-active:ring-1 data-active:ring-ring aria-invalid:border-destructive',
		className,
	)}
	{...restProps}>
	{cell.char}
	{#if cell.hasFakeCaret}
		<div
			class="cn-input-otp-caret pointer-events-none absolute inset-0 flex items-center justify-center">
			<div class="h-5 w-px bg-primary motion-safe:animate-caret-blink"></div>
		</div>
	{/if}
</InputOTPPrimitive.Cell>
