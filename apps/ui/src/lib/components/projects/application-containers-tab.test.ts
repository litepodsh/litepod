import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, expect, it, vi } from 'vitest';
import ApplicationContainersTab from './application-containers-tab.svelte';

afterEach(cleanup);

const props = {
	organizationId: 'org',
	projectId: 'project',
	environmentId: 'env',
	applicationId: 'app',
	deployType: 'git',
	containerStatus: {
		container_name: 'web-release-1',
		status: 'not_found',
		label: 'Not deployed',
		internal_host: null,
		internal_port: null,
	},
	onRefresh: vi.fn(),
	onDeploy: vi.fn(),
	onComposeStart: vi.fn(),
	onComposeStop: vi.fn(),
	onMetrics: vi.fn(),
	onOpenTerminal: vi.fn(),
};

it('offers a redeploy when Podman no longer has the recorded container', async () => {
	render(ApplicationContainersTab, props);
	expect(screen.queryByText('web-release-1')).toBeNull();
	await fireEvent.click(screen.getByRole('button', { name: 'Redeploy' }));
	expect(props.onDeploy).toHaveBeenCalledWith();
});

it('keeps container actions for a stopped container that still exists', () => {
	render(ApplicationContainersTab, {
		...props,
		containerStatus: { ...props.containerStatus, status: 'exited', label: 'Stopped' },
	});
	expect(screen.getByRole('button', { name: 'Actions for web-release-1' })).toBeTruthy();
	expect(screen.queryByRole('button', { name: 'Redeploy' })).toBeNull();
});
