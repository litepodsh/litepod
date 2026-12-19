import { cleanup, render } from '@testing-library/svelte';
import { afterEach, expect, it, vi } from 'vitest';
import type { DeploymentRunDto } from '#lib/clients/project-client.js';
import ApplicationDeploymentTab from './application-deployment-tab.svelte';

afterEach(cleanup);

it('separates queue time from execution and omits execution if canceled while waiting', () => {
	const run: DeploymentRunDto = {
		id: 'done',
		source_type: 'git',
		build_method: 'railpack',
		last_error: null,
		commit_sha: null,
		commit_message: null,
		commit_author_name: null,
		commit_author_email: null,
		triggered_by: 'manual',
		mcp_client: null,
		mcp_agent: null,
		branch: null,
		job_id: 'job-1',
		actor: null,
		status: 'succeeded',
		started_at: 1000,
		execution_started_at: 6000,
		queue_ms: 5000,
		finished_at: 14000,
		duration_ms: 13000,
		replicas: [],
	};
	const { container } = render(ApplicationDeploymentTab, {
		runs: [
			{ ...run, from_cli: true, actor: { id: 'u1', name: 'Ada', email: 'ada@example.com' } },
			{ ...run, id: 'canceled', status: 'canceled', execution_started_at: null, queue_ms: 13000 },
		],
		selected: null,
		onSelect: vi.fn(),
		onDeleteRun: vi.fn(),
		onDeleteAll: vi.fn(),
		onRefresh: vi.fn(),
		onRedeploy: vi.fn(),
		onRollback: vi.fn(),
		onToggleLive: vi.fn(),
	});
	const [done, canceled] = container.querySelectorAll('ol > li');
	expect(done.textContent).toContain('ada · ada@example.com');
	expect(done.querySelector('[aria-label="Litepod CLI"]')).toBeTruthy();
	expect(canceled.querySelector('[aria-label="Litepod CLI"]')).toBeNull();
	expect(done.textContent).toMatch(/Queue\s*5s\s*Execution\s*8s/);
	expect(canceled.textContent).toMatch(/Queue\s*13s/);
	expect(canceled.textContent).not.toContain('Execution');
});
