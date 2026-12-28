import { cleanup, render, screen } from '@testing-library/svelte';
import { tick } from 'svelte';
import { afterEach, expect, it, vi } from 'vitest';
import DeploymentNameInput, { serviceNameError } from './deployment-name-input.svelte';

afterEach(() => {
	cleanup();
	vi.useRealTimers();
});

it('only announces the current reserved service after 300 ms without typing', async () => {
	vi.useFakeTimers();
	const { rerender } = render(DeploymentNameInput, { id: 'service', error: '', value: '' });
	const type = (value: string) => rerender({ value, error: serviceNameError(value) });
	const input = screen.getByRole('textbox');
	await type('api');
	vi.advanceTimersByTime(200);
	await type('Caddy');
	vi.advanceTimersByTime(299);
	await tick();
	expect(screen.queryByRole('alert')).toBeNull();
	vi.advanceTimersByTime(1);
	await tick();
	expect(screen.getByRole('alert').textContent).toContain('Caddy');
	expect(input.getAttribute('aria-describedby')).toBe('service-error');
	await type('api');
	await type('api-ventas');
	vi.advanceTimersByTime(300);
	await tick();
	expect(screen.queryByRole('alert')).toBeNull();
	expect(input.getAttribute('aria-invalid')).toBe('false');
});
