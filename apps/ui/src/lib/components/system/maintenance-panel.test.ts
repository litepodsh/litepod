import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, expect, it, vi } from 'vitest';
import { api } from '#lib/clients/base-client.js';
import MaintenancePanel from './maintenance-panel.svelte';

vi.mock('#lib/clients/base-client.js', () => ({
	api: vi.fn().mockResolvedValue({
		data: { railpack_cache_freed: 2, railpack_cache_space: 2048, railpack_cache_skipped: 1 },
	}),
}));
vi.mock('svelte-sonner', () => ({ toast: { success: vi.fn(), error: vi.fn() } }));

afterEach(cleanup);

it('can clean just Railpack and report skipped caches', async () => {
	render(MaintenancePanel);
	const cache = screen.getByRole('checkbox', { name: /Railpack cache/ });
	expect(cache.getAttribute('aria-checked')).toBe('false');
	for (const checkbox of screen.getAllByRole('checkbox')) {
		await fireEvent.click(checkbox);
	}
	await fireEvent.click(screen.getByRole('button', { name: 'Run Prune' }));
	expect(api).toHaveBeenCalledWith('/api/v1/maintenance/prune', {
		method: 'POST',
		body: JSON.stringify({
			containers: false,
			images: false,
			volumes: false,
			railpack_cache: true,
		}),
	});
	expect(await screen.findByText('2.0 KB freed')).toBeTruthy();
	expect(screen.getByText(/1 skipped/)).toBeTruthy();
});
