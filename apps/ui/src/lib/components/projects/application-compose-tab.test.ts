import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, expect, it, vi } from 'vitest';
import type { PortMapping } from '#lib/clients/project-client.js';
import ApplicationComposeTab from './application-compose-tab.svelte';

vi.hoisted(() => vi.stubGlobal('matchMedia', () => ({ matches: false, addEventListener() {} })));
// The ports section does not need the editor, so Monaco never finishes loading.
vi.mock('#lib/utils/lazy-nerd-font.js', () => ({ loadNerdFont: async () => {} }));
vi.mock('#lib/utils/load-monaco.js', () => ({ loadMonaco: () => new Promise(() => {}) }));
afterEach(cleanup);

const composeContent = 'services:\n  prosody:\n    image: prosody\n    restart: always\n';

function setup(composePortMappings: PortMapping[] = []) {
	const onSave = vi.fn(async (content: string, port_mappings: PortMapping[]) => ({
		content,
		port_mappings,
		catalog: null,
	}));
	render(ApplicationComposeTab, {
		busy: false,
		composeContent,
		composePortMappings,
		runtimeVariableNames: [],
		onSave,
		onDeploy: vi.fn(),
		onValidate: vi.fn(),
		onContentChange: vi.fn(),
		onCreateRuntimeVariables: vi.fn(),
	});
	return onSave;
}

it('saves a new direct port for the service', async () => {
	const onSave = setup();
	await fireEvent.click(await screen.findByRole('button', { name: 'Add port' }));
	await fireEvent.input(screen.getByLabelText('Host port'), { target: { value: '5222' } });
	await fireEvent.input(screen.getByLabelText('Container port'), { target: { value: '5222' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
	expect(onSave).toHaveBeenCalledWith(composeContent, [
		{ service: 'prosody', host_port: 5222, container_port: 5222, protocol: 'tcp' },
	]);
});

it('keeps saved UDP ports when only the file is saved', async () => {
	const saved = [
		{ service: 'prosody', host_port: 3478, container_port: 3478, protocol: 'udp' as const },
	];
	const onSave = setup(saved);
	expect((await screen.findByLabelText<HTMLInputElement>('Host port')).value).toBe('3478');
	await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
	expect(onSave).toHaveBeenCalledWith(composeContent, saved);
});
