import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import ApplicationDomainsTab from './application-domains-tab.svelte';
import type { DomainDto } from '#lib/clients/project-client.js';
import type { Server } from '#lib/clients/server-client.js';

const publicEdgeDomain: DomainDto = {
	id: 'domain-1',
	application_id: 'application-1',
	host: 'app.example.com',
	path: null,
	port: 80,
	https: true,
	https_redirect: true,
	protocol: 'http',
	is_primary: true,
	url: 'https://app.example.com',
	is_local: false,
	required_dns_target: '203.0.113.10',
	ingress_mode: 'public_edge',
	route_health: 'ready',
	route_health_reason: null,
	server_id: null,
	created_at: 1,
	updated_at: 1,
};

const publicEdgeServer: Server = {
	id: 'server-1',
	kind: 'ssh',
	name: 'Edge server',
	ingress_mode: 'public_edge',
	podman_mode: 'rootless',
	state: 'ready',
	public_address: '203.0.113.10',
	ssh_host: 'edge.example.com',
	ssh_port: 22,
	ssh_user: 'litepod',
	host_key_fingerprint: null,
	assigned_application_count: 1,
	organization_id: 'organization-1',
	role: 'deploy',
	facts: {
		os: 'linux',
		version: '24.04',
		architecture: 'x86_64',
		podman_version: '5.0',
		caddy_version: '2.8',
		swap_bytes: null,
		swap_recommended: false,
		helper: null,
		capacity: { cpu_cores: 2, memory_bytes: 1, disk_free_bytes: 1 },
	},
	last_error: null,
};

afterEach(() => {
	cleanup();
	vi.unstubAllGlobals();
});

function renderDomain(
	domain: DomainDto,
	onValidateDns = vi.fn().mockResolvedValue({
		status: 'valid' as const,
		resolved_addresses: ['203.0.113.10'],
		expected_addresses: ['203.0.113.10'],
		cdn_provider: null,
		message: null,
	}),
	server: Server = publicEdgeServer,
) {
	const { container } = render(ApplicationDomainsTab, {
		domains: [domain],
		server,
		busy: false,
		refreshing: false,
		configStale: false,
		constraints: { reserved_ports: [], taken_ports: [] },
		onValidateDns,
		onCreate: async () => domain,
		onUpdate: async () => domain,
		onDelete: async () => {},
		onGenerate: async () => {},
		onRefresh: async () => {},
		onDeploy: async () => {},
	});
	return { target: container, onValidateDns };
}

