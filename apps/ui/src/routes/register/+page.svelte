<script lang="ts">
	import { getErrorMessage } from '#lib/utils/error-message.js';
	import { goto } from '$app/navigation';
	import { onMount } from 'svelte';
	import { z } from 'zod';
	import AuthPanel from '#lib/components/auth/auth-panel.svelte';
	import AuthFooter from '#lib/components/auth/auth-footer.svelte';
	import NewPasswordFields from '#lib/components/auth/new-password-fields.svelte';
	import { Spinner } from '#lib/components/ui/spinner/index.js';
	import {
		FieldDescription,
		FieldGroup,
		Field,
		FieldLabel,
	} from '#lib/components/ui/field/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Checkbox } from '#lib/components/ui/checkbox/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import {
		getRegistrationStatus,
		register,
		setup,
		type RegistrationStatusResponse,
	} from '#lib/clients/auth-client.js';
	import { acceptInvitation, inspectInvitation } from '#lib/clients/invitation-client.js';
	import { ApiError, TURNSTILE_SITE_KEY } from '#lib/clients/base-client.js';
	import { registrationSubmitMode } from '#lib/utils/cloud-registration.js';
	import { loadTurnstileScript, readTurnstileToken, resetTurnstile } from '#lib/utils/turnstile.js';
	import { toast } from '#lib/utils/toast.js';
	import type { HTMLAttributes } from 'svelte/elements';
	import { t } from '#lib/i18n/index.svelte.js';

	let { class: className, ...restProps }: HTMLAttributes<HTMLDivElement> = $props();
	const id = $props.id();
	let name = $state('');
	let email = $state('');
	let password = $state('');
	let confirmPassword = $state('');
	let setupToken = $state('');
	let error = $state('');
	let loading = $state(false);
	let inviteToken = $state('');
	let checking = $state(true);
	let registrationStatus = $state<RegistrationStatusResponse | null>(null);
	let invitationUnavailable = $state(false);
	let turnstileEl = $state<HTMLDivElement | undefined>();
	/** Cloud only. The API refuses a cloud sign-up without it, so this box is a
	 *  courtesy that explains the refusal before it happens, not the check. */
	let acceptTerms = $state(false);
	const termsRequired = $derived(registrationStatus?.is_cloud ?? false);

	const statusFailed = $derived(!checking && !inviteToken && !registrationStatus);
	const closed = $derived(!inviteToken && !registrationStatus?.public_registration_open);
	const heading = $derived.by(() => {
		if (checking) return t('auth.register.checking');
		if (invitationUnavailable) return t('auth.register.invitation_unavailable');
		if (statusFailed) return t('auth.register.unavailable');
		if (closed) return t('auth.register.registration_by_invitation');
		if (inviteToken) return t('auth.register.accept_invitation');
		return registrationStatus?.is_cloud
			? t('auth.register.create_your_account_organization')
			: t('auth.register.create_first_administrator');
	});

	const schema = $derived(
		z
			.object({
				name: z.string().min(1, t('auth.register.username_required')),
				email: z.string().email(t('auth.register.invalid_email')),
				password: z.string().min(8, t('auth.register.password_short')),
				confirmPassword: z.string().min(1, t('auth.register.password_confirmation')),
			})
			.refine((data) => data.password === data.confirmPassword, {
				message: t('auth.register.password_mismatch'),
				path: ['confirmPassword'],
			}),
	);

	onMount(async () => {
		const token = new URLSearchParams(window.location.search).get('token');
		try {
			if (token) {
				inviteToken = token;
				getRegistrationStatus()
					.then((status) => (registrationStatus = status))
					.catch(() => {});
				const invitation = await inspectInvitation(token);
				name = invitation.username;
				email = invitation.email;
			} else {
				registrationStatus = await getRegistrationStatus();
				if (registrationStatus.captcha_required) loadTurnstileScript();
			}
		} catch (err) {
			invitationUnavailable = !!token;
			error = getErrorMessage(err, t('auth.register.invalid_invitation'));
		} finally {
			checking = false;
		}
	});

	async function handleSubmit(event: SubmitEvent) {
		event.preventDefault();
		if (loading) return;
		error = '';
		const result = schema.safeParse({ name, email, password, confirmPassword });
		if (!result.success) {
			error = result.error.issues[0].message;
			return;
		}
		if (termsRequired && !acceptTerms) {
			error = t('auth.register.accept_terms_required');
			return;
		}
		loading = true;
		try {
			if (inviteToken) {
				await acceptInvitation(inviteToken, password, confirmPassword, acceptTerms);
				toast.success(t('auth.register.account_activated'));
				goto('/home');
			} else if (
				registrationStatus &&
				registrationSubmitMode(registrationStatus, false) === 'register'
			) {
				const turnstileToken = readTurnstileToken(turnstileEl);
				if (registrationStatus.captcha_required && !turnstileToken) {
					error = t('auth.register.verification_challenge');
					loading = false;
					return;
				}
				const result = await register(
					name,
					email,
					password,
					confirmPassword,
					turnstileToken,
					acceptTerms,
				);
				if ('accepted_deliveries' in result) {
					sessionStorage.setItem('pending-email-verification', JSON.stringify(result));
					goto('/verify-email');
				} else {
					toast.success(t('auth.register.account_organization_created'));
					goto('/home');
				}
			} else {
				await setup(name, email, password, confirmPassword, setupToken.trim() || undefined);
				toast.success(t('auth.register.administrator_created'));
				goto('/home');
			}
		} catch (err) {
			error =
				err instanceof ApiError && err.code === 'email_not_allowed'
					? t('auth.register.email_not_allowed')
					: getErrorMessage(err, t('auth.register.something_went_wrong'));
			if (
				/invitation (has been revoked|has expired|has already been accepted|not found)/i.test(error)
			) {
				invitationUnavailable = true;
			}
		} finally {
			if (registrationStatus?.captcha_required) resetTurnstile(turnstileEl);
			loading = false;
		}
	}
