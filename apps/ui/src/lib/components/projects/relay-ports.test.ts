import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, expect, it } from 'vitest';
import RelayPorts from './relay-ports.svelte';

afterEach(cleanup);

it('previews a loopback grant only for valid TCP bindings', async () => {
	const { container } = render(RelayPorts, { applicationId: 'app-1', services: ['chat'] });
	const [port, target] = container.querySelectorAll('input');
	await fireEvent.change(container.querySelectorAll('select')[1], { target: { value: 'chat' } });
	await fireEvent.input(target, { target: { value: '5222' } });
	for (const value of ['80', '6001', '43000', '65536']) {
		await fireEvent.input(port, { target: { value } });
		expect(container.querySelector('pre')).toBeNull();
	}
	await fireEvent.input(port, { target: { value: '15222' } });
	expect(screen.getByText(/15222:app-1:chat:5222/).textContent).toContain('127.0.0.1:15222:15222/tcp');
});

it('maps HTTPS to Caddy without granting TCP access', async () => {
	const { container } = render(RelayPorts, { applicationId: 'app-1', services: [] });
	await fireEvent.change(container.querySelector('select')!, { target: { value: 'https' } });
	await fireEvent.input(container.querySelector('input')!, { target: { value: '8448' } });
	expect(screen.getByText(/127.0.0.1:8448:443/).textContent).not.toContain('LITEPOD_TCP_RELAYS');
});

it('keeps UDP on the private host loopback', async () => {
	const { container } = render(RelayPorts, { applicationId: 'app-1', services: ['game'] });
	const [protocol, service] = container.querySelectorAll('select');
	await fireEvent.change(protocol, { target: { value: 'udp' } });
	await fireEvent.change(service, { target: { value: 'game' } });
	const [port, target] = container.querySelectorAll('input');
	await fireEvent.input(target, { target: { value: '53' } });
	await fireEvent.input(port, { target: { value: '80' } });
	expect(container.querySelector('pre')).toBeNull();
	await fireEvent.input(port, { target: { value: '10053' } });
	expect(container.querySelector('pre')?.textContent).toBe('services:\n  "game":\n    ports:\n      - "127.0.0.1:10053:53/udp"');
});
