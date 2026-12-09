import { cleanup, render, screen, within } from '@testing-library/svelte';
import { afterEach, expect, it, vi } from 'vitest';
import {
	listAdminOrganizations,
	listAdminOrganizationMembers,
} from '#lib/clients/admin-users-client.js';
import OrganizationsPage from './+page.svelte';

const route = vi.hoisted(() => ({ url: new URL('http://localhost/admin/organizations') }));
vi.mock('$app/state', () => ({ page: route }));
vi.mock('#lib/clients/admin-users-client.js', async (original) => ({
	...(await original<typeof import('#lib/clients/admin-users-client.js')>()),
	listAdminOrganizations: vi.fn(),
	listAdminOrganizationMembers: vi.fn(),
}));

const organization = {
	id: 'org-1',
	name: 'Estudio Norte',
	slug: 'estudio-norte',
	created_by: 'u1',
	creator_name: 'Alma',
	created_at: '2026-12-01 10:00:00',
	member_count: 1,
};

afterEach(() => {
	cleanup();
	vi.resetAllMocks();
});

it('shows the member count and links to the organization and creator', async () => {
	route.url = new URL('http://localhost/admin/organizations');
	vi.mocked(listAdminOrganizations).mockResolvedValue([organization]);
	render(OrganizationsPage);

	const table = await screen.findByRole('table');
	expect(within(table).getByRole('cell', { name: '1' })).toBeTruthy();
	expect(within(table).getByRole('link', { name: 'Estudio Norte' }).getAttribute('href')).toBe(
		'/admin/organizations?organization=org-1',
	);
	expect(within(table).getByRole('link', { name: 'Alma' }).getAttribute('href')).toBe(
		'/admin/users/u1',
	);
});

it('links each member to their user details', async () => {
	route.url = new URL('http://localhost/admin/organizations?organization=org-1');
	vi.mocked(listAdminOrganizations).mockResolvedValue([organization]);
	vi.mocked(listAdminOrganizationMembers).mockResolvedValue([
		{
			user_id: 'u1',
			email: 'alma@example.com',
			name: 'Alma',
			role_id: 1,
			role_name: 'Admin',
			joined_at: '2026-12-01 10:00:00',
			disabled: false,
			two_factor_enabled: null,
		},
	]);
	render(OrganizationsPage);

	expect((await screen.findByRole('link', { name: 'Alma' })).getAttribute('href')).toBe(
		'/admin/users/u1',
	);
	expect(listAdminOrganizationMembers).toHaveBeenCalledWith('org-1');
});
