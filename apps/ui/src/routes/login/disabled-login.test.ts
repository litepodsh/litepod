import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, expect, it, vi } from 'vitest';
import { login, requestReactivation } from '#lib/clients/auth-client.js';
import { ApiError } from '#lib/clients/base-client.js';
import LoginPage from './+page.svelte';

vi.mock('$app/navigation', () => ({ goto: vi.fn() }));
vi.mock('$app/state', () => ({ page: { url: new URL('https://litepod.test/login') } }));
vi.mock('#lib/clients/auth-client.js', async (importOriginal) => ({
	...(await importOriginal<typeof import('#lib/clients/auth-client.js')>()),
	checkSetup: vi.fn().mockResolvedValue({ setup_required: false }),
	getRegistrationStatus: vi.fn().mockResolvedValue({ is_cloud: true }),
	login: vi.fn(),
	requestReactivation: vi.fn(),
}));

afterEach(() => {
	cleanup();
	vi.clearAllMocks();
});

async function signInDisabled(request_token: string | null, requested: boolean) {
	vi.mocked(login).mockRejectedValue(
		new ApiError('This account is disabled', 403, undefined, 'account_disabled', {
			request_token,
			requested,
		}),
	);
	render(LoginPage);
	await fireEvent.input(screen.getByLabelText('Email'), { target: { value: 'pat@example.com' } });
	await fireEvent.input(screen.getByLabelText('Password'), { target: { value: 'test-password' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Log in' }));
	await screen.findByRole('heading', { name: 'Your account is disabled' });
}

it('lets a disabled user ask to be reactivated', async () => {
	await signInDisabled('token', false);
	await fireEvent.input(screen.getByRole('textbox'), { target: { value: ' Please ' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Request reactivation' }));
	await screen.findByRole('status');
	expect(requestReactivation).toHaveBeenCalledExactlyOnceWith('token', 'Please');
	expect(screen.queryByRole('button', { name: 'Request reactivation' })).toBeNull();
});

it('goes back to sign in when the request can no longer be sent', async () => {
	vi.mocked(requestReactivation).mockRejectedValue(new ApiError('expired', 422));
	await signInDisabled('token', false);
	await fireEvent.click(screen.getByRole('button', { name: 'Request reactivation' }));
	expect((await screen.findByRole('alert')).textContent).toBe(
		'That took too long. Please sign in again.',
	);
	expect(screen.getByLabelText('Password')).toBeTruthy();
});

it('offers no second request, nor one where nobody would receive it', async () => {
	await signInDisabled(null, true);
	expect(screen.getByRole('status')).toBeTruthy();
	expect(screen.queryByRole('textbox')).toBeNull();
	cleanup();
	await signInDisabled(null, false);
	expect(screen.getByText('Contact your administrator to have it enabled again.')).toBeTruthy();
	expect(screen.queryByRole('textbox')).toBeNull();
});
