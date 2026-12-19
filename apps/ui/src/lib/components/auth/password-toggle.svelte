<script lang="ts">
	import EyeIcon from '@lucide/svelte/icons/eye';
	import EyeOffIcon from '@lucide/svelte/icons/eye-off';
	import { Button } from '#lib/components/ui/button/index.js';
	import { t } from '#lib/i18n/index.svelte.js';

	let {
		controls,
		visible = $bindable(false),
		disabled,
		confirmation = false,
		class: className,
	}: {
		controls: string;
		visible: boolean;
		disabled?: boolean | null;
		confirmation?: boolean;
		class: string;
	} = $props();

	const label = $derived(
		confirmation
			? visible
				? t('auth.register.hide_confirmation')
				: t('auth.register.show_confirmation')
			: visible
				? t('auth.login.hide_password')
				: t('auth.login.show_password'),
	);
</script>

<Button
	type="button"
	variant="ghost"
	size="icon"
	class="size-11 text-muted-foreground {className}"
	{disabled}
	aria-controls={controls}
	aria-label={label}
	onclick={() => (visible = !visible)}>
	{#if visible}<EyeOffIcon />{:else}<EyeIcon />{/if}
</Button>
