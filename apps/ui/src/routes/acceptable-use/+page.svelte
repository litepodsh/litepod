<script lang="ts">
	import LegalPage from '#lib/components/legal-page.svelte';
	import { t } from '#lib/i18n/index.svelte.js';
	const sections = [
		'scope',
		'content',
		'activities',
		'platform',
		'responsibility',
		'reporting',
		'enforcement',
		'changes',
	];
</script>

<LegalPage
	heading={t('legal.acceptable_use.title')}
	updated="2026-10-07"
	selfHosted={t('legal.self_hosted.acceptable_use_description')}>
	{#each sections as section (section)}
		<section>
			<h2>{t(`legal.acceptable_use.${section}`)}</h2>
			<p class="mt-3">
				{t(`legal.acceptable_use.${section}_description`)}
			</p>
		</section>
	{/each}
</LegalPage>
