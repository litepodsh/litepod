<script lang="ts">
	import LegalPage from '#lib/components/legal-page.svelte';
	import { t } from '#lib/i18n/index.svelte.js';
</script>

<LegalPage
	heading={t('legal.terms.terms_of_service')}
	updated="2026-10-31"
	selfHosted={t('legal.self_hosted.terms_description')}>
	<section>
		<h2>{t('legal.terms.acceptance')}</h2>
		<p class="mt-3">{t('legal.terms.acceptance_description')}</p>
	</section>
	<section>
		<h2>{t('legal.terms.what_is')}</h2>
		<p class="mt-3">{t('legal.terms.what_is_description')}</p>
	</section>
	<section>
		<h2>{t('legal.terms.accounts')}</h2>
		<p class="mt-3">{t('legal.terms.accounts_description')}</p>
	</section>
	<section>
		<h2>{t('legal.terms.subscriptions')}</h2>
		<p class="mt-3">{t('legal.terms.subscriptions_description')}</p>
		<p class="mt-3">{t('legal.terms.subscriptions_cancellation')}</p>
	</section>
	<section>
		<h2>{t('legal.terms.refund_policy')}</h2>
		<p class="mt-3">{t('legal.terms.refund_policy_description')}</p>
		<p class="mt-3">{t('legal.terms.refund_policy_how')}</p>
		<p class="mt-3">{t('legal.terms.refund_policy_renewals')}</p>
		<p class="mt-3">
			<a href="/refund" class="underline">{t('legal.common.refund_policy')}</a>.
		</p>
	</section>
	<section>
		<h2>{t('legal.terms.merchant_of_record')}</h2>
		<p class="mt-3">
			{t('legal.terms.merchant_of_record_description')}
		</p>
	</section>
	<section>
		<h2>{t('legal.terms.use')}</h2>
		<p class="mt-3">{t('legal.terms.use_description')}</p>
		<p class="mt-3">
			<a href="/acceptable-use" class="underline">{t('legal.common.acceptable_use_policy')}</a>.
		</p>
	</section>
	<section>
		<h2>{t('legal.terms.content')}</h2>
		<p class="mt-3">{t('legal.terms.content_description')}</p>
	</section>
	<section>
		<h2>{t('legal.terms.servers')}</h2>
		<p class="mt-3">{t('legal.terms.servers_description')}</p>
	</section>
	<section>
		<h2>{t('legal.terms.security')}</h2>
		<p class="mt-3">{t('legal.terms.security_description')}</p>
	</section>
	<section>
		<h2>{t('legal.terms.data_processing')}</h2>
		<p class="mt-3">{t('legal.terms.data_processing_description')}</p>
	</section>
	<section>
		<h2>{t('legal.terms.backups')}</h2>
		<p class="mt-3">{t('legal.terms.backups_description')}</p>
	</section>
	<section>
		<h2>{t('legal.terms.suspension')}</h2>
		<p class="mt-3">{t('legal.terms.suspension_description')}</p>
	</section>
	<section>
		<h2>{t('legal.terms.availability')}</h2>
		<p class="mt-3">{t('legal.terms.availability_description')}</p>
	</section>
	<section>
		<h2>{t('legal.terms.liability')}</h2>
		<p class="mt-3">{t('legal.terms.liability_description')}</p>
	</section>
	<section>
		<h2>{t('legal.terms.indemnity')}</h2>
		<p class="mt-3">{t('legal.terms.indemnity_description')}</p>
	</section>
	<section>
		<h2>{t('legal.terms.termination')}</h2>
		<p class="mt-3">{t('legal.terms.termination_description')}</p>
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
		<h2>{t('legal.terms.changes')}</h2>
		<p class="mt-3">{t('legal.terms.changes_description')}</p>
	</section>
	<section>
		<h2>{t('legal.terms.contact')}</h2>
		<p class="mt-3">
			{t('legal.terms.contact_description')}
			<a href="mailto:info@litepod.sh" class="underline">info@litepod.sh</a>.
		</p>
	</section>
</LegalPage>
