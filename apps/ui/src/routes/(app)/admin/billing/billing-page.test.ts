import { cleanup, fireEvent, render, screen, within } from '@testing-library/svelte';
import { afterEach, expect, it, vi } from 'vitest';
import {
	getAdminBillingAccounts,
	getExternalPaymentRecords,
	type AdminBillingAccount,
} from '#lib/clients/admin-billing-client.js';
import BillingPage from './+page.svelte';

vi.mock('#lib/clients/admin-billing-client.js', () => ({
	getAdminBillingAccounts: vi.fn(),
	getExternalPaymentRecords: vi.fn(),
	reconcileBilling: vi.fn(),
	assignExternalPayment: vi.fn(),
}));

afterEach(cleanup);

function account(name: string, email: string, created_at: string): AdminBillingAccount {
	return {
		user_id: `user-${name.toLowerCase()}`,
		name,
		email,
		created_at,
		status: null,
		polar_customer_id: null,
		polar_subscription_id: null,
		polar_product_id: null,
		period_starts_at: null,
		period_ends_at: null,
		grace_until: null,
	};
}

it('starts with the latest registration and sorts email independently from name', async () => {
	vi.mocked(getAdminBillingAccounts).mockResolvedValue([
		account('Alma', 'z@example.com', '2026-12-01 10:00:00'),
		account('Bruno', 'a@example.com', '2026-12-02 10:00:00'),
	]);
	vi.mocked(getExternalPaymentRecords).mockResolvedValue([]);
	render(BillingPage);

	await screen.findByRole('button', { name: 'Copy a@example.com' });
	const firstAccount = () => within(screen.getAllByRole('row')[1]);
	expect(firstAccount().getByRole('button', { name: 'Copy Bruno' })).toBeTruthy();
	await fireEvent.click(screen.getByRole('button', { name: 'User' }));
	expect(firstAccount().getByRole('button', { name: 'Copy Alma' })).toBeTruthy();
	await fireEvent.click(screen.getByRole('button', { name: 'Email' }));
	expect(firstAccount().getByRole('button', { name: 'Copy a@example.com' })).toBeTruthy();
});
