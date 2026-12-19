import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, expect, it, vi } from 'vitest';
import EndpointList from './endpoint-list.svelte';

afterEach(cleanup);

it('keeps slow endpoints scoped to their app and allows exact lookups beyond the rankings', async () => {
	const onpath = vi.fn();
	const row = { key: '/api/search', requests: 18, avg_ms: 45 };
	render(EndpointList, {
		data: {
			paths: [{ ...row, errors: 2, bytes_out: null }],
			slow_paths: ['a', 'b'].map((application_id) => ({
				...row,
				application_id,
				p95_ms: 90,
				max_ms: 115,
			})),
		},
		appById: new Map(
			['a', 'b'].map((id) => [id, { application: { id, name: 'app-' + id }, href: '/' + id }]),
		),
		onpath,
	});
	await fireEvent.click(screen.getByText('/api/search'));
	expect(onpath).toHaveBeenCalledWith('/api/search', undefined);
	await fireEvent.click(screen.getByText('Slowest'));
	await fireEvent.click(screen.getByText('app-b'));
	expect(onpath).toHaveBeenLastCalledWith('/api/search', 'b');
	await fireEvent.input(screen.getByRole('searchbox'), {
		target: { value: 'https://example.org/other?q=1' },
	});
	expect(screen.queryByText('app-b')).toBeNull();
	await fireEvent.click(screen.getByText('Inspect'));
	expect(onpath).toHaveBeenLastCalledWith('/other');
});
