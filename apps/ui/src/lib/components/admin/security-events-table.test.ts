import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { afterEach, expect, it, vi } from 'vitest';
import { listSecurityEvents, type SecurityEvent } from '#lib/clients/admin-security-client.js';
import SecurityEventsTable from './security-events-table.svelte';

vi.mock('#lib/clients/admin-security-client.js', () => ({ listSecurityEvents: vi.fn() }));

function event(id: string, action: string): SecurityEvent {
	return {
		id,
		action,
		user_id: 'u1',
		user_name: 'Alma',
		user_email: 'alma@example.com',
		actor_user_id: null,
		actor_email: null,
		actor_token_name: null,
		metadata: null,
		source_ip: '192.0.2.1',
		user_agent: null,
		country: null,
		city: null,
		asn: null,
		flag: null,
		created_at: '2026-01-02 09:00:00',
	};
}

afterEach(() => {
	cleanup();
	vi.clearAllMocks();
});

it('sorts loaded events without changing the cursor used to load older ones', async () => {
	const page = Array.from({ length: 100 }, (_, index) =>
		event(String(100 - index), index === 0 ? 'auth.registered' : 'auth.login'),
	);
	vi.mocked(listSecurityEvents)
		.mockResolvedValueOnce(page)
		.mockResolvedValueOnce([event('0', 'auth.email_verified')]);
	render(SecurityEventsTable);

	const sort = await screen.findByRole('button', { name: 'Event' });
	const firstRow = () => within(screen.getAllByRole('row')[1]);
	expect(firstRow().getByText('auth.registered')).toBeTruthy();
	await fireEvent.click(sort);
	expect(firstRow().getByText('auth.login')).toBeTruthy();

	await fireEvent.click(screen.getByRole('button', { name: 'Load more' }));
	expect(listSecurityEvents).toHaveBeenLastCalledWith(expect.objectContaining({ before: '1' }));
	await waitFor(() => expect(firstRow().getByText('auth.email_verified')).toBeTruthy());
	expect(firstRow().getByRole('link', { name: 'Alma' }).getAttribute('href')).toBe(
		'/admin/users/u1',
	);
	expect(firstRow().getByRole('button', { name: 'Copy alma@example.com' })).toBeTruthy();
	expect(firstRow().getByRole('button', { name: 'Copy 192.0.2.1' })).toBeTruthy();
});

it('filters the selected user’s activity to sign-ins and sign-outs', async () => {
	vi.mocked(listSecurityEvents)
		.mockResolvedValueOnce([event('2', 'auth.login'), event('1', 'user.updated')])
		.mockResolvedValueOnce([event('0', 'auth.logout')]);
	render(SecurityEventsTable, { userId: 'u1' });

	await screen.findByText('auth.login');
	await fireEvent.click(screen.getByRole('switch', { name: 'Only sign-ins and sign-outs' }));
	expect(listSecurityEvents).toHaveBeenLastCalledWith(
		expect.objectContaining({ user_id: 'u1', sign_ins_and_outs: true }),
	);
	expect(await screen.findByText('auth.logout')).toBeTruthy();
	expect(screen.queryByText('user.updated')).toBeNull();
});
