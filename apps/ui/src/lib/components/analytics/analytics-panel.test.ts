import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, expect, it, vi } from 'vitest';
import AnalyticsPanel from './analytics-panel.svelte';

afterEach(cleanup);

it('keeps route searches separate from app traffic and reuses the selected window', async () => {
	const load = vi.fn().mockResolvedValue({
		series: [],
		totals: { requests: 3, visitors: 1, errors_5xx: 0, bytes_out: 120, p95_ms: 10, avg_ms: 8 },
		paths: [{ key: '/health', requests: 3, errors: 0, avg_ms: 8 }],
		slow_paths: [],
		slow_hosts: [],
		statuses: [],
		hosts: [],
		methods: [],
		protocols: [],
		clients: [],
		bots: [],
		referrers: [],
		countries: [],
		recent_visitors: [],
	});
	render(AnalyticsPanel, { load, loadPath: vi.fn(), description: 'Traffic', separateRoutes: true });
	await screen.findByText('Requests over time');
	expect(screen.queryByRole('searchbox', { name: 'Path or URL' })).toBeNull();
	await fireEvent.click(screen.getByRole('button', { name: 'Routes' }));
	expect(screen.getByText('/health')).toBeTruthy();
	expect(screen.queryByText('Requests over time')).toBeNull();
	expect(load).toHaveBeenCalledTimes(1);
	await fireEvent.click(screen.getByRole('button', { name: 'Dashboard' }));
	expect(screen.queryByText('/health')).toBeNull();
});
