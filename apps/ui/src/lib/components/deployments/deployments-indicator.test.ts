import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { getDeploymentActivity, streamDeploymentQueueEvents } from '#lib/clients/project-client.js';
import { allowed } from '#lib/state/permissions.svelte.js';
import { api } from '#lib/clients/base-client.js';
import DeploymentsIndicator from './deployments-indicator.svelte';

// The widget carousel needs browser APIs that jsdom lacks, one of them at import time.
vi.hoisted(() => {
	class Observer {
		observe() {}
		unobserve() {}
		disconnect() {}
	}
	Object.assign(window, {
		matchMedia: () => Object.assign(new EventTarget(), { matches: false }),
		IntersectionObserver: Observer,
		ResizeObserver: Observer,
	});
	Object.assign(globalThis, { IntersectionObserver: Observer, ResizeObserver: Observer });
});

vi.mock('#lib/clients/project-client.js', () => ({
	getDeploymentActivity: vi.fn(),
	listDeploymentQueue: async () => [],
	streamDeploymentQueueEvents: vi.fn(),
}));
vi.mock('#lib/state/onboarding.svelte.js', () => ({ invalidateOnboarding: vi.fn() }));

vi.mock('#lib/clients/base-client.js', () => ({ api: vi.fn() }));
vi.mock('#lib/state/permissions.svelte.js', () => ({ allowed: vi.fn(() => true) }));

beforeEach(() => {
	const storage = new Map<string, string>();
	vi.stubGlobal('localStorage', {
		getItem: (key: string) => storage.get(key),
		setItem: (key: string, value: string) => storage.set(key, value),
	});
	const events = new EventTarget() as EventSource;
	events.close = vi.fn();
	vi.mocked(streamDeploymentQueueEvents).mockReturnValue(events);
});
afterEach(() => {
	cleanup();
	vi.unstubAllGlobals();
	vi.resetAllMocks();
});

it('shows a quiet day and refreshes both outcomes on the existing queue stream', async () => {
	const hours = Array.from({ length: 24 }, () => ({ succeeded: 0, failed: 0 }));
	vi.mocked(getDeploymentActivity)
		.mockResolvedValueOnce(hours)
		.mockResolvedValueOnce([...hours.slice(0, 23), { succeeded: 27, failed: 1 }]);
	const { unmount } = render(DeploymentsIndicator, { orgId: 'org-1', onNavigate: vi.fn() });
	const link = await screen.findByRole('link', { name: /0 deployments/i });
	expect(link.getAttribute('href')).toBe('/organizations/org-1/deployment-queue');
	expect(link.querySelector('strong')?.textContent?.trim()).toBe('0');
	expect(link.querySelectorAll('[aria-hidden=true] > span > span')).toHaveLength(120);
	const events = vi.mocked(streamDeploymentQueueEvents).mock.results[0].value;
	events.dispatchEvent(new Event('terminal'));
	await waitFor(() => expect(link.textContent).toContain('27 succeeded'));
	expect(link.textContent).toContain('1 failed');
	expect(link.querySelector('strong')?.textContent?.trim()).toBe('28');
	expect(link.querySelectorAll('[aria-hidden=true] > span > span.bg-destructive')).toHaveLength(1);
	expect(link.querySelectorAll('[aria-hidden=true] > span > span.bg-success')).toHaveLength(4);
	const successes = link.querySelectorAll<HTMLElement>('.bg-success');
	expect(successes[0].style.maskImage).toContain('data:image/svg+xml');
	expect(successes[3].style.maskImage).toBe('');
	expect(link.querySelector<HTMLElement>('.bg-destructive')!.style.maskImage).toBe('');
	unmount();
	expect(events.close).toHaveBeenCalled();
});

