import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, expect, it, vi } from 'vitest';
import Queue from './+page.svelte';

const api = vi.hoisted(() => ({
	listDeploymentQueue: vi.fn(),
	getDeploymentRun: vi.fn(),
	streamDeploymentQueueEvents: vi.fn(),
	cancelDeploymentQueueJob: vi.fn(),
}));
vi.mock('#lib/clients/project-client.js', () => api);
vi.mock('$app/state', () => ({ page: { params: { id: 'org' } } }));
vi.mock('#lib/utils/lazy-nerd-font.js', () => ({ loadNerdFont: vi.fn() }));
afterEach(cleanup);

const job = {
	id: 'job',
	run_id: 'run',
	application_id: 'app',
	application_name: 'Storefront',
	project_id: 'project',
	project_name: 'Shop',
	environment_id: 'env',
	organization_id: 'org',
	queued_at: 1000,
	started_at: 3000,
	status: 'building',
	source_type: 'git',
	build_method: 'railpack',
	commit_author_name: null,
	commit_author_email: null,
	branch: 'main',
};

it('keeps the selected output open on reconnect and completion, including a final error', async () => {
	const events = Object.assign(new EventTarget(), { close: vi.fn(), onopen: vi.fn() });
	api.streamDeploymentQueueEvents.mockReturnValue(events);
	api.listDeploymentQueue.mockResolvedValue([job]);
	const detail = {
		...job,
		id: job.run_id,
		job_id: job.id,
		logs: [{ sequence: 1, created_at: 3100, message: 'First line', level: 'info' }],
	};
	api.getDeploymentRun.mockResolvedValue(detail);
	render(Queue);
	await fireEvent.click(await screen.findByText('Storefront'));
	await screen.findByText('First line');
	expect(screen.getByText('View in app').getAttribute('href')).toContain('?tab=deployment&run=run');
	events.onopen();
	await waitFor(() => expect(api.getDeploymentRun).toHaveBeenCalledTimes(2));
	api.listDeploymentQueue.mockResolvedValue([
		{ ...job, status: 'failed', finished_at: 6000, sanitized_error: 'Build aborted' },
	]);
	api.getDeploymentRun.mockResolvedValue({
		...detail,
		logs: [...detail.logs, { sequence: 2, created_at: 6000, message: 'Last line', level: 'error' }],
	});
	events.dispatchEvent(
		new MessageEvent('terminal', {
			data: JSON.stringify({ job_id: job.id, kind: 'terminal', payload: 'failed' }),
		}),
	);
	await screen.findByText('Build aborted');
	await screen.findByText('Last line');
	await fireEvent.input(screen.getByLabelText('Search logs'), { target: { value: 'LAST' } });
	expect(screen.queryByText('First line')).toBeNull();
	expect(screen.getByText('Last line')).toBeTruthy();
});

it('combines status and text filters and restores all jobs when cleared', async () => {
	api.streamDeploymentQueueEvents.mockReturnValue(
		Object.assign(new EventTarget(), { close: vi.fn() }),
	);
	api.listDeploymentQueue.mockResolvedValue([
		job,
		{
			...job,
			id: 'other',
			application_name: 'Worker',
			branch: 'release',
			status: 'queued',
			started_at: null,
		},
	]);
	render(Queue);
	await screen.findByText('Worker');
	await fireEvent.change(screen.getByRole('combobox'), { target: { value: 'queued' } });
	expect(screen.queryByText('Storefront')).toBeNull();
	await fireEvent.input(screen.getByRole('searchbox'), { target: { value: 'MAIN' } });
	await fireEvent.click(screen.getByText('Clear filters'));
	expect(screen.getByText('Storefront')).toBeTruthy();
	expect(screen.getByText('Worker')).toBeTruthy();
});
