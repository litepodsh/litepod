<script lang="ts">
	import { REGEXP_ONLY_DIGITS, REGEXP_ONLY_DIGITS_AND_CHARS } from 'bits-ui';
	import type { ComponentProps } from 'svelte';
	import * as InputOTP from '#lib/components/ui/input-otp/index.js';

	let {
		value = $bindable(''),
		inputRef = $bindable(null),
		recovery = false,
		emailCode = false,
		deviceCode = false,
		...props
	}: Pick<
		ComponentProps<typeof InputOTP.Root>,
		'inputRef' | 'inputId' | 'value' | 'disabled' | 'aria-describedby'
	> & { recovery?: boolean; emailCode?: boolean; deviceCode?: boolean } = $props();

	const alphanumeric = $derived(recovery || emailCode || deviceCode);
	const groupSize = $derived(deviceCode ? 5 : recovery ? 4 : 3);
</script>

<InputOTP.Root
	{...props}
	bind:value
	bind:inputRef
	name={deviceCode ? 'device-code' : recovery ? 'recovery-code' : emailCode ? 'email-code' : 'totp'}
	autocomplete={deviceCode || recovery ? 'off' : 'one-time-code'}
	autocapitalize={alphanumeric ? 'characters' : 'off'}
	inputmode={alphanumeric ? 'text' : 'numeric'}
	maxlength={groupSize * 2}
	pattern={alphanumeric ? REGEXP_ONLY_DIGITS_AND_CHARS : REGEXP_ONLY_DIGITS}
	pasteTransformer={(text) =>
		emailCode
			? text
					.toUpperCase()
					.replace(/[^A-Z0-9]/g, '')
					.slice(0, 6)
			: text.replace(/[\s-]/g, '')}
	class={deviceCode
		? 'w-fit max-w-full gap-1 [--otp-cell-width:clamp(1rem,6vw,2rem)] uppercase'
		: recovery
			? 'w-fit max-w-full gap-1.5 [--otp-cell-width:clamp(1.25rem,7vw,2.5rem)] uppercase'
			: 'w-fit max-w-full gap-1.5 [--otp-cell-width:clamp(1.5rem,9vw,3rem)] uppercase'}>
	{#snippet children({ cells })}
		<InputOTP.Group class="min-w-0 gap-1" aria-hidden="true">
			{#each cells.slice(0, groupSize) as cell}
				<InputOTP.Slot {cell} class="w-(--otp-cell-width)" />
			{/each}
		</InputOTP.Group>
		<InputOTP.Separator class="text-muted-foreground [&_svg]:size-3" aria-hidden="true" />
		<InputOTP.Group class="min-w-0 gap-1" aria-hidden="true">
			{#each cells.slice(groupSize) as cell}
				<InputOTP.Slot {cell} class="w-(--otp-cell-width)" />
			{/each}
		</InputOTP.Group>
	{/snippet}
</InputOTP.Root>