it('loads only the selected widget, switches with arrows and restores it after remount', async () => {
	const props = { orgId: 'org', hideLocal: true, onNavigate: vi.fn() };
	vi.mocked(getDeploymentActivity).mockResolvedValue(null);
	const remote = { id: 'remote', name: 'node-1', state: 'ready', kind: 'ssh' };
	const traffic = {
		totals: { requests: 200, errors_5xx: 1, p95_ms: 142 },
		series: [{ requests: 80 }, { requests: 120 }],
	};
	vi.mocked(api)
		.mockResolvedValueOnce({ data: [{ kind: 'local', state: 'ready' }, remote], error: null })
		.mockResolvedValueOnce({
			data: {
				host: [{ cpu_cores: 2, mem_used: 3, mem_total: 4, disk_used: null, disk_total: null }],
				containers: [{ points: [{ ts: 1, cpu_avg: 50, mem_avg: null, cpu_max: null }] }],
			},
			error: null,
		})
		.mockResolvedValue({ data: traffic, error: null });
	const { unmount } = render(DeploymentsIndicator, props);
	await screen.findByText('Unavailable');
	expect(api).not.toHaveBeenCalled();
	const server = screen.getByRole('button', { name: 'Server resources' });
	await fireEvent.click(server);
	await screen.findByText('node-1');
	expect(screen.getByText('25%')).toBeTruthy();
	expect(screen.getByText('75%')).toBeTruthy();
	expect(screen.getByText('—')).toBeTruthy();
	const meters = screen.getByRole('link').querySelectorAll('.segments');
	const ram = meters[1].querySelectorAll<HTMLElement>('.bg-chart-3');
	expect(ram).toHaveLength(19);
	expect(ram[0].style.maskImage).toContain('data:image/svg+xml');
	expect(ram[13].style.maskImage).toContain('data:image/svg+xml');
	expect(ram[13].style.maskImage).not.toBe(ram[0].style.maskImage);
	expect(ram[14].style.maskImage).toBe('');
	expect(ram[18].style.maskImage).toBe('');
	expect(meters[2].querySelector('.bg-warning')).toBeNull();
	expect(screen.getByRole('link').getAttribute('href')).toBe('/organizations/org/servers/remote');
	await fireEvent.keyDown(server, { key: 'ArrowRight' });
	await screen.findByText(/142 ms/);
	expect(screen.getByText(/0.5%/)).toBeTruthy();
	expect(document.activeElement).toBe(
		screen.getByRole('button', { name: 'HTTP traffic', pressed: true }),
	);
	expect(api).toHaveBeenLastCalledWith('/api/v1/organizations/org/analytics?range=24h');
	unmount();
	render(DeploymentsIndicator, props);
	await screen.findByText(/142 ms/);
	expect(screen.getByRole('link').getAttribute('href')).toBe('/organizations/org/analytics');
	expect(getDeploymentActivity).toHaveBeenCalledTimes(1);
});

it('falls back to deployments when the saved server widget is not permitted', async () => {
	localStorage.setItem('lp-sidebar-widget', 'servers');
	vi.mocked(allowed).mockReturnValue(false);
	vi.mocked(getDeploymentActivity).mockResolvedValue([{ succeeded: 1, failed: 0 }]);
	render(DeploymentsIndicator, { orgId: 'org', onNavigate: vi.fn() });
	await screen.findByText('1 succeeded');
	expect(screen.queryByRole('button', { name: 'Server resources' })).toBeNull();
	expect(api).not.toHaveBeenCalled();
});

it('ignores late results after switching and skips requests while collapsed', async () => {
	let finish!: () => void;
	vi.mocked(getDeploymentActivity).mockReturnValueOnce(
		new Promise((resolve) => {
			finish = () => resolve([{ succeeded: 0, failed: 1 }]);
		}),
	);
	vi.mocked(api).mockResolvedValue({
		data: { totals: { requests: 0, errors_5xx: 0, p95_ms: null }, series: [] },
		error: null,
	});
	const props = { orgId: 'org', onNavigate: vi.fn() };
	const { rerender } = render(DeploymentsIndicator, { ...props, showWidgets: false });
	expect(getDeploymentActivity).not.toHaveBeenCalled();
	await rerender({ ...props, showWidgets: true });
	await fireEvent.click(screen.getByRole('button', { name: 'HTTP traffic' }));
	await screen.findByText(/5xx · —/);
	finish();
	await vi.waitFor(() => expect(getDeploymentActivity).toHaveResolvedTimes(1));
	expect(screen.getByText(/5xx · —/)).toBeTruthy();
	expect(screen.getByRole('link').getAttribute('href')).toBe('/organizations/org/analytics');
});
