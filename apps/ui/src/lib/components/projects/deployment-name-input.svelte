<script module lang="ts">
	import { t } from '#lib/i18n/index.svelte.js';
	import {
		isReservedApplicationName,
		isReservedServiceName,
	} from '#lib/utils/compose-reserved-services.js';

	export function applicationNameError(value: string, takenNames: ReadonlySet<string>) {
		const name = value.trim();
		if (isReservedApplicationName(name))
			return t('projects.application_form.name_reserved', { name });
		if (takenNames.has(name)) return t('projects.application_form.name_taken', { name });
		return '';
	}

	export function serviceNameError(value: string) {
		return isReservedServiceName(value)
			? t('projects.application_compose.reserved_service_marker', { name: value.trim() })
			: '';
	}
</script>

<script lang="ts">
	import type { HTMLInputAttributes } from 'svelte/elements';
	import { Input } from '#lib/components/ui/input/index.js';
	import { useNameWarning } from '#lib/hooks/use-name-warning.svelte.js';

	let {
		id,
		value = $bindable(''),
		error,
		...props
	}: {
		id: string;
		value: string;
		error: string;
	} & Pick<
		HTMLInputAttributes,
		'placeholder' | 'disabled' | 'maxlength' | 'autofocus' | 'onfocus'
	> = $props();

	const showWarning = useNameWarning(() => (error ? value : ''));
</script>

<Input
	{...props}
	{id}
	bind:value
	aria-invalid={showWarning()}
	aria-describedby={showWarning() ? id + '-error' : undefined} />
{#if showWarning()}
	<p id={id + '-error'} class="text-xs text-destructive" role="alert">
		{error}
	</p>
{/if}
