<script lang="ts">
	import type { Snippet } from 'svelte';
	import CopyButton from '#lib/components/custom/copy-button.svelte';
	import { t } from '#lib/i18n/index.svelte.js';

	let { value, children }: { value: string | null | undefined; children?: Snippet } = $props();
</script>

<span class="group/field inline-flex max-w-full items-center gap-1.5">
	{#if children}
		{@render children()}
	{:else}
		<span>{value || '—'}</span>
	{/if}
	{#if value}
		<CopyButton
			{value}
			label={null}
			revealOnHover={false}
			title={`${t('common.common.copy')} ${value}`}
			errorMessage={t('common.common.copy_failed')}
			class="text-muted-foreground hover:bg-muted hover:text-foreground size-6 shrink-0 justify-center group-hover/field:opacity-100 group-focus-within/field:opacity-100 [@media(hover:hover)]:opacity-0" />
	{/if}
</span>
