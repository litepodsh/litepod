import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { afterEach, expect, it, vi } from 'vitest';
import {
	listAdminUsers,
	setAdminUserDisabled,
	type UserWithOrgs,
} from '#lib/clients/admin-users-client.js';
import UsersPage from './+page.svelte';

vi.mock('#lib/clients/admin-users-client.js', () => ({
	listAdminUsers: vi.fn(),
	setAdminUserDisabled: vi.fn(),
}));

function user(name: string, overrides: Partial<UserWithOrgs> = {}): UserWithOrgs {
	return {
		id: name.toLowerCase(),
		name,
		email: `${name.toLowerCase()}@example.com`,
		created_at: '2026-11-01 09:00:00',
		disabled: false,
		reactivation_requested_at: null,
		reactivation_message: null,
		is_sysadmin: false,
		online: false,
		recent_action: null,
		recent_action_target: null,
		last_login_at: null,
		remote_servers: 0,
		remote_servers_ready: 0,
		mcp_connections: 0,
		applications: 0,
		applications_running: 0,
		organizations: [],
		...overrides,
	};
}

function visibleNames() {
	return within(screen.getByRole('table'))
		.getAllByRole('link')
		.map((link) => link.textContent);
}

afterEach(() => {
	cleanup();
	vi.resetAllMocks();
	Reflect.deleteProperty(navigator, 'clipboard');
});

it('shows the newest sign-ups first and keeps the selected order across search and refresh', async () => {
	const alma = user('Alma', { online: true });
	const bruno = user('Bruno', { created_at: '2026-11-02T09:00:00Z' });
	vi.mocked(listAdminUsers).mockResolvedValue([alma, bruno]);
	render(UsersPage);
	await screen.findByRole('table');

	expect(visibleNames()).toEqual(['Bruno', 'Alma']);
	expect(screen.getByRole('columnheader', { name: 'Joined' }).getAttribute('aria-sort')).toBe(
		'descending',
	);
	await fireEvent.click(screen.getByRole('button', { name: 'Joined' }));
	expect(visibleNames()).toEqual(['Alma', 'Bruno']);

	await fireEvent.click(screen.getByRole('button', { name: 'User' }));
	await fireEvent.click(screen.getByRole('button', { name: 'User' }));
	await fireEvent.input(screen.getByRole('searchbox'), { target: { value: 'example.com' } });
	expect(visibleNames()).toEqual(['Bruno', 'Alma']);

	vi.mocked(listAdminUsers).mockResolvedValue([alma, user('Celia'), bruno]);
	await fireEvent.click(screen.getByRole('button', { name: 'Refresh' }));
	await screen.findByRole('link', { name: 'Celia' });
	expect(visibleNames()).toEqual(['Celia', 'Bruno', 'Alma']);
});

it('keeps users without a last login at the end in both directions', async () => {
	vi.mocked(listAdminUsers).mockResolvedValue([
		user('Alma'),
		user('Bruno', { last_login_at: '2026-11-01T09:00:00Z' }),
		user('Celia', { last_login_at: '2026-11-02T09:00:00Z' }),
	]);
	render(UsersPage);
	const header = await screen.findByRole('button', { name: 'Last login' });
	await fireEvent.click(header);
	expect(visibleNames()).toEqual(['Celia', 'Bruno', 'Alma']);
	await fireEvent.click(header);
	expect(visibleNames()).toEqual(['Bruno', 'Celia', 'Alma']);
});

it('sorts email, organization count, activity, resource count, and status from their headers', async () => {
	vi.mocked(listAdminUsers).mockResolvedValue([
		user('Alma', { email: 'z@example.com', disabled: true }),
		user('Bruno', {
			email: 'a@example.com',
			online: true,
			applications: 2,
			organizations: [
				{
					id: 'org',
					name: 'Platform',
					slug: 'platform',
					is_root: false,
					role_id: 1,
					role_name: 'Owner',
					joined_at: '2026-11-01 09:00:00',
				},
			],
		}),
	]);
	render(UsersPage);
	await screen.findByRole('table');

	for (const name of ['Email', 'Organizations', 'Activity', 'Resources', 'Status']) {
		const header = screen.getByRole('button', { name });
		await fireEvent.click(header);
		expect(visibleNames()).toEqual(['Bruno', 'Alma']);
		await fireEvent.click(header);
		expect(visibleNames()).toEqual(['Alma', 'Bruno']);
	}
});

it('copies each field separately and keeps the name linked to its profile', async () => {
	const writeText = vi.fn().mockResolvedValue(undefined);
	Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
	vi.mocked(listAdminUsers).mockResolvedValue([user('Alma')]);
	render(UsersPage);

	const profile = await screen.findByRole('link', { name: 'Alma' });
	expect(profile.getAttribute('href')).toBe('/admin/users/alma');
	await fireEvent.click(screen.getByRole('button', { name: 'Copy Alma' }));
	await fireEvent.click(screen.getByRole('button', { name: 'Copy alma@example.com' }));
	expect(writeText.mock.calls).toEqual([['Alma'], ['alma@example.com']]);
});

it('points out who asked to be reactivated and shows their message before enabling', async () => {
	vi.mocked(listAdminUsers).mockResolvedValue([
		user('Alma'),
		user('Bruno', {
			disabled: true,
			reactivation_requested_at: '2026-12-26 10:00:00',
			reactivation_message: 'It was a mistake',
		}),
	]);
	render(UsersPage);
	await screen.findByText('Reactivation requests: 1');

	await fireEvent.click(screen.getByRole('button', { name: 'Show requests' }));
	expect(visibleNames()).toEqual(['Bruno']);

	await fireEvent.click(screen.getByRole('button', { name: 'Enable user' }));
	const dialog = await screen.findByRole('alertdialog');
	expect(within(dialog).getByText('It was a mistake')).toBeTruthy();
	await fireEvent.click(within(dialog).getByRole('button', { name: 'Enable user' }));

	await waitFor(() => expect(visibleNames()).toEqual(['Alma', 'Bruno']));
	expect(setAdminUserDisabled).toHaveBeenCalledExactlyOnceWith('bruno', false);
	expect(screen.queryByText('Reactivation requests: 1')).toBeNull();
});
