import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, expect, it, vi } from 'vitest';
import { getRegistrationStatus } from '#lib/clients/auth-client.js';
import Register from './+page.svelte';

vi.mock('$app/navigation', () => ({ goto: vi.fn() }));
vi.mock('#lib/clients/auth-client.js', () => ({ getRegistrationStatus: vi.fn() }));
afterEach(cleanup);

it('puts both fields before their independent visibility buttons in native tab order', async () => {
	vi.mocked(getRegistrationStatus).mockResolvedValueOnce({
		setup_required: true,
		setup_token_required: false,
		public_registration_open: true,
		is_cloud: false,
		captcha_required: false,
	});
	render(Register);
	const password = await screen.findByLabelText('Password');
	const confirmation = screen.getByLabelText('Confirm password');
	const show = screen.getByRole('button', { name: 'Show password' });
	const showConfirmation = screen.getByRole('button', { name: 'Show password confirmation' });
	const controls = Array.from(document.querySelectorAll('form input, form button'));
	const start = controls.indexOf(password);
	expect(controls.slice(start, start + 4)).toEqual([
		password,
		confirmation,
		show,
		showConfirmation,
	]);
	expect([password, confirmation, show, showConfirmation].map((el) => el.tabIndex)).toEqual([
		0, 0, 0, 0,
	]);
	await fireEvent.click(showConfirmation);
	expect(password.getAttribute('type')).toBe('password');
	expect(confirmation.getAttribute('type')).toBe('text');
});

it('uses a single column and keeps the setup token required for the first administrator', async () => {
	vi.mocked(getRegistrationStatus).mockResolvedValueOnce({
		setup_required: true,
		setup_token_required: true,
		public_registration_open: true,
		is_cloud: false,
		captcha_required: false,
	});
	render(Register);
	const token = await screen.findByLabelText('Setup token');
	expect(token.hasAttribute('required')).toBe(true);
	expect(screen.queryByRole('complementary')).toBeNull();
	expect(screen.getByRole('button', { name: 'Create administrator' })).toBeTruthy();
});

it('offers a retry instead of claiming registration is closed on a network error', async () => {
	vi.mocked(getRegistrationStatus).mockRejectedValueOnce(new Error('Offline'));
	render(Register);
	expect((await screen.findByRole('alert')).textContent).toBe('Offline');
	expect(screen.getByRole('button', { name: 'Retry' })).toBeTruthy();
	expect(screen.queryByLabelText('Password')).toBeNull();
});
