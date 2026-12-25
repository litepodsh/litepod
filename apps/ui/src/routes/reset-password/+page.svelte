<script lang="ts">
	import { getErrorMessage } from '#lib/utils/error-message.js';
	import { page } from '$app/state';
	import AuthPanel from '#lib/components/auth/auth-panel.svelte';
	import { FieldGroup } from '#lib/components/ui/field/index.js';
	import NewPasswordFields from '#lib/components/auth/new-password-fields.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { confirmPasswordReset } from '#lib/clients/auth-client.js';
	import { ApiError } from '#lib/clients/base-client.js';
	import { t } from '#lib/i18n/index.svelte.js';

	const token = $derived(page.url.searchParams.get('token') ?? '');

	let password = $state('');
	let confirmPassword = $state('');
	let loading = $state(false);
	let error = $state('');
	let done = $state(false);

	async function handleSubmit(e: SubmitEvent) {
		e.preventDefault();
		if (password.length < 8) {
			error = t('auth.reset_password.password_short');
			return;
		}
		if (password !== confirmPassword) {
			error = t('auth.reset_password.password_mismatch');
			return;
		}
		error = '';
		loading = true;
		try {
			await confirmPasswordReset(token, password, confirmPassword);
			done = true;
		} catch (err) {
			// 401 covers expired, already-used and never-issued alike — the API
			// deliberately does not distinguish them.
			error =
				err instanceof ApiError && err.status === 401
					? t('auth.reset_password.link_expired')
					: getErrorMessage(err, t('auth.reset_password.reset_failed'));
		} finally {
			loading = false;
		}
	}
</script>

<AuthPanel
	heading={!token
		? t('auth.reset_password.link_incomplete')
		: done
			? t('auth.reset_password.password_updated')
			: t('auth.reset_password.set_new_password')}>
	{#if !token || done}
		<p class="mt-3 max-w-sm text-balance text-muted-foreground" role="status">
			{done ? t('auth.reset_password.sessions_signed_out') : t('auth.reset_password.link_needed')}
		</p>
		<Button
			class="mt-6 h-auto min-h-12 w-full max-w-sm py-2 text-base whitespace-normal"
			href={done ? '/login' : '/forgot-password'}>
			{done ? t('auth.reset_password.go_to_sign_in') : t('auth.reset_password.request_new_link')}
		</Button>
	{:else}
		<form onsubmit={handleSubmit} class="mt-6 w-full max-w-sm text-left">
			<FieldGroup class="gap-4">
				<NewPasswordFields
					label={t('auth.reset_password.new_password')}
					confirmLabel={t('auth.reset_password.confirm_password')}
					disabled={loading}
					bind:password
					bind:confirmPassword />
				{#if error}<p class="text-sm font-medium text-destructive" role="alert">{error}</p>{/if}
				<Button
					type="submit"
					class="h-auto min-h-12 w-full py-2 text-base whitespace-normal"
					disabled={loading}>
					{loading ? t('auth.reset_password.save') : t('auth.reset_password.set_new_password')}
				</Button>
			</FieldGroup>
		</form>
		<Button variant="link" class="mt-3 min-h-11 text-foreground underline" href="/forgot-password"
			>{t('auth.reset_password.request_new_link')}</Button>
	{/if}
</AuthPanel>
