import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, expect, it, vi } from 'vitest';
import DomainFormDialog from './domain-form-dialog.svelte';
import type { DomainDto } from '#lib/clients/project-client.js';

vi.mock('#lib/clients/auth-client.js', () => ({ getMe: async () => ({ is_sysadmin: false }) }));
afterEach(cleanup);
// jsdom has no layout; bits-ui's command list scrolls the active item into view.
Element.prototype.scrollIntoView ??= () => {};
// jsdom has no matchMedia; the www-twin SoftSwitch checks reduced motion before animating.
vi.stubGlobal('matchMedia', () => ({ matches: true }));

it('keeps a saved custom certificate without resending secrets when editing a domain', async () => {
	const onSubmit = vi.fn().mockResolvedValue(undefined);
	render(DomainFormDialog, {
		open: true,
		domain: {
			id: 'domain',
			host: 'example.com',
			port: 8080,
			https: true,
			certificate_provider: 'custom',
			has_custom_certificate: true,
			certificate_id: 'cert1',
			certificate_name: 'Empresa',
		} as DomainDto,
		onSubmit,
	});
	await waitFor(() =>
		expect((screen.getAllByRole('combobox')[0] as HTMLSelectElement).value).toBe('custom'),
	);
	await fireEvent.submit(screen.getByRole('textbox', { name: 'Host' }).closest('form')!);
	await waitFor(() =>
		expect(onSubmit).toHaveBeenCalledWith(
			expect.objectContaining({
				certificate_provider: 'custom',
				https: true,
				certificate_id: 'cert1',
			}),
		),
	);
	expect(onSubmit.mock.calls[0][0]).not.toHaveProperty('private_key_pem');
	expect(onSubmit.mock.calls[0][0]).not.toHaveProperty('certificate_pem');
});

it('picks the Caddy target from a searchable dropdown and fills its declared port', async () => {
	render(DomainFormDialog, {
		open: true,
		composeServices: [
			{ name: 'API', suggested_internal_ports: [8080] },
			{ name: 'web', suggested_internal_ports: [3000] },
			{ name: 'postgres', suggested_internal_ports: [5432] },
		],
		onSubmit: vi.fn(),
	});
	await fireEvent.click(screen.getByRole('combobox', { name: 'Search Compose services' }));
	const search = await screen.findByPlaceholderText('Search services…');
	expect(screen.getByRole('option', { name: /API.*Reserved/ }).getAttribute('aria-disabled')).toBe(
		'true',
	);
	await fireEvent.input(search, { target: { value: 'postg' } });
	await waitFor(() => expect(screen.queryByRole('option', { name: /web/ })).toBeNull());
	await fireEvent.click(screen.getByRole('option', { name: /postgres/ }));
	await waitFor(() =>
		expect((screen.getByLabelText('Internal port') as HTMLInputElement).value).toBe('5432'),
	);
});

it('shows the kind label and the host on one compact header', async () => {
	render(DomainFormDialog, {
		open: true,
		domain: { id: 'd', host: 'shop.example.com', port: 80, https: false } as DomainDto,
		onSubmit: vi.fn(),
	});
	expect(await screen.findByText('Edit domain')).toBeTruthy();
	expect(screen.getByRole('heading', { name: 'shop.example.com' })).toBeTruthy();
});

it('fills the host from the sslip.io generator', async () => {
	const onRandomSslipHost = vi.fn().mockResolvedValue('litepod-ab12.203.0.113.10.sslip.io');
	render(DomainFormDialog, { open: true, onRandomSslipHost, onSubmit: vi.fn() });
	await fireEvent.click(await screen.findByRole('button', { name: /Random sslip.io/ }));
	expect(onRandomSslipHost).toHaveBeenCalledOnce();
	await waitFor(() =>
		expect((screen.getByRole('textbox', { name: 'Host' }) as HTMLInputElement).value).toBe(
			'litepod-ab12.203.0.113.10.sslip.io',
		),
	);
});

