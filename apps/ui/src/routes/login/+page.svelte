<script lang="ts">
	import { getErrorMessage } from '#lib/utils/error-message.js';
	import { goto } from '$app/navigation';
	import { onMount, tick, untrack } from 'svelte';
	import AuthPanel from '#lib/components/auth/auth-panel.svelte';
	import AccountDisabled from '#lib/components/auth/account-disabled.svelte';
	import AuthFooter from '#lib/components/auth/auth-footer.svelte';
	import PasswordInput from '#lib/components/auth/password-input.svelte';
	import TotpInput from '#lib/components/custom/totp-input.svelte';
	import { branding } from '#lib/ee/branding/branding.svelte.js';
	import {
		FieldGroup,
		Field,
		FieldLabel,
		FieldDescription,
		FieldSeparator,
	} from '#lib/components/ui/field/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import BuildingIcon from '@lucide/svelte/icons/building-2';
	import KeyRoundIcon from '@lucide/svelte/icons/key-round';
	import { passkeysSupported } from '#lib/utils/passkey.js';
	import {
		login,
		completeTotpLogin,
		completePasskeyLogin,
		signInWithPasskey,
		isTotpChallenge,
		disabledAccount,
		type DisabledAccount,
		checkSetup,
		getRegistrationStatus,
	} from '#lib/clients/auth-client.js';
	import { ApiError, TURNSTILE_SITE_KEY } from '#lib/clients/base-client.js';
	import { startSso } from '#lib/ee/sso/sso-client.js';
	import { page } from '$app/state';
	import { loadTurnstileScript, readTurnstileToken, resetTurnstile } from '#lib/utils/turnstile.js';
	import type { HTMLAttributes } from 'svelte/elements';
	import { z } from 'zod';
	import { t } from '#lib/i18n/index.svelte.js';

	const loginSchema = z.object({
		email: z.email(t('auth.login.email_invalid')),
		password: z.string().min(8, t('auth.login.password_short')),
	});

	type LoginField = keyof z.infer<typeof loginSchema>;
	type FieldErrors = Partial<Record<LoginField, string>>;

	let { class: className, ...restProps }: HTMLAttributes<HTMLDivElement> = $props();
	const id = $props.id();

	let email = $state('');
	let password = $state('');
	let passwordInput: HTMLInputElement | null = $state(null);
	let error = $state('');
	let loading = $state(false);
	let setupRequired = $state(false);
	let fieldErrors: FieldErrors = $state({});
	let hasSubmitted = $state(false);
	let isCloud = $state(false);
	// Single sign-on is self-hosted only; hidden until we know the edition.
	let ssoAvailable = $state(false);
	let ssoLoading = $state(false);
	let captchaRequired = $state(false);
	let turnstileEl = $state<HTMLDivElement | undefined>();

	// Set once the password is accepted but the account has 2FA. While it holds a
	// value the form shows the code step instead; there is no session yet.
	let totpChallenge = $state<string | null>(null);
	let totpCode = $state('');
	let totpInput = $state<HTMLInputElement | null>(null);
	let recoveryMode = $state(false);
	// Set when the sign-in was correct but the account is disabled; replaces the form.
	let disabled = $state<DisabledAccount | null>(null);
	// Plain (non-reactive): a complete code auto-submits only once per challenge; retries go through the button.
	let totpAutoSubmitted = false;
	// The account has a passkey and this browser can use one: offer it beside the code.
	let passkeyOffered = $state(false);
	// This browser can use a passkey here: offer signing in with one, no password.
	let passkeySignIn = $state(false);

	onMount(async () => {
		passkeySignIn = passkeysSupported();
		// The SSO callback lands here with the reason when sign-in failed.
		const ssoError = page.url.searchParams.get('sso_error');
		if (ssoError) error = ssoError;
		try {
			const setup = await checkSetup();
			setupRequired = setup.setup_required;
			if (setup.setup_required) {
				goto('/register');
				return;
			}
		} catch {
			// If check fails, let the user stay on the login page
		}
		try {
			isCloud = (await getRegistrationStatus()).is_cloud;
			ssoAvailable = !isCloud;
		} catch {
			// Bot-check is an enhancement, not a login blocker — stay usable if this fails.
		}
	});

	// When the tab regains focus (user returns from their authenticator app) or becomes
	// visible again, look for a freshly copied code.
	onMount(() => {
		window.addEventListener('focus', detectClipboardCode);
		const onVisibility = () => {
			if (document.visibilityState === 'visible') detectClipboardCode();
		};
		document.addEventListener('visibilitychange', onVisibility);
		return () => {
			window.removeEventListener('focus', detectClipboardCode);
			document.removeEventListener('visibilitychange', onVisibility);
		};
	});

	/** Where a successful login lands: the `next` path the 401 redirect sent, or home. */
	function afterLogin() {
		const next = page.url.searchParams.get('next');
		if (next && next.startsWith('/') && !next.startsWith('//')) {
			goto(next);
		} else {
			goto('/home');
		}
	}

	/** Swaps the form for the disabled-account screen when that is why sign-in failed. */
	function showDisabled(err: unknown): boolean {
		disabled = disabledAccount(err);
		if (!disabled) return false;
		totpChallenge = null;
		totpCode = '';
		password = '';
		return true;
	}

	async function handleSubmit(e: SubmitEvent) {
		e.preventDefault();
		if (loading) return;
		error = '';
		hasSubmitted = true;

		const result = loginSchema.safeParse({ email, password });
		if (!result.success) {
			const errors: FieldErrors = {};
			for (const issue of result.error.issues) {
				const field = issue.path[0];
				if (field === 'email' || field === 'password') {
					errors[field] = issue.message;
				}
			}
			fieldErrors = errors;
			return;
		}
		fieldErrors = {};

		loading = true;
		try {
			const turnstileToken = captchaRequired ? readTurnstileToken(turnstileEl) : undefined;
			if (captchaRequired && !turnstileToken) {
				error = t('auth.login.verification_challenge');
				return;
			}
			const result = await login(email, password, turnstileToken);
			if (isTotpChallenge(result)) {
				totpChallenge = result.challenge_token;
				recoveryMode = false;
				totpAutoSubmitted = false;
				passkeyOffered = result.passkey_available && passkeysSupported();
				error = '';
				void tick().then(() => {
					totpInput?.focus();
					detectClipboardCode();
				});
				return;
			}
			afterLogin();
		} catch (err) {
			if (showDisabled(err)) return;
			error =
				err instanceof ApiError && err.status === 401
					? t('auth.login.invalid_credentials')
					: getErrorMessage(err, t('auth.login.invalid_credentials'));
			if (err instanceof ApiError && err.captchaRequired) {
				if (!captchaRequired) loadTurnstileScript();
				captchaRequired = true;
			}
			if (captchaRequired) resetTurnstile(turnstileEl);
		} finally {
			loading = false;
		}
	}

	function handleTotpSubmit(e: SubmitEvent) {
		e.preventDefault();
		void submitTotp();
	}

	async function submitTotp() {
		if (!totpChallenge || loading || !isCompleteCode(totpCode)) return;
		error = '';
		loading = true;
		try {
			await completeTotpLogin(totpChallenge, totpCode.toUpperCase());
			afterLogin();
		} catch (err) {
			if (showDisabled(err)) return;
			// Keep the code in the field so the user can fix it and press submit.
			error = getErrorMessage(err, t('auth.login.invalid_code'));
			// A spent or expired challenge cannot be retried — send the user back
			// to the password step rather than leaving them on a dead form.
			if (err instanceof ApiError && err.status === 401) {
				totpChallenge = null;
				totpCode = '';
				password = '';
				error = t('auth.login.too_long');
			}
		} finally {
			loading = false;
			// Re-focus only after the input is re-enabled so a failed code can be
			// retyped immediately. On the 401 path the form unmounts and this no-ops.
			await tick();
			totpInput?.focus();
		}
	}

	async function submitPasskey() {
		if (!totpChallenge || loading) return;
		error = '';
		loading = true;
		try {
			await completePasskeyLogin(totpChallenge);
			afterLogin();
		} catch (err) {
			if (showDisabled(err)) return;
			// The challenge is still good for a code unless it expired (401).
			if (err instanceof ApiError && err.status === 401) {
				totpChallenge = null;
				totpCode = '';
				password = '';
				error = t('auth.login.too_long');
			} else {
				error = t('auth.login.passkey_failed');
			}
		} finally {
			loading = false;
			await tick();
			totpInput?.focus();
		}
	}

	async function handlePasskeySignIn() {
		if (loading) return;
		error = '';
		loading = true;
		try {
			await signInWithPasskey();
			afterLogin();
		} catch (err) {
			if (showDisabled(err)) return;
			// Closing the browser's prompt is a choice, not an error.
			if (!(err instanceof DOMException && err.name === 'NotAllowedError')) {
				error = err instanceof ApiError ? err.message : t('auth.login.passkey_signin_failed');
			}
		} finally {
			loading = false;
		}
	}

	function isCompleteCode(code: string) {
		return recoveryMode ? /^[a-zA-Z0-9]{8}$/.test(code) : /^\d{6}$/.test(code);
	}

	async function toggleRecoveryMode() {
		recoveryMode = !recoveryMode;
		totpCode = '';
		error = '';
		await tick();
		totpInput?.focus();
	}

	// The first complete code submits itself. Retries use the verify button.
	$effect(() => {
		if (isCompleteCode(totpCode) && !totpAutoSubmitted) {
			totpAutoSubmitted = true;
			// untrack: otherwise `loading`/`totpChallenge` become deps and a success re-submits the spent challenge (401).
			untrack(() => void submitTotp());
		}
	});

	function maskEmail(address: string) {
		const [user, domain] = address.split('@');
		if (!user || !domain) return address;
		const visible = user.slice(0, 1);
		return `${visible}${'•'.repeat(Math.max(0, user.length - visible.length))}@${domain}`;
	}

	// Auto-detect a code copied from an authenticator app (Proton Pass, 1Password…)
	// when the page regains focus, then fill it and let the effect submit it. Clipboard
	// read is permission-gated, so this is best-effort and no-ops where the browser refuses.
	function detectClipboardCode() {
		const clipboard = navigator.clipboard;
		const challenge = totpChallenge;
		const wasRecoveryMode = recoveryMode;
		if (!challenge || loading || totpCode || !clipboard) return;
		clipboard
			.readText()
			.then((text) => {
				const code = text.replace(/[\s-]/g, '');
				if (
					totpChallenge === challenge &&
					recoveryMode === wasRecoveryMode &&
					!loading &&
					!totpCode &&
					isCompleteCode(code)
				)
					totpCode = code;
			})
			.catch(() => {
				// Fall back to manual entry.
			});
	}

	/** Sends the browser to the identity provider that serves this address. */
	async function handleSso() {
		error = '';
		const parsed = loginSchema.shape.email.safeParse(email);
		if (!parsed.success) {
			hasSubmitted = true;
			fieldErrors = { email: parsed.error.issues[0]?.message };
			return;
		}
		ssoLoading = true;
		try {
			window.location.assign(await startSso(email.trim()));
		} catch (err) {
			error =
				err instanceof ApiError && err.status === 401
					? t('auth.login.sso_unavailable')
					: getErrorMessage(err, t('auth.login.sso_unavailable'));
			ssoLoading = false;
		}
	}

	function handleEmailKeydown(e: KeyboardEvent) {
		if (e.key === 'Tab' && !e.shiftKey) {
			e.preventDefault();
			passwordInput?.focus();
		}
	}

	function revalidateField(field: LoginField) {
		if (!hasSubmitted) return;

		const result = loginSchema.safeParse({ email, password });
		const issue = result.success
			? undefined
			: result.error.issues.find((candidate) => candidate.path[0] === field);

		fieldErrors = { ...fieldErrors, [field]: issue?.message };
	}
