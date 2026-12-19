<script lang="ts">
	import { Field, FieldLabel } from '#lib/components/ui/field/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import PasswordToggle from './password-toggle.svelte';

	let {
		label,
		confirmLabel,
		password = $bindable(''),
		confirmPassword = $bindable(''),
		disabled,
	}: {
		label: string;
		confirmLabel: string;
		password: string;
		confirmPassword: string;
		disabled: boolean;
	} = $props();

	const id = $props.id();
	let visible = $state(false);
	let confirmVisible = $state(false);
</script>

<!-- Keep the inputs consecutive in the tab order and align each toggle with its field. -->
<div class="grid grid-cols-1 gap-y-4">
	<Field class="col-start-1 row-start-1 gap-2">
		<FieldLabel for="password-{id}">{label}</FieldLabel>
		<Input
			id="password-{id}"
			type={visible ? 'text' : 'password'}
			class="h-12 pr-12 md:text-base"
			autocomplete="new-password"
			required
			minlength={8}
			{disabled}
			bind:value={password} />
	</Field>
	<Field class="col-start-1 row-start-2 gap-2">
		<FieldLabel for="confirm-password-{id}">{confirmLabel}</FieldLabel>
		<Input
			id="confirm-password-{id}"
			type={confirmVisible ? 'text' : 'password'}
			class="h-12 pr-12 md:text-base"
			autocomplete="new-password"
			required
			{disabled}
			bind:value={confirmPassword} />
	</Field>
	<PasswordToggle
		controls="password-{id}"
		class="col-start-1 row-start-1 m-0.5 place-self-end"
		{disabled}
		bind:visible />
	<PasswordToggle
		controls="confirm-password-{id}"
		class="col-start-1 row-start-2 m-0.5 place-self-end"
		confirmation
		{disabled}
		bind:visible={confirmVisible} />
</div>
