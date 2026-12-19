<script lang="ts">
	import type { Snippet } from 'svelte';
	import { FieldDescription } from '#lib/components/ui/field/index.js';
	import { t } from '#lib/i18n/index.svelte.js';
	let { isCloud, intro, children }: { isCloud: boolean; intro: string; children?: Snippet } =
		$props();
</script>

<footer class="mt-6 flex w-full max-w-sm flex-col items-center gap-2 border-t border-border pt-4">
	{@render children?.()}
	<FieldDescription class="text-center text-[0.8125rem] leading-relaxed text-pretty">
		{#if isCloud}
			{intro}
			<a href="/terms">{t('auth.login.terms_of_service')}</a>,
			<a href="/acceptable-use">{t('legal.common.acceptable_use_policy')}</a>,
			<a href="/refund">{t('auth.login.refund_policy')}</a>
			{t('auth.login.terms_connector')}
			<a href="/privacy">{t('auth.login.privacy_policy')}</a>.
		{:else}
			{t('legal.common.self_hosted_notice')}
		{/if}
	</FieldDescription>
</footer>