</script>

<AuthPanel
	{...restProps}
	class={className}
	heading={disabled
		? t('auth.disabled.title')
		: totpChallenge
			? t('auth.login.two_factor_authentication')
			: t('auth.login.log_in_to', { name: branding.name ?? 'Litepod' })}>
	{#if disabled}
		<AccountDisabled
			account={disabled}
			onBack={(reason = '') => {
				disabled = null;
				error = reason;
			}} />
	{:else if totpChallenge}
		<p
			id="totp-description"
			class="mt-3 max-w-sm text-base leading-relaxed text-balance text-muted-foreground">
			{recoveryMode
				? t('auth.login.recovery_code_description')
				: t('auth.login.two_factor_description')}
		</p>

		<form class="mt-6 flex w-full max-w-sm flex-col items-center gap-3" onsubmit={handleTotpSubmit}>
			<FieldLabel for="totp-{id}" class="sr-only">
				{t(recoveryMode ? 'auth.login.recovery_code' : 'auth.login.authenticator_code')}
			</FieldLabel>
			<TotpInput
				inputId="totp-{id}"
				bind:inputRef={totpInput}
				bind:value={totpCode}
				recovery={recoveryMode}
				disabled={loading}
				aria-describedby={error ? 'totp-description totp-error' : 'totp-description'} />

			{#if error}
				<p id="totp-error" class="text-sm font-medium text-destructive" role="alert">{error}</p>
			{/if}

			<div class="mt-1 flex w-full flex-col justify-center gap-2 @xl/auth:flex-row">
				<Button
					type="submit"
					class="min-h-11 px-5 @xl/auth:min-w-32"
					disabled={loading || !isCompleteCode(totpCode)}>
					{loading ? t('auth.login.verifying') : t('auth.login.verify')}
				</Button>
				{#if passkeyOffered}
					<Button
						variant="outline"
						class="min-h-11 px-5 @xl/auth:min-w-32"
						disabled={loading}
						onclick={submitPasskey}>
						<KeyRoundIcon />
						{t('auth.login.use_passkey')}
					</Button>
				{/if}
			</div>

			<Button
				variant="link"
				class="h-auto min-h-11 whitespace-normal text-foreground underline"
				disabled={loading}
				onclick={toggleRecoveryMode}>
				{t(recoveryMode ? 'auth.login.use_authenticator_code' : 'auth.login.use_recovery_code')}
			</Button>
		</form>
	{:else}
		<p class="mt-3 text-base text-muted-foreground">
			{t('auth.login.no_account')}
			<a
				class="py-3 font-medium text-foreground underline underline-offset-4 hover:text-primary"
				href="/register">{t('auth.login.sign_up')}</a>
		</p>
		<form class="mt-6 w-full max-w-sm text-left" onsubmit={handleSubmit}>
			<FieldGroup class="gap-4">
				{#if error}
					<p class="text-destructive text-sm font-medium" role="alert">{error}</p>
				{/if}

				<Field class="gap-2">
					<FieldLabel for="email-{id}">{t('auth.login.email')}</FieldLabel>
					<Input
						id="email-{id}"
						name="email"
						aria-describedby={fieldErrors.email ? `email-error-${id}` : undefined}
						class="h-12 md:text-base"
						type="email"
						autocomplete="username"
						placeholder={t('auth.login.email_placeholder')}
						disabled={loading}
						aria-invalid={fieldErrors.email ? 'true' : undefined}
						bind:value={email}
						onkeydown={handleEmailKeydown}
						oninput={() => revalidateField('email')} />
					{#if fieldErrors.email}
						<FieldDescription id="email-error-{id}" class="text-destructive" role="alert">
							{fieldErrors.email}
						</FieldDescription>
					{/if}
				</Field>

				<Field class="gap-2">
					<div class="flex flex-wrap items-center justify-between gap-x-2">
						<FieldLabel for="password-{id}">{t('auth.login.password')}</FieldLabel>
						<a
							href="/forgot-password"
							class="-mt-3 -mb-2 inline-flex min-h-11 items-center text-sm text-muted-foreground underline-offset-4 hover:text-foreground hover:underline">
							{t('auth.login.forgot_password')}
						</a>
					</div>
					<PasswordInput
						bind:ref={passwordInput}
						id="password-{id}"
						name="password"
						aria-describedby={fieldErrors.password ? `password-error-${id}` : undefined}
						autocomplete="current-password"
						disabled={loading}
						aria-invalid={fieldErrors.password ? 'true' : undefined}
						bind:value={password}
						oninput={() => revalidateField('password')} />
					{#if fieldErrors.password}
						<FieldDescription id="password-error-{id}" class="text-destructive" role="alert">
							{fieldErrors.password}
						</FieldDescription>
					{/if}
				</Field>

				{#if isCloud && captchaRequired}
					<div
						class="cf-turnstile self-center"
						data-sitekey={TURNSTILE_SITE_KEY}
						data-action="turnstile-spin-v2"
						bind:this={turnstileEl}>
					</div>
				{/if}
				<Button type="submit" class="mt-1 h-12 w-full text-base" disabled={loading}>
					{loading ? t('auth.login.logging_in') : t('auth.login.login')}
				</Button>
				{#if passkeySignIn || ssoAvailable}
					<FieldSeparator class="my-0">{t('auth.login.or')}</FieldSeparator>
					<div class="flex flex-col gap-2">
						{#if passkeySignIn}
							<Button
								variant="outline"
								class="min-h-11 whitespace-normal"
								disabled={loading}
								onclick={handlePasskeySignIn}>
								<KeyRoundIcon />
								{t('auth.login.sign_in_with_passkey')}
							</Button>
						{/if}
						{#if ssoAvailable}
							<Button
								variant="outline"
								class="min-h-11 whitespace-normal"
								disabled={loading || ssoLoading}
								onclick={handleSso}>
								<BuildingIcon />
								{ssoLoading ? t('auth.login.sso_redirecting') : t('auth.login.continue_with_sso')}
							</Button>
						{/if}
					</div>
				{/if}
			</FieldGroup>
		</form>
	{/if}

	<AuthFooter {isCloud} intro={t('auth.login.continue_terms')}>
		{#if totpChallenge}
			<p class="flex min-w-0 items-center gap-2 text-sm text-muted-foreground">
				<span aria-hidden="true" class="size-2 shrink-0 self-center bg-primary"></span>
				{t('auth.login.continue_as', { email: maskEmail(email) })}
			</p>
			<Button
				variant="link"
				class="min-h-11 text-foreground underline"
				disabled={loading}
				onclick={() => {
					totpChallenge = null;
					totpCode = '';
					error = '';
				}}>
				{t('auth.login.back_to_sign_in')}
			</Button>
			{#if isCloud}
				<FieldDescription class="text-center">
					{t('auth.login.support_contact')}
					<a href="mailto:info@litepod.sh">info@litepod.sh</a>
				</FieldDescription>
			{/if}
		{/if}
	</AuthFooter>
</AuthPanel>