it('shows the real DNS result and checks again on demand', async () => {
	const onCheckDns = vi
		.fn()
		.mockResolvedValueOnce({
			status: 'invalid',
			resolved_addresses: ['198.51.100.7'],
			expected_addresses: ['203.0.113.10'],
			cname: null,
			cdn_provider: null,
			message: null,
		})
		.mockResolvedValueOnce({
			status: 'valid',
			resolved_addresses: ['203.0.113.10'],
			expected_addresses: ['203.0.113.10'],
			cname: null,
			cdn_provider: null,
			message: null,
		});
	render(DomainFormDialog, {
		open: true,
		domain: { id: 'd', host: 'shop.example.com', port: 80, https: false } as DomainDto,
		serverAddress: '203.0.113.10',
		onCheckDns,
		onSubmit: vi.fn(),
	});
	expect(await screen.findByText('Points somewhere else', {}, { timeout: 2000 })).toBeTruthy();
	expect(onCheckDns).toHaveBeenCalledWith('shop.example.com', null);
	expect(screen.getByText('Found: A 198.51.100.7')).toBeTruthy();
	await fireEvent.click(screen.getByRole('button', { name: 'Check again' }));
	expect(await screen.findByText('Resolves to 203.0.113.10')).toBeTruthy();
	expect(onCheckDns).toHaveBeenCalledTimes(2);
});

it('reports a failed DNS lookup instead of a status', async () => {
	const onCheckDns = vi.fn().mockRejectedValue(new Error('boom'));
	render(DomainFormDialog, {
		open: true,
		domain: { id: 'd', host: 'shop.example.com', port: 80, https: false } as DomainDto,
		onCheckDns,
		onSubmit: vi.fn(),
	});
	expect(await screen.findByText('Could not check DNS', {}, { timeout: 2000 })).toBeTruthy();
	expect(screen.getByText('boom')).toBeTruthy();
});

it('also adds the www twin with the same settings when asked', async () => {
	const onSubmit = vi.fn().mockResolvedValue(undefined);
	render(DomainFormDialog, { open: true, onSubmit });
	await fireEvent.input(screen.getByRole('textbox', { name: 'Host' }), {
		target: { value: 'Example.com' },
	});
	await fireEvent.input(screen.getByLabelText('Internal port (Caddy target)'), {
		target: { value: '8080' },
	});
	await fireEvent.click(await screen.findByLabelText('Also add www.example.com'));
	await fireEvent.submit(screen.getByRole('textbox', { name: 'Host' }).closest('form')!);
	await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(2));
	expect(onSubmit.mock.calls[0][0]).toMatchObject({ host: 'example.com', port: 8080 });
	expect(onSubmit.mock.calls[1][0]).toMatchObject({ host: 'www.example.com', port: 8080 });
	expect(onSubmit.mock.calls[1][0]).not.toHaveProperty('is_primary');
});

it('disables the twin when the app already has it', async () => {
	render(DomainFormDialog, {
		open: true,
		existingHosts: ['example.com'],
		onSubmit: vi.fn(),
	});
	await fireEvent.input(screen.getByRole('textbox', { name: 'Host' }), {
		target: { value: 'www.example.com' },
	});
	expect(await screen.findByText('This app already has that host.')).toBeTruthy();
});

it('sends the path and hides HTTPS and the www twin for a path domain', async () => {
	const onSubmit = vi.fn().mockResolvedValue(undefined);
	render(DomainFormDialog, { open: true, onSubmit });
	await fireEvent.input(screen.getByRole('textbox', { name: 'Host' }), {
		target: { value: 'example.com' },
	});
	await fireEvent.input(screen.getByRole('textbox', { name: 'Path' }), {
		target: { value: '/api' },
	});
	await fireEvent.input(screen.getByLabelText('Internal port (Caddy target)'), {
		target: { value: '8080' },
	});
	expect(screen.queryByLabelText('HTTPS')).toBeNull();
	expect(screen.queryByLabelText('Also add www.example.com')).toBeNull();
	await fireEvent.submit(screen.getByRole('textbox', { name: 'Host' }).closest('form')!);
	await waitFor(() => expect(onSubmit).toHaveBeenCalledOnce());
	expect(onSubmit.mock.calls[0][0]).toMatchObject({
		host: 'example.com',
		path: '/api',
		port: 8080,
	});
});

