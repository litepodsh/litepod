import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, expect, it, vi } from 'vitest';
import { confirmEmailVerification } from '#lib/clients/auth-client.js';
import VerifyEmail from './+page.svelte';

vi.mock('#lib/clients/auth-client.js', () => ({
	confirmEmailVerification: vi.fn().mockResolvedValue({ verified: true, reactivated: false }),
	resendEmailVerification: vi.fn(),
}));

afterEach(() => {
	cleanup();
	sessionStorage.removeItem('pending-email-verification');
	vi.unstubAllGlobals();
});

it('accepts a pasted alphanumeric email code and waits for confirmation', async () => {
	vi.stubGlobal(
		'ResizeObserver',
		class {
			observe() {}
			disconnect() {}
		},
	);
	sessionStorage.setItem(
		'pending-email-verification',
		JSON.stringify({
			email: 'pat@example.org',
			accepted_deliveries: 1,
			resend_available_at: 0,
		}),
	);
	render(VerifyEmail);
	const input = await screen.findByRole('textbox', { name: 'Code' });
	expect(input.getAttribute('autocomplete')).toBe('one-time-code');
	expect(input.getAttribute('inputmode')).toBe('text');
	await fireEvent.paste(input, { clipboardData: { getData: () => 'a1b-2c3' } });
	expect(confirmEmailVerification).not.toHaveBeenCalled();
	await fireEvent.click(screen.getByRole('button', { name: 'Verify code' }));
	await waitFor(() =>
		expect(confirmEmailVerification).toHaveBeenCalledExactlyOnceWith('pat@example.org', 'A1B2C3'),
	);
	expect((await screen.findByRole('link', { name: 'Go to login' })).getAttribute('href')).toBe(
		'/login',
	);
});
