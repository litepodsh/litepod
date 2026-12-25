import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { completeTotpLogin, login } from '#lib/clients/auth-client.js';
import LoginPage from './+page.svelte';

vi.mock('$app/navigation', () => ({ goto: vi.fn() }));
vi.mock('$app/state', () => ({ page: { url: new URL('https://litepod.test/login') } }));
vi.mock('#lib/clients/auth-client.js', async (importOriginal) => ({
	...(await importOriginal<typeof import('#lib/clients/auth-client.js')>()),
	checkSetup: vi.fn().mockResolvedValue({ setup_required: false }),
	getRegistrationStatus: vi.fn().mockResolvedValue({ is_cloud: false }),
	login: vi.fn(),
	completeTotpLogin: vi.fn(),
}));

beforeEach(() => {
	// Bits UI schedules PIN autofill events that can outlive the jsdom window.
	vi.useFakeTimers({ shouldAdvanceTime: true });
	vi.stubGlobal(
		'ResizeObserver',
		class {
			observe() {}
			disconnect() {}
		},
	);
});

afterEach(() => {
	cleanup();
	vi.useRealTimers();
	vi.clearAllMocks();
	vi.unstubAllGlobals();
});

async function fillCredentials() {
	vi.mocked(login).mockResolvedValue({
		totp_required: true,
		challenge_token: 'test-challenge',
		passkey_available: false,
	});
	vi.mocked(completeTotpLogin).mockRejectedValue(new Error('Invalid code.'));
	render(LoginPage);
	await fireEvent.input(screen.getByLabelText('Email'), { target: { value: 'pat@example.com' } });
	await fireEvent.input(screen.getByLabelText('Password'), { target: { value: 'test-password' } });
}

async function enterChallenge() {
	await fillCredentials();
	await fireEvent.click(screen.getByRole('button', { name: 'Log in' }));
	return (await screen.findByRole('textbox', { name: 'Authenticator code' })) as HTMLInputElement;
}

it('keeps the email and masks the password again when returning from verification', async () => {
	await fillCredentials();
	await fireEvent.click(screen.getByRole('button', { name: 'Show password' }));
	expect(screen.getByLabelText('Password').getAttribute('type')).toBe('text');
	await fireEvent.click(screen.getByRole('button', { name: 'Log in' }));
	await fireEvent.click(await screen.findByRole('button', { name: 'Back to sign in' }));
	expect(screen.getByLabelText('Password').getAttribute('type')).toBe('password');
	expect(screen.getByDisplayValue('pat@example.com')).toBe(screen.getByLabelText('Email'));
});

it('offers native autofill and submits a complete code once, with a manual retry', async () => {
	const input = await enterChallenge();
	expect(input.autocomplete).toBe('one-time-code');
	expect(input.inputMode).toBe('numeric');
	expect(input.maxLength).toBe(6);
	expect(document.querySelectorAll('[data-slot="input-otp-slot"]')).toHaveLength(6);
	expect(document.activeElement).toBe(input);
	await fireEvent.input(input, { target: { value: '01234' } });
	expect(completeTotpLogin).not.toHaveBeenCalled();

	await fireEvent.input(input, { target: { value: '012345' } });
	await screen.findByRole('alert');
	expect(completeTotpLogin).toHaveBeenCalledExactlyOnceWith('test-challenge', '012345');

	await fireEvent.click(screen.getByRole('button', { name: 'Verify' }));
	expect(completeTotpLogin).toHaveBeenCalledTimes(2);
});

it('accepts eight-character recovery codes pasted with a separator', async () => {
	await enterChallenge();
	await fireEvent.click(screen.getByRole('button', { name: 'Use a recovery code' }));
	const input = screen.getByRole('textbox', { name: 'Recovery code' }) as HTMLInputElement;
	expect(input.maxLength).toBe(8);
	expect(document.querySelectorAll('[data-slot="input-otp-slot"]')).toHaveLength(8);
	expect(input.autocomplete).toBe('off');
	await fireEvent.paste(input, { clipboardData: { getData: () => 'h7q2-m35z' } });
	await waitFor(() =>
		expect(completeTotpLogin).toHaveBeenCalledExactlyOnceWith('test-challenge', 'H7Q2M35Z'),
	);
});

it('checks the clipboard as soon as the challenge appears', async () => {
	const original = Object.getOwnPropertyDescriptor(navigator, 'clipboard');
	Object.defineProperty(navigator, 'clipboard', {
		configurable: true,
		value: { readText: async () => '012 345' },
	});
	try {
		await enterChallenge();
		await waitFor(() =>
			expect(completeTotpLogin).toHaveBeenCalledExactlyOnceWith('test-challenge', '012345'),
		);
	} finally {
		if (original) Object.defineProperty(navigator, 'clipboard', original);
		else Reflect.deleteProperty(navigator, 'clipboard');
	}
});
