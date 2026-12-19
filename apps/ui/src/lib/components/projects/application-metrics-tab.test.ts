import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const historyMock = vi.fn();

vi.mock('#lib/clients/container-metrics-client.js', async (importActual) => ({
	...(await importActual<object>()),
	getApplicationMetricsHistory: (...args: unknown[]) => historyMock(...args),
}));

import ApplicationMetricsTab from './application-metrics-tab.svelte';

afterEach(() => {
	cleanup();
	historyMock.mockReset();
});

beforeEach(() => {
	historyMock.mockResolvedValue({
		range: '1h',
		from: 0,
		to: 60_000,
		bucket_seconds: 30,
		containers: [],
		host: [],
	});
});

const point = (ts: number, cpu: number, mem: number) => ({
	ts,
	cpu_avg: cpu,
	cpu_max: cpu * 2,
	mem_avg: mem,
	mem_limit: null,
});

const props = {
	organizationId: 'org-1',
	projectId: 'p-1',
	environmentId: 'e-1',
	applicationId: 'a-1',
};

describe('ApplicationMetricsTab', () => {
	it('loads the stored history, sums containers and reloads on range change', async () => {
		historyMock.mockResolvedValue({
			range: '1h',
			from: 0,
			to: 60_000,
			bucket_seconds: 30,
			containers: [
				{ container_name: 'web', points: [point(0, 1, 100), point(30_000, 3, 100)] },
				{ container_name: 'worker', points: [point(30_000, 2, 50)] },
			],
			host: [],
		});
		const onContainerChange = vi.fn();
		const { container } = render(ApplicationMetricsTab, { ...props, onContainerChange });
		expect(historyMock).toHaveBeenCalledWith('org-1', 'p-1', 'e-1', 'a-1', '1h');
		// Bucket 2 average, summed across containers: 3 + 2.
		await vi.waitFor(() => expect(screen.getByText('Peak 5.0%')).toBeTruthy());
		expect(container.querySelector('svg[aria-label="CPU, average"]')).toBeTruthy();

		const picker = screen.getByRole('combobox');
		await fireEvent.change(picker, { target: { value: 'worker' } });
		expect(onContainerChange).toHaveBeenCalledWith('worker');
		expect(screen.getByText('Peak 2.0%')).toBeTruthy();
		expect(screen.getByText('Peak 50 B')).toBeTruthy();
		expect(historyMock).toHaveBeenCalledTimes(1);

		await fireEvent.change(picker, { target: { value: '' } });
		expect(screen.getByText('Peak 5.0%')).toBeTruthy();
		await fireEvent.click(screen.getByRole('tab', { name: '7d' }));
		expect(historyMock).toHaveBeenLastCalledWith('org-1', 'p-1', 'e-1', 'a-1', '7d');
	});

	it('separates identically named containers on different servers', async () => {
		historyMock.mockResolvedValue({
			range: '1h',
			from: 0,
			to: 60_000,
			bucket_seconds: 30,
			host: [],
			containers: [
				{ server_id: 'one', container_name: 'web', points: [point(0, 1, 100)] },
				{ server_id: 'two', container_name: 'web', points: [point(0, 3, 200)] },
			],
		});
		render(ApplicationMetricsTab, {
			...props,
			containerName: 'two/web',
			replicaServers: [
				{ id: 'one', name: 'East' },
				{ id: 'two', name: 'West' },
			],
		});
		await screen.findByText('Peak 3.0%');
		expect(screen.getByRole('option', { name: 'web · West', selected: true })).toBeTruthy();
		await fireEvent.change(screen.getByRole('combobox'), { target: { value: 'one/web' } });
		expect(screen.getByText('Peak 1.0%')).toBeTruthy();
	});

	it('never substitutes the app total for a missing selected container', async () => {
		historyMock.mockResolvedValue({
			range: '1h',
			from: 0,
			to: 60_000,
			bucket_seconds: 30,
			host: [],
			containers: [{ container_name: 'web', points: [point(0, 2, 100)] }],
		});
		render(ApplicationMetricsTab, { ...props, containerName: 'worker' });
		await screen.findByText(/Nothing stored for this window/);
		expect((screen.getByRole('combobox') as HTMLSelectElement).value).toBe('worker');
		await fireEvent.change(screen.getByRole('combobox'), { target: { value: 'web' } });
		expect(screen.getByText('Peak 2.0%')).toBeTruthy();
	});

	it('shows the empty and error states of the history', async () => {
		render(ApplicationMetricsTab, props);
		await vi.waitFor(() => expect(screen.getByText(/Nothing stored for this window/)).toBeTruthy());
		cleanup();

		historyMock.mockRejectedValue(new Error('boom'));
		render(ApplicationMetricsTab, props);
		await vi.waitFor(() =>
			expect(screen.getByRole('alert').textContent).toMatch(/Could not load the metrics history/),
		);
	});
});
