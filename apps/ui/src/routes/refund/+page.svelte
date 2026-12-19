<script lang="ts">
	import LegalPage from '#lib/components/legal-page.svelte';
	import { t } from '#lib/i18n/index.svelte.js';
</script>

<LegalPage
	heading={t('legal.common.refund_policy')}
	updated="2026-09-18"
	selfHosted={t('legal.self_hosted.refund_description')}>
	<section>
		<h2>{t('legal.terms.refund_policy')}</h2>
		<p class="mt-3">{t('legal.terms.refund_policy_description')}</p>
	</section>
	<section>
		<h2>{t('legal.terms.refund_how')}</h2>
		<p class="mt-3">{t('legal.terms.refund_policy_how')}</p>
	</section>
	<section>
		<h2>{t('legal.terms.refund_cancellations')}</h2>
		<p class="mt-3">{t('legal.terms.refund_policy_renewals')}</p>
	</section>
	<section>
		<h2>{t('legal.terms.merchant_of_record')}</h2>
		<p class="mt-3">
			{t('legal.terms.merchant_of_record_description')}
		</p>
	</section>
	<section>
		<h2>{t('legal.terms.complaints')}</h2>
		<p class="mt-3">{t('legal.terms.complaints_description')}</p>
	</section>
	<section>
		<h2>{t('legal.terms.company_information')}</h2>
		<p class="mt-3">
			{t('legal.terms.company_information_description')}
		</p>
	</section>
	<section>
		<h2>{t('legal.terms.contact')}</h2>
		<p class="mt-3">
			{t('legal.terms.contact_description')}
			<a href="mailto:info@litepod.sh" class="underline">info@litepod.sh</a>.
		</p>
	</section>
</LegalPage>