</script>

<AuthPanel centered {heading} class={className} {...restProps}>
	{#if checking}
		<Spinner class="mt-5 size-6" aria-label={heading} />
	{:else if invitationUnavailable || closed}
		{#if error}
			<p class="mt-4 text-sm text-destructive" role="alert">{error}</p>
		{:else}
			<p class="mt-4 max-w-sm text-balance text-muted-foreground">
				{t('auth.register.invitation_description')}
			</p>
		{/if}
		{#if statusFailed}
			<Button class="mt-6 min-h-11 px-5" onclick={() => location.reload()}
				>{t('auth.not_found.retry')}</Button>
		{/if}
		<Button variant={statusFailed ? 'link' : 'default'} href="/login" class="mt-4 min-h-11 px-5"
			>{t('auth.register.go_to_login')}</Button>
	{:else}
		<p class="mt-3 max-w-sm text-balance text-muted-foreground">
			{inviteToken
				? t('auth.register.set_password')
				: registrationStatus?.is_cloud
					? t('auth.register.your_account_organization')
					: t('auth.register.setup_first_administrator')}
		</p>
		<form onsubmit={handleSubmit} class="mt-6 w-full max-w-sm text-left">
			<FieldGroup class="gap-4">
				<Field class="gap-2">
					<FieldLabel for="name-{id}">{t('auth.register.username')}</FieldLabel>
					<Input
						id="name-{id}"
						class="h-12 md:text-base"
						autocomplete="nickname"
						autocapitalize="none"
						required
						disabled={loading || !!inviteToken}
						bind:value={name} />
				</Field>
				<Field class="gap-2">
					<FieldLabel for="email-{id}">{t('auth.register.email')}</FieldLabel>
					<Input
						id="email-{id}"
						class="h-12 md:text-base"
						type="email"
						autocomplete="username"
						placeholder={t('auth.login.email_placeholder')}
						required
						disabled={loading || !!inviteToken}
						bind:value={email} />
				</Field>
				<NewPasswordFields
					label={t('auth.register.password')}
					confirmLabel={t('auth.register.confirm_password')}
					disabled={loading}
					bind:password
					bind:confirmPassword />
				{#if !inviteToken && registrationStatus?.setup_token_required}
					<Field class="gap-2">
						<FieldLabel for="setup-token-{id}">{t('auth.register.setup_token')}</FieldLabel>
						<Input
							id="setup-token-{id}"
							class="h-12 md:text-base"
							type="password"
							autocomplete="off"
							required
							disabled={loading}
							aria-describedby="setup-hint"
							bind:value={setupToken} />
						<FieldDescription id="setup-hint"
							>{t('auth.register.setup_token_hint')}</FieldDescription>
					</Field>
				{/if}
				{#if termsRequired}
					<Field orientation="horizontal" class="items-start">
						<Checkbox
							id="accept-terms-{id}"
							class="mt-0.5 size-5 shrink-0"
							bind:checked={acceptTerms}
							disabled={loading} />
						<FieldLabel for="accept-terms-{id}" class="text-sm leading-relaxed font-normal">
							<span>
								{t('auth.register.accept_terms_prefix')}
								<a href="/terms" target="_blank" class="underline"
									>{t('auth.login.terms_of_service')}</a
								>,
								<a href="/acceptable-use" target="_blank" class="underline"
									>{t('auth.register.acceptable_use_policy')}</a>
								{t('auth.login.terms_connector')}
								<a href="/privacy" target="_blank" class="underline"
									>{t('auth.login.privacy_policy')}</a
								>.
							</span>
						</FieldLabel>
					</Field>
				{/if}
				{#if !inviteToken && registrationStatus?.captcha_required}
					<div
						class="cf-turnstile self-center"
						data-sitekey={TURNSTILE_SITE_KEY}
						data-action="turnstile-spin-v2"
						bind:this={turnstileEl}>
					</div>
				{/if}
				{#if error}<p class="text-sm font-medium text-destructive" role="alert">{error}</p>{/if}
				<Button
					type="submit"
					class="h-auto min-h-12 w-full py-2 text-base whitespace-normal"
					disabled={loading}>
					{loading
						? t('auth.register.save')
						: inviteToken
							? t('auth.register.activate_account')
							: registrationStatus?.is_cloud
								? t('auth.register.create_account_organization')
								: t('auth.register.create_administrator')}
				</Button>
			</FieldGroup>
		</form>
		{#if inviteToken || registrationStatus?.is_cloud}
			<Button variant="link" href="/login" class="mt-2 min-h-11 text-foreground underline"
				>{t('auth.login.back_to_sign_in')}</Button>
		{/if}
	{/if}
	{#if !checking && registrationStatus}
		<AuthFooter isCloud={registrationStatus.is_cloud} intro={t('auth.register.continue_terms')} />
	{/if}
</AuthPanel>
