<script lang="ts">
	import type { HTMLInputAttributes } from 'svelte/elements';
	import PasswordToggle from './password-toggle.svelte';
	import { Input } from '#lib/components/ui/input/index.js';

	let {
		ref = $bindable(null),
		value = $bindable(''),
		id,
		disabled,
		...props
	}: Omit<HTMLInputAttributes, 'type' | 'files'> & {
		id: string;
		ref?: HTMLInputElement | null;
	} = $props();
	let visible = $state(false);
</script>

<div class="relative">
	<Input
		{...props}
		{id}
		{disabled}
		bind:ref
		bind:value
		type={visible ? 'text' : 'password'}
		class="h-12 pr-12 md:text-base" />
	<PasswordToggle
		controls={id}
		class="absolute top-1/2 right-0.5 -translate-y-1/2"
		{disabled}
		bind:visible />
</div>
