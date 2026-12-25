<script lang="ts">
	import { getErrorMessage } from '#lib/utils/error-message.js';
	import AuthPanel from '#lib/components/auth/auth-panel.svelte';
	import {
		FieldGroup,
		Field,
		FieldLabel,
		FieldDescription,
	} from '#lib/components/ui/field/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { requestPasswordReset } from '#lib/clients/auth-client.js';
	import { z } from 'zod';
	import { t } from '#lib/i18n/index.svelte.js';

	const schema = $derived(z.object({ email: z.email(t('auth.forgot_password.email_invalid')) }));

	const id = $props.id();

	let email = $state('');
	let loading = $state(false);
	let error = $state('');
	// The API answers the same for a known and an unknown address, so this screen
	// must too — anything else would turn the page into an account-existence oracle.
	let submitted = $state(false);

	async function handleSubmit(e: SubmitEvent) {
		e.preventDefault();
		const parsed = schema.safeParse({ email });
		if (!parsed.success) {
			error = parsed.error.issues[0]?.message ?? t('auth.forgot_password.email_invalid');
			return;
		}
		error = '';
		loading = true;
		try {
			await requestPasswordReset(email);
			submitted = true;
		} catch (err) {
			error = getErrorMessage(err, t('auth.forgot_password.send_failed'));
		} finally {
			loading = false;
		}
	}
</script>

<AuthPanel
	heading={submitted
		? t('auth.forgot_password.check_email')
		: t('auth.forgot_password.forgot_password')}>
	<p class="mt-3 max-w-sm text-balance text-muted-foreground" role="status">
		{submitted
			? t('auth.forgot_password.email_sent', { email })
			: t('auth.forgot_password.enter_email')}
	</p>
	{#if !submitted}
		<form onsubmit={handleSubmit} class="mt-6 w-full max-w-sm text-left">
			<FieldGroup class="gap-4">
				<Field class="gap-2">
					<FieldLabel for="email-{id}">{t('auth.forgot_password.email')}</FieldLabel>
					<Input
						id="email-{id}"
						class="h-12 md:text-base"
						type="email"
						autocomplete="email"
						required
						placeholder={t('auth.login.email_placeholder')}
						disabled={loading}
						bind:value={email} />
				</Field>
				{#if error}<p class="text-sm font-medium text-destructive" role="alert">{error}</p>{/if}
				<Button
					type="submit"
					class="h-auto min-h-12 w-full py-2 text-base whitespace-normal"
					disabled={loading}>
					{loading ? t('auth.forgot_password.sending') : t('auth.forgot_password.send_reset_link')}
				</Button>
			</FieldGroup>
		</form>
	{/if}
	<FieldDescription class="pt-6 text-center text-base">
		{#if !submitted}{t('auth.forgot_password.remembered')}{/if}
		<a class="py-3 font-medium text-foreground" href="/login">
			{submitted ? t('auth.forgot_password.back_to_sign_in') : t('auth.forgot_password.sign_in')}
		</a>
	</FieldDescription>
</AuthPanel>
