import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, expect, it, vi } from 'vitest';
import ManagedVolumeFormDialog from './managed-volume-form-dialog.svelte';

vi.mock('#lib/clients/backup-client.js', () => ({
	listS3TargetOptions: async () => [
		{ id: 'west', name: 'Oregon' },
		{ id: 'east', name: 'Virginia' },
	],
}));
Element.prototype.scrollIntoView ??= () => {};
afterEach(async () => {
	cleanup();
	// bits-ui unlocks body scroll on a timer; let it run while `document` still exists.
	await new Promise((resolve) => setTimeout(resolve, 100));
});

it('reloads restore files only when the destination changes', async () => {
	const listS3Files = vi.fn().mockResolvedValue([]);
	render(ManagedVolumeFormDialog, {
		open: true,
		importing: true,
		organizationId: 'org',
		isCompose: false,
		restores: { listS3Files, fromS3: vi.fn(), fromUpload: vi.fn() },
		onSubmit: vi.fn(),
		onRestored: vi.fn(),
	});
	const trigger = await screen.findByRole('combobox');
	await screen.findByText('Oregon');
	await fireEvent.click(trigger);
	await fireEvent.click(await screen.findByRole('option', { name: 'Oregon' }));
	expect(listS3Files).toHaveBeenCalledExactlyOnceWith('west');
	await fireEvent.click(trigger);
	await fireEvent.click(await screen.findByRole('option', { name: 'Virginia' }));
	expect(listS3Files).toHaveBeenLastCalledWith('east');
});
