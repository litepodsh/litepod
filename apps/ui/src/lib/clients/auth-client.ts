import { ApiError, api } from './base-client';
import { invalidateOrganizationsCache } from './organization-client';
import { getPasskey } from '../utils/passkey';

export type SetupCheckResponse = {
	setup_required: boolean;
};

export type RegistrationStatusResponse = {
	setup_required: boolean;
	public_registration_open: boolean;
	is_cloud: boolean;
	/** Registration shows the Turnstile widget (cloud, release builds). */
	captcha_required: boolean;
	/** The first administrator needs the token the installer printed. */
	setup_token_required: boolean;
};

export type AuthResponse = {
	user: {
		user_id: string;
		email: string;
		name: string;
		is_sysadmin: boolean;
	};
};

export type PendingEmailVerification = {
	email: string;
	accepted_deliveries: number;
	resend_available_at: number;
	delivery_failed: boolean;
	reactivating: boolean;
};

export type MeResponse = {
	user_id: string;
	email: string;
	name: string;
	is_sysadmin: boolean;
	created_at: string;
	support_view?: { user_id: string; active: boolean };
};

export async function checkSetup(): Promise<SetupCheckResponse> {
	const resp = await api<SetupCheckResponse>('/api/v1/auth/setup');
	return resp.data!;
}

export async function getRegistrationStatus(): Promise<RegistrationStatusResponse> {
	const resp = await api<RegistrationStatusResponse>('/api/v1/auth/registration-status');
	return resp.data!;
}

export async function setup(
	name: string,
	email: string,
	password: string,
	confirmPassword: string,
	setupToken?: string,
): Promise<AuthResponse> {
	const resp = await api<AuthResponse>('/api/v1/auth/setup', {
		method: 'POST',
		body: JSON.stringify({
			name,
			email,
			password,
			confirm_password: confirmPassword,
			setup_token: setupToken,
		}),
	});
	return resp.data!;
}

export async function register(
	username: string,
	email: string,
	password: string,
	confirmPassword: string,
	turnstileToken?: string,
	acceptTerms = false,
): Promise<AuthResponse | PendingEmailVerification> {
	const resp = await api<AuthResponse | PendingEmailVerification>('/api/v1/auth/register', {
		method: 'POST',
		body: JSON.stringify({
			username,
			email,
			password,
			confirm_password: confirmPassword,
			turnstile_token: turnstileToken,
			accept_terms: acceptTerms,
		}),
	});
	return resp.data!;
}

export async function resendEmailVerification(email: string): Promise<void> {
	await api<void>('/api/v1/auth/email-verification/resend', {
		method: 'POST',
		body: JSON.stringify({ email }),
	});
}

export async function confirmEmailVerification(
	email: string,
	code: string,
): Promise<{ verified: boolean; reactivated: boolean }> {
	const resp = await api<{ verified: boolean; reactivated: boolean }>(
		'/api/v1/auth/email-verification/confirm',
		{ method: 'POST', body: JSON.stringify({ email, code }) },
	);
	return resp.data!;
}

/** Returned instead of `AuthResponse` when the account has 2FA on. No session
 *  cookie is set: the challenge has to be exchanged via `completeTotpLogin`. */
export type TotpChallenge = {
	totp_required: true;
	challenge_token: string;
	/** The account has a passkey it may use instead of the code. */
	passkey_available: boolean;
};

export type LoginResult = AuthResponse | TotpChallenge;

export function isTotpChallenge(result: LoginResult): result is TotpChallenge {
	return 'totp_required' in result && result.totp_required;
}

export async function login(
	email: string,
	password: string,
	turnstileToken?: string,
): Promise<LoginResult> {
	const resp = await api<LoginResult>('/api/v1/auth/login', {
		method: 'POST',
		body: JSON.stringify({ email, password, turnstile_token: turnstileToken }),
	});
	return resp.data!;
}

/** Why a correct sign-in was refused: a SysAdmin disabled the account. */
export type DisabledAccount = {
	/** Good for one reactivation request. Null when this instance takes none, or one is open. */
	request_token: string | null;
	/** The user already asked to be let back in. */
	requested: boolean;
};

export function disabledAccount(error: unknown): DisabledAccount | null {
	return error instanceof ApiError && error.code === 'account_disabled'
		? (error.data as DisabledAccount)
		: null;
}

export async function requestReactivation(requestToken: string, message: string): Promise<void> {
	await api<void>('/api/v1/auth/reactivation-request', {
		method: 'POST',
		body: JSON.stringify({ request_token: requestToken, message }),
	});
}