it('hides the path field for local hosts', async () => {
	render(DomainFormDialog, { open: true, onSubmit: vi.fn() });
	await fireEvent.input(screen.getByRole('textbox', { name: 'Host' }), {
		target: { value: 'localhost' },
	});
	expect(screen.queryByRole('textbox', { name: 'Path' })).toBeNull();
});

it('splits a pasted address into host and route', async () => {
	render(DomainFormDialog, { open: true, onSubmit: vi.fn() });
	await fireEvent.input(screen.getByRole('textbox', { name: 'Host' }), {
		target: { value: 'https://Example.com/API/' },
	});
	expect((screen.getByRole('textbox', { name: 'Host' }) as HTMLInputElement).value).toBe(
		'Example.com',
	);
	expect((screen.getByRole('textbox', { name: 'Path' }) as HTMLInputElement).value).toBe('/API');
	expect(screen.getByText('example.com/api/users reaches the app as /users.')).toBeTruthy();
});

it('opens the DNS card only once the host looks like a domain', async () => {
	render(DomainFormDialog, { open: true, onSubmit: vi.fn(), serverAddress: '203.0.113.7' });
	const hostInput = screen.getByRole('textbox', { name: 'Host' });
	// jsdom has no `inert`, so read the collapsible's state from its grid rows.
	const card = () => screen.getByText('DNS').closest('[class*="grid-template-rows"]')!.className;
	await fireEvent.input(hostInput, { target: { value: 'l' } });
	expect(card()).toContain('grid-rows-[0fr]');
	await fireEvent.input(hostInput, { target: { value: 'app.example.com' } });
	expect(card()).toContain('grid-rows-[1fr]');
});

it('focuses the host when it opens, and the route when the host is prefilled', async () => {
	render(DomainFormDialog, { open: true, onSubmit: vi.fn() });
	await waitFor(() =>
		expect(document.activeElement).toBe(screen.getByRole('textbox', { name: 'Host' })),
	);
	cleanup();
	render(DomainFormDialog, { open: true, onSubmit: vi.fn(), initialHost: 'example.com' });
	await waitFor(() =>
		expect(document.activeElement).toBe(screen.getByRole('textbox', { name: 'Path' })),
	);
});

it('turns HTTPS on and sends the grpc protocol for a gRPC server', async () => {
	const onSubmit = vi.fn().mockResolvedValue(undefined);
	render(DomainFormDialog, {
		open: true,
		domain: { id: 'domain', host: 'grpc.example.com', port: 50051, https: false } as DomainDto,
		onSubmit,
	});
	await fireEvent.click(await screen.findByRole('switch', { name: 'gRPC server' }));
	await fireEvent.submit(screen.getByRole('textbox', { name: 'Host' }).closest('form')!);
	await waitFor(() =>
		expect(onSubmit).toHaveBeenCalledWith(
			expect.objectContaining({ protocol: 'grpc', https: true, port: 50051 }),
		),
	);
});

it('keeps a saved gRPC domain on gRPC when editing it', async () => {
	const onSubmit = vi.fn().mockResolvedValue(undefined);
	render(DomainFormDialog, {
		open: true,
		domain: {
			id: 'domain',
			host: 'grpc.example.com',
			port: 50051,
			https: true,
			protocol: 'grpc',
		} as DomainDto,
		onSubmit,
	});
	await fireEvent.submit(screen.getByRole('textbox', { name: 'Host' }).closest('form')!);
	await waitFor(() =>
		expect(onSubmit).toHaveBeenCalledWith(expect.objectContaining({ protocol: 'grpc' })),
	);
});