describe('ApplicationDomainsTab DNS validation', () => {
	it('shows remote DNS guidance with root and wildcard records', async () => {
		renderDomain(publicEdgeDomain);
		await fireEvent.click(screen.getByRole('button', { name: 'DNS setup help' }));
		expect(screen.getByText('Connect your domain')).toBeTruthy();
		expect(screen.getAllByText('@')).not.toHaveLength(0);
		expect(screen.getAllByText('*')).not.toHaveLength(0);
		expect(screen.getAllByText('203.0.113.10')).not.toHaveLength(0);
	});

	it('explains private relay DNS routing', async () => {
		renderDomain(
			{ ...publicEdgeDomain, ingress_mode: 'private_relay', required_dns_target: '198.51.100.10' },
			undefined,
			{ ...publicEdgeServer, ingress_mode: 'private_relay', public_address: null },
		);
		await fireEvent.click(screen.getByRole('button', { name: 'DNS setup help' }));
		expect(screen.getAllByText('198.51.100.10')).not.toHaveLength(0);
		expect(screen.getByText(/traffic is relayed privately/i)).toBeTruthy();
	});

	it('waits for a public domain before showing a private relay target', async () => {
		renderDomain(
			{ ...publicEdgeDomain, host: 'localhost', is_local: true, required_dns_target: null },
			undefined,
			{ ...publicEdgeServer, ingress_mode: 'private_relay', public_address: null },
		);
		await fireEvent.click(screen.getByRole('button', { name: 'DNS setup help' }));
		expect(screen.getByText(/Add a public domain first/i)).toBeTruthy();
	});

	it('uses a CNAME record when the public edge target is a hostname', async () => {
		renderDomain(publicEdgeDomain, undefined, {
			...publicEdgeServer,
			public_address: 'edge.example.com',
		});
		await fireEvent.click(screen.getByRole('button', { name: 'DNS setup help' }));
		expect(screen.getAllByText('CNAME')).not.toHaveLength(0);
		expect(screen.getAllByText('edge.example.com')).not.toHaveLength(0);
	});

	it('explains private-only domain limitations', async () => {
		renderDomain(
			{ ...publicEdgeDomain, ingress_mode: 'private_only', required_dns_target: null },
			undefined,
			{ ...publicEdgeServer, ingress_mode: 'private_only', public_address: null },
		);
		await fireEvent.click(screen.getByRole('button', { name: 'DNS setup help' }));
		expect(screen.getByText(/does not permit public domains/i)).toBeTruthy();
	});

	it('hides DNS guidance for the local server', () => {
		renderDomain(publicEdgeDomain, undefined, { ...publicEdgeServer, kind: 'local' });
		expect(screen.queryByRole('button', { name: 'DNS setup help' })).toBeNull();
	});

	it('validates an eligible domain and retains the result in its card', async () => {
		const { target, onValidateDns } = renderDomain(publicEdgeDomain);
		const button = [...target.querySelectorAll('button')].find((candidate) =>
			candidate.textContent?.includes('Check DNS'),
		);
		expect(button).toBeDefined();
		button!.click();
		await waitFor(() => expect(target.textContent).toContain('DNS valid'));
		expect(onValidateDns).toHaveBeenCalledWith(publicEdgeDomain.id);
	});

	it('hides validation for local and generated sslip.io domains', () => {
		const local = renderDomain({ ...publicEdgeDomain, host: 'localhost', is_local: true });
		expect(local.target.textContent).not.toContain('Check DNS');
		const generated = renderDomain({ ...publicEdgeDomain, host: 'app.203-0-113-10.sslip.io' });
		expect(generated.target.textContent).not.toContain('Check DNS');
	});

	it('displays CDN and failure results', async () => {
		const cdn = renderDomain(
			publicEdgeDomain,
			vi.fn().mockResolvedValue({
				status: 'cdn',
				resolved_addresses: ['173.245.48.5'],
				expected_addresses: ['203.0.113.10'],
				cdn_provider: 'Cloudflare',
				message: 'Domain resolves through Cloudflare.',
			}),
		);
		[...cdn.target.querySelectorAll('button')]
			.find((candidate) => candidate.textContent?.includes('Check DNS'))!
			.click();
		await waitFor(() => expect(cdn.target.textContent).toContain('DNS valid · Cloudflare'));

		const invalid = renderDomain(
			publicEdgeDomain,
			vi.fn().mockResolvedValue({
				status: 'invalid',
				resolved_addresses: ['203.0.113.11'],
				expected_addresses: ['203.0.113.10'],
				cdn_provider: null,
				message: 'Domain resolves to 203.0.113.11 but should point to 203.0.113.10.',
			}),
		);
		[...invalid.target.querySelectorAll('button')]
			.find((candidate) => candidate.textContent?.includes('Check DNS'))!
			.click();
		await waitFor(() => expect(invalid.target.textContent).toContain('DNS mismatch'));
		expect(invalid.target.textContent).toContain('should point to 203.0.113.10');
	});
});