/** Second half of a 2FA login. `code` is an authenticator code or a recovery code. */
export async function completeTotpLogin(
	challengeToken: string,
	code: string,
): Promise<AuthResponse> {
	const resp = await api<AuthResponse>('/api/v1/auth/login/totp', {
		method: 'POST',
		body: JSON.stringify({ challenge_token: challengeToken, code }),
	});
	return resp.data!;
}

/** Second half of a 2FA login with a passkey. Throws if the browser prompt is
 *  cancelled or the key is refused; the challenge stays usable for a code. */
export async function completePasskeyLogin(challengeToken: string): Promise<AuthResponse> {
	const options = await api<{ publicKey: Record<string, unknown> }>(
		'/api/v1/auth/login/passkey/options',
		{ method: 'POST', body: JSON.stringify({ challenge_token: challengeToken }) },
	);
	const credential = await getPasskey(options.data!);
	const resp = await api<AuthResponse>('/api/v1/auth/login/passkey', {
		method: 'POST',
		body: JSON.stringify({ challenge_token: challengeToken, credential }),
	});
	return resp.data!;
}

/** Sign in with a passkey alone: the browser offers the ones it holds for this
 *  site, and the key verifies the user (PIN or biometric), so no password or code
 *  follows. Throws if the prompt is cancelled or the key is refused. */
export async function signInWithPasskey(): Promise<AuthResponse> {
	const start = await api<{
		challenge_token: string;
		options: { publicKey: Record<string, unknown> };
	}>('/api/v1/auth/passkey/options', { method: 'POST' });
	const { challenge_token, options } = start.data!;
	const credential = await getPasskey(options);
	const resp = await api<AuthResponse>('/api/v1/auth/passkey', {
		method: 'POST',
		body: JSON.stringify({ challenge_token, credential }),
	});
	return resp.data!;
}

/** Resolves to the identity provider's logout URL when the session came from SSO. */
export async function logout(): Promise<string | null> {
	try {
		const resp = await api<{ redirect_url: string | null }>('/api/v1/auth/logout', {
			method: 'POST',
			body: JSON.stringify({}),
		});
		return resp.data?.redirect_url ?? null;
	} finally {
		invalidateOrganizationsCache();
	}
}

export async function revokeAllSessions(): Promise<void> {
	await api<void>('/api/v1/sessions/revoke-all', { method: 'POST' });
}

export async function getMe(): Promise<MeResponse> {
	const resp = await api<MeResponse>('/api/v1/auth/me');
	return resp.data!;
}

export type UserOrganizationMembership = {
	id: string;
	name: string;
	slug: string;
	is_root: boolean;
	role_id: number;
	role_name: string;
	joined_at: string;
};

export type UserWithOrgs = {
	id: string;
	email: string;
	name: string;
	created_at: string;
	/** Locked out by a SysAdmin. */
	disabled: boolean;
	/** When a disabled user asked to be re-enabled (UTC), and what they wrote. */
	reactivation_requested_at: string | null;
	reactivation_message: string | null;
	is_sysadmin: boolean;
	/** Did something in Litepod within the last few minutes, or has a deployment or scheduled task running. */
	online: boolean;
	/** What they have running or just did, e.g. `deployment.building`, `deployment.triggered`. */
	recent_action: string | null;
	recent_action_target: string | null;
	last_login_at: string | null;
	/** Remote servers and applications in the organizations this user created. */
	remote_servers: number;
	remote_servers_ready: number;
	/** Agents with an open MCP OAuth grant right now. */
	mcp_connections: number;
	applications: number;
	applications_running: number;
	organizations: UserOrganizationMembership[];
};

export async function listUsersWithOrgs(): Promise<UserWithOrgs[]> {
	const resp = await api<UserWithOrgs[]>('/api/v1/users');
	return resp.data ?? [];
}

/** Always resolves for a well-formed address — the API answers identically whether
 *  or not an account exists, so the UI must not imply otherwise. */
export async function requestPasswordReset(email: string): Promise<void> {
	await api<void>('/api/v1/auth/password-reset/request', {
		method: 'POST',
		body: JSON.stringify({ email }),
	});
}

export async function confirmPasswordReset(
	token: string,
	password: string,
	confirmPassword: string,
): Promise<void> {
	await api<void>('/api/v1/auth/password-reset/confirm', {
		method: 'POST',
		body: JSON.stringify({ token, password, confirm_password: confirmPassword }),
	});
}
