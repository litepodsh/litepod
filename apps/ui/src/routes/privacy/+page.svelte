<script lang="ts">
	import LegalPage from '#lib/components/legal-page.svelte';
	import { t } from '#lib/i18n/index.svelte.js';
</script>

<LegalPage
	heading={t('legal.privacy.privacy_policy')}
	updated="2026-11-04"
	selfHosted={t('legal.self_hosted.privacy_description')}>
	<section>
		<h2>{t('legal.privacy.controller')}</h2>
		<p class="mt-3">{t('legal.privacy.controller_description')}</p>
	</section>
	<section>
		<h2>{t('legal.privacy.overview')}</h2>
		<p class="mt-3">{t('legal.privacy.overview_description')}</p>
	</section>
	<section>
		<h2>{t('legal.privacy.account_data')}</h2>
		<p class="mt-3">{t('legal.privacy.account_intro')}</p>
		<ul class="mt-3 list-disc space-y-1 pl-5">
			<li><strong>{t('auth.register.email')}</strong> {t('legal.privacy.account_email')}</li>
			<li>
				<strong>{t('auth.register.username')}</strong>
				{t('legal.privacy.account_username')}
			</li>
			<li>
				<strong>{t('auth.register.password')}</strong>
				{t('legal.privacy.account_password')}
			</li>
			<li>{t('legal.privacy.account_two_factor')}</li>
		</ul>
	</section>
	<section>
		<h2>{t('legal.privacy.service_data')}</h2>
		<p class="mt-3">{t('legal.privacy.service_data_description')}</p>
	</section>
	<section>
		<h2>{t('legal.privacy.payment_data')}</h2>
		<p class="mt-3">{t('legal.privacy.payment_description')}</p>
	</section>
	<section>
		<h2>{t('legal.privacy.analytics')}</h2>
		<p class="mt-3">{t('legal.privacy.analytics_description')}</p>
	</section>
	<section>
		<h2>{t('legal.privacy.use_data')}</h2>
		<ul class="mt-3 list-disc space-y-1 pl-5">
			<li>{t('legal.privacy.use_data_1')}</li>
			<li>{t('legal.privacy.use_data_2')}</li>
			<li>{t('legal.privacy.use_data_3')}</li>
			<li>{t('legal.privacy.use_data_4')}</li>
		</ul>
		<p class="mt-3">{t('legal.privacy.sell_data')}</p>
	</section>
	<section>
		<h2>{t('legal.privacy.data_sharing')}</h2>
		<p class="mt-3">{t('legal.privacy.data_sharing_description')}</p>
	</section>
	<section>
		<h2>{t('legal.privacy.retention')}</h2>
		<p class="mt-3">{t('legal.privacy.retention_description')}</p>
	</section>
	<section>
		<h2>{t('legal.privacy.security')}</h2>
		<p class="mt-3">{t('legal.privacy.security_description')}</p>
	</section>
	<section>
		<h2>{t('legal.privacy.rights')}</h2>
		<p class="mt-3">{t('legal.privacy.rights_description')}</p>
	</section>
	<section>
		<h2>{t('legal.privacy.changes')}</h2>
		<p class="mt-3">{t('legal.privacy.changes_description')}</p>
	</section>
	<section>
		<h2>{t('legal.privacy.contact')}</h2>
		<p class="mt-3">
			{t('legal.privacy.contact_description')}
			<a href="mailto:info@litepod.sh" class="underline">info@litepod.sh</a>.
		</p>
	</section>
</LegalPage>