describe('ApplicationDomainsTab routes', () => {
	const central = { ...publicEdgeDomain, ingress_mode: 'central' as const, host: 'a.example.com' };
	const routes: DomainDto[] = [
		{ ...central, id: 'v2', path: '/api/v2', is_primary: false },
		{ ...central, id: 'other', host: 'b.example.com', path: null, is_primary: false },
		{ ...central, id: 'root', path: null },
		{ ...central, id: 'api', path: '/api', is_primary: false },
	];

	function renderRoutes() {
		render(ApplicationDomainsTab, {
			domains: routes,
			server: null,
			onValidateDns: vi.fn(),
			onCreate: async () => {},
			onUpdate: async () => {},
			onDelete: async () => {},
			onGenerate: async () => {},
			onRefresh: async () => {},
			onDeploy: async () => {},
		});
	}

	it('lists each route right under its host', () => {
		renderRoutes();
		const order = screen.getAllByRole('link').map((link) => link.textContent?.replace(/\s+/g, ''));
		expect(order).toEqual([
			'b.example.com',
			'a.example.com',
			'a.example.com/api',
			'a.example.com/api/v2',
		]);
	});

	it('opens a new domain on the same host from Add route', async () => {
		renderRoutes();
		await fireEvent.click(screen.getAllByRole('button', { name: 'Add route' })[1]);
		await waitFor(() =>
			expect((screen.getByRole('textbox', { name: 'Host' }) as HTMLInputElement).value).toBe(
				'a.example.com',
			),
		);
		expect(screen.getAllByRole('button', { name: 'Add route' })).toHaveLength(2);
	});
});

it('saves a Git Compose hostname and service together and keeps the default for legacy domains', async () => {
	vi.stubGlobal('matchMedia', () => ({
		matches: false,
		addEventListener() {},
		removeEventListener() {},
	}));
	Element.prototype.scrollIntoView ??= () => {};
	const onCreate = vi.fn().mockResolvedValue(undefined);
	const onUpdate = vi.fn().mockResolvedValue(undefined);
	const onSaveComposeRoute = vi.fn();
	render(ApplicationDomainsTab, {
		domains: [publicEdgeDomain, { ...publicEdgeDomain, id: 'api', host: 'api.example.com' }],
		server: publicEdgeServer,
		gitDefault: { service: 'web', container_port: 3000 },
		composeServices: [
			{ name: 'web', suggested_internal_ports: [3000] },
			{ name: 'backend', suggested_internal_ports: [8080] },
		],
		composeRoutes: [{ domain_id: 'api', service: 'backend', container_port: 8080 }],
		onUpdate,
		onSaveComposeRoute,
		onCreate,
		onDelete: vi.fn(),
		onGenerate: vi.fn(),
		onRefresh: vi.fn(),
		onDeploy: vi.fn(),
		onValidateDns: vi.fn(),
	});
	expect(screen.getByText('web:3000')).toBeTruthy();
	expect(screen.getByText('backend:8080')).toBeTruthy();
	await fireEvent.click(screen.getByRole('button', { name: 'Edit api.example.com' }));
	const host = await screen.findByRole('textbox', { name: 'Host' });
	await fireEvent.submit(host.closest('form')!);
	await waitFor(() =>
		expect(onUpdate).toHaveBeenCalledWith(
			'api',
			expect.objectContaining({
				git_compose_service: 'backend',
				port: 8080,
				https: true,
			}),
		),
	);
	await waitFor(() => expect(screen.queryByRole('textbox', { name: 'Host' })).toBeNull());
	await fireEvent.click(screen.getByRole('button', { name: 'Add domain' }));
	const newHost = await screen.findByRole('textbox', { name: 'Host' });
	await fireEvent.input(newHost, { target: { value: 'second.example.com' } });
	await fireEvent.click(screen.getByRole('combobox', { name: 'Search Compose services' }));
	await fireEvent.click(await screen.findByRole('option', { name: /backend/ }));
	await fireEvent.submit(newHost.closest('form')!);
	await waitFor(() =>
		expect(onCreate).toHaveBeenCalledWith(
			expect.objectContaining({
				host: 'second.example.com',
				git_compose_service: 'backend',
				port: 8080,
			}),
		),
	);
	expect(onSaveComposeRoute).not.toHaveBeenCalled();
});
