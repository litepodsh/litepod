import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, expect, it, vi } from 'vitest';
import ConnectServerDialog from './connect-server-dialog.svelte';
import { createServer } from '#lib/clients/server-client.js';

vi.mock('#lib/utils/tab-shortcut.js', () => ({ tabShortcutDigit: () => undefined }));
vi.mock('#lib/clients/server-client.js', () => ({
	createServer: vi.fn(async () => ({ server: { id: 'remote' } })),
	getTunnelCommand: async () => 'test setup script',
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
	await fireEvent.input(screen.getByPlaceholderText('web-01'), { target: { value: 'home' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Register and continue' }));
	expect(await screen.findByText('test setup script')).toBeTruthy();
	expect(createServer).toHaveBeenCalledWith(
		'org',
		expect.objectContaining({
			reverse_ssh: true,
			ingress_mode: 'private_relay',
			credential: { kind: 'generate' },
		}),
	);
});
