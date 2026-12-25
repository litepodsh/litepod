<script lang="ts">
	import { getErrorMessage } from '#lib/utils/error-message.js';
	import AuthPanel from '#lib/components/auth/auth-panel.svelte';
	import TotpInput from '#lib/components/custom/totp-input.svelte';
	import { onMount, tick } from 'svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { t } from '#lib/i18n/index.svelte.js';
	import {
		confirmEmailVerification,
		resendEmailVerification,
		type PendingEmailVerification,
	} from '#lib/clients/auth-client.js';

	let pending = $state<PendingEmailVerification | null>(null);
	let message = $state('');
	let loading = $state(false);
	let now = $state(Date.now() / 1000);
	let verified = $state(false);
	let emailFromUrl = $state('');

	let code = $state('');
	let codeInput = $state<HTMLInputElement | null>(null);

	onMount(() => {
		emailFromUrl = new URLSearchParams(window.location.search).get('email') ?? '';
		try {
			pending = JSON.parse(sessionStorage.getItem('pending-email-verification') ?? 'null');
		} catch {
			pending = null;
		}
		if (!emailFromUrl && pending?.email) emailFromUrl = pending.email;
		if (pending && pending.email !== emailFromUrl) pending = null;
		// `reactivating` is always false on the wire now — a true would have told the
		// browser that this address has a deactivated account. The message stays generic.
		const timer = window.setInterval(() => (now = Date.now() / 1000), 1000);
		void tick().then(() => codeInput?.focus());
		return () => window.clearInterval(timer);
	});

	async function handleSubmit(event: Event) {
		event.preventDefault();
		if (loading || !emailFromUrl) return;
		if (code.length !== 6) {
			message = t('auth.verify_email.code_incomplete');
			return;
		}
		loading = true;
		try {
			const result = await confirmEmailVerification(emailFromUrl, code.toUpperCase());
			verified = true;
			message = result.reactivated
				? t('auth.verify_email.restored')
				: t('auth.verify_email.email_verified');
		} catch (err) {
			message = getErrorMessage(err, t('auth.verify_email.invalid_code'));
		} finally {
			loading = false;
			await tick();
			codeInput?.focus();
		}
	}

	async function resend() {
		if (
			!pending ||
			loading ||
			pending.accepted_deliveries >= 4 ||
			pending.resend_available_at > now
		)
			return;
		loading = true;
		try {
			await resendEmailVerification(pending.email);
			pending = {
				...pending,
				accepted_deliveries: pending.accepted_deliveries + 1,
				resend_available_at: Math.floor(Date.now() / 1000) + 60,
			};
			sessionStorage.setItem('pending-email-verification', JSON.stringify(pending));
			message = t('auth.verify_email.new_code_sent');
			code = '';
		} catch {
			message = t('auth.verify_email.resend_unavailable');
		} finally {
			loading = false;
			await tick();
			codeInput?.focus();
		}
	}
</script>

<AuthPanel heading={t('auth.verify_email.verify_email')}>
	{#if !verified && emailFromUrl}
		<p class="mt-3 max-w-sm text-balance text-muted-foreground">
			{t('auth.verify_email.waiting_for_code')}
		</p>
		<p class="mt-1 font-medium">{emailFromUrl}</p>
		<form onsubmit={handleSubmit} class="mt-6 flex w-full max-w-sm flex-col items-center gap-4">
			<label class="sr-only" for="email-code">{t('auth.login.code')}</label>
			<TotpInput
				emailCode
				inputId="email-code"
				bind:inputRef={codeInput}
				bind:value={code}
				disabled={loading}
				aria-describedby="verification-message" />
			<p id="verification-message" role="status" class="text-sm empty:hidden">{message}</p>
			<Button type="submit" class="h-12 w-full text-base" disabled={loading || code.length !== 6}>
				{loading ? t('auth.verify_email.verifying') : t('auth.verify_email.verify_code')}
			</Button>
			{#if pending}
				<Button
					class="min-h-11 w-full whitespace-normal"
					variant="outline"
					onclick={resend}
					disabled={loading ||
						pending.accepted_deliveries >= 4 ||
						pending.resend_available_at > now}>
					{pending.resend_available_at > now
						? t('auth.verify_email.resend_in', {
								seconds: Math.ceil(pending.resend_available_at - now),
							})
						: t('auth.verify_email.resend_code', {
								count: Math.max(0, 4 - pending.accepted_deliveries),
							})}
				</Button>
			{/if}
		</form>
	{:else}
		<p class="mt-3 max-w-sm text-balance text-muted-foreground" role="status">
			{verified ? message : t('auth.verify_email.missing_email')}
		</p>
		<Button class="mt-6 h-12 w-full max-w-sm text-base" href="/login"
			>{t('auth.verify_email.go_to_login')}</Button>
	{/if}
</AuthPanel>
