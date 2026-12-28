import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, expect, it, vi } from 'vitest';
import type { ApplicationDto } from '#lib/clients/project-client.js';
import ApplicationFormDialog from './application-form-dialog.svelte';

vi.hoisted(() => vi.stubGlobal('matchMedia', () => ({ matches: true })));
afterEach(cleanup);

it('blocks a reserved name before the warning and accepts a correction', async () => {
	const onSubmit = vi.fn().mockResolvedValue(undefined);
	render(ApplicationFormDialog, {
		open: true,
		application: { id: '1', name: 'web' } as ApplicationDto,
		applications: [
			{ id: '1', name: 'web' },
			{ id: '2', name: 'store' },
		],
		onSubmit,
	});
	const input = await screen.findByLabelText('Name');
	const form = input.closest('form')!;
	const save = form.querySelector<HTMLButtonElement>('button[type="submit"]')!;
	expect(save.disabled).toBe(false);
	await fireEvent.input(input, { target: { value: ' store ' } });
	expect(save.disabled).toBe(true);
	expect((await screen.findByRole('alert')).textContent).toContain('already exists');
	await fireEvent.input(input, { target: { value: 'API' } });
	expect(save.disabled).toBe(true);
	expect(screen.queryByRole('alert')).toBeNull();
	await fireEvent.submit(form);
	expect(onSubmit).not.toHaveBeenCalled();
	expect((await screen.findByRole('alert')).textContent).toContain('API');
	await fireEvent.input(input, { target: { value: 'api-ventas' } });
	expect(screen.queryByRole('alert')).toBeNull();
	expect(save.disabled).toBe(false);
	await fireEvent.submit(form);
	expect(onSubmit).toHaveBeenCalledWith(expect.objectContaining({ name: 'api-ventas' }));
});
