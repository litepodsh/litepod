import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, expect, it, vi } from 'vitest';
import ConnectServerDialog from './connect-server-dialog.svelte';
import { createServer } from '#lib/clients/server-client.js';

vi.mock('#lib/utils/tab-shortcut.js', () => ({ tabShortcutDigit: () => undefined }));
vi.mock('#lib/clients/server-client.js', () => ({
	createServer: vi.fn(async () => ({ server: { id: 'remote' } })),
	getSshKeyTypes: async () => ['ed25519', 'ecdsa', 'mldsa44-ed25519'],
	getServerPublicKey: async () => ({
		public_key: 'test key',
		authorized_keys_command: "printf '%s' 'key one\nkey two'",
	}),
	getTunnelCommand: async () => 'test setup script',
	confirmHostKey: async () => ({ host_key_fingerprint: 'SHA256:test', state: 'needs_setup' }),
	preflightServer: vi
		.fn()
		.mockResolvedValueOnce({
			server: { id: 'remote' },
			observed_host_key_fingerprint: 'SHA256:test',
		})
		.mockRejectedValueOnce(new Error('Permission denied (publickey).'))
		.mockResolvedValueOnce({
			server: {
				state: 'needs_setup',
				host_key_fingerprint: 'SHA256:test',
				ssh_kex: 'mlkem768x25519-sha256',
				ssh_kex_post_quantum: true,
				facts: { capacity: {} },
			},
			observed_host_key_fingerprint: null,
		}),
}));
Element.prototype.scrollIntoView ??= () => {};
vi.hoisted(() =>
	vi.stubGlobal('matchMedia', () => ({
		matches: false,
		addEventListener: vi.fn(),
		removeEventListener: vi.fn(),
	})),
);
vi.stubGlobal(
	'ResizeObserver',
	class {
		observe() {}
		disconnect() {}
		unobserve() {}
	},
);
afterEach(cleanup);

it('registers a reverse server without an address or an inbound SSH rule', async () => {
	render(ConnectServerDialog, {
		open: true,
		organizationId: 'org',
		isSysadmin: true,
		cloudMode: false,
		reverseAvailable: true,
		onDone: vi.fn(),
	});
	expect(await screen.findByPlaceholderText('203.0.113.10')).toBeTruthy();
	await fireEvent.click(screen.getByRole('tab', { name: /Reverse SSH/ }));
	expect(screen.queryByPlaceholderText('203.0.113.10')).toBeNull();
	expect(screen.queryByText(/ufw allow/)).toBeNull();
	await fireEvent.click(screen.getByRole('checkbox', { name: /Require post-quantum/ }));
	await fireEvent.input(screen.getByPlaceholderText('web-01'), { target: { value: 'home' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Register and continue' }));
	expect(await screen.findByText('test setup script')).toBeTruthy();
	expect(createServer).toHaveBeenCalledWith(
		'org',
		expect.objectContaining({
			reverse_ssh: true,
			ingress_mode: 'private_relay',
			require_pq_kex: true,
			credential: { kind: 'auto' },
		}),
	);
});

it('offers only supported management keys for direct SSH and submits the selection', async () => {
	render(ConnectServerDialog, {
		open: true,
		organizationId: 'org',
		isSysadmin: true,
		cloudMode: false,
		onDone: vi.fn(),
	});
	await fireEvent.input(await screen.findByPlaceholderText('web-01'), {
		target: { value: 'edge' },
	});
	await fireEvent.input(screen.getByPlaceholderText('203.0.113.10'), {
		target: { value: 'example.org' },
	});
	await fireEvent.click(screen.getByRole('button', { name: 'Continue' }));
	const trigger = screen.getByLabelText('SSH management key type');
	expect(trigger.textContent).toContain('Automatic');
	await fireEvent.keyDown(trigger, { key: 'Enter' });
	const unsupported = await screen.findByRole('option', { name: /ML-DSA-87/ });
	expect(unsupported.hasAttribute('data-disabled')).toBe(true);
	await fireEvent.pointerUp(screen.getByRole('option', { name: /ML-DSA-44/ }));
	await fireEvent.click(screen.getByRole('button', { name: 'Register and continue' }));
	expect(createServer).toHaveBeenCalledWith(
		'org',
		expect.objectContaining({
			reverse_ssh: false,
			credential: { kind: 'generate', key_type: 'mldsa44-ed25519' },
		}),
	);
	const asRoot = await screen.findByText(/sudo -u litepod bash -lc/);
	expect(asRoot.textContent).toContain("key one\nkey two");
	await fireEvent.click(await screen.findByRole('button', { name: 'Test connection' }));
	await fireEvent.click(await screen.findByRole('button', { name: 'Trust this fingerprint' }));
	expect(await screen.findByText('Permission denied (publickey).')).toBeTruthy();
	expect(screen.queryByRole('button', { name: 'Install and configure' })).toBeNull();
	await fireEvent.click(screen.getByRole('button', { name: 'Retry connection' }));
	expect(await screen.findByRole('button', { name: 'Install and configure' })).toBeTruthy();
	expect(screen.getByText('mlkem768x25519-sha256')).toBeTruthy();
});
