<script lang="ts">
	import { Button } from '#lib/components/ui/button/index.js';
	import { Field, FieldLabel } from '#lib/components/ui/field/index.js';
	import { Textarea } from '#lib/components/ui/textarea/index.js';
	import { requestReactivation, type DisabledAccount } from '#lib/clients/auth-client.js';
	import { ApiError } from '#lib/clients/base-client.js';
	import { getErrorMessage } from '#lib/utils/error-message.js';
	import { t } from '#lib/i18n/index.svelte.js';

	let {
		account,
		onBack,
	}: {
		account: DisabledAccount;
		/** Back to the sign-in form, with a reason when the request can no longer be sent. */
		onBack: (reason?: string) => void;
	} = $props();

	const id = $props.id();
	let message = $state('');
	let sending = $state(false);
	let sent = $state(false);
	let error = $state('');

	const requested = $derived(sent || account.requested);

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		if (sending || !account.request_token) return;
		sending = true;
		error = '';
		try {
			await requestReactivation(account.request_token, message.trim());
			sent = true;
		} catch (err) {
			// The token is spent or expired: only a new sign-in gives another one.
			if (err instanceof ApiError && err.status === 422) {
				onBack(t('auth.login.too_long'));
				return;
			}
			error = getErrorMessage(err, t('auth.disabled.request_failed'));
		} finally {
			sending = false;
		}
	}
</script>

<p class="mt-3 max-w-sm text-base leading-relaxed text-balance text-muted-foreground">
	{t('auth.disabled.description')}
</p>

{#if requested}
	<p class="mt-6 max-w-sm font-medium text-balance" role="status">
		{t('auth.disabled.requested')}
	</p>
{:else if account.request_token}
	<form class="mt-6 flex w-full max-w-sm flex-col gap-4 text-left" onsubmit={submit}>
		<Field class="gap-2">
			<FieldLabel for="message-{id}">{t('auth.disabled.message')}</FieldLabel>
			<Textarea
				id="message-{id}"
				class="min-h-24"
				maxlength={1000}
				placeholder={t('auth.disabled.message_placeholder')}
				disabled={sending}
				bind:value={message} />
		</Field>
		{#if error}
			<p class="text-sm font-medium text-destructive" role="alert">{error}</p>
		{/if}
		<Button type="submit" class="h-12 w-full text-base" disabled={sending}>
			{sending ? t('auth.disabled.sending') : t('auth.disabled.request')}
		</Button>
	</form>
{:else}
	<p class="mt-6 max-w-sm text-balance">{t('auth.disabled.contact_administrator')}</p>
{/if}

<Button
	variant="link"
	class="mt-2 min-h-11 text-foreground underline"
	disabled={sending}
	onclick={() => onBack()}>
	{t('auth.login.back_to_sign_in')}
</Button>
