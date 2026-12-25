import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, expect, it, vi } from 'vitest';
import DatabaseTemplateDialog from './database-template-dialog.svelte';

Element.prototype.scrollIntoView ??= () => {};
afterEach(async () => {
	cleanup();
	// bits-ui releases the scroll lock on a timer.
	await new Promise((resolve) => setTimeout(resolve, 100));
});

it('opens the matching form and returns to the catalog for all seven databases', async () => {
	render(DatabaseTemplateDialog, {
		open: true,
		organizationId: 'org',
		projectId: 'project',
		environmentId: 'env',
		onCreated: vi.fn(),
	});
	for (const name of [
		'PostgreSQL',
		'MariaDB',
		'DragonflyDB',
		'KeyDB',
		'MSSQL Developer Edition',
		'MongoDB',
		'ClickHouse',
	]) {
		await fireEvent.click(await screen.findByText(name));
		expect(await screen.findByText('Create ' + name.replace('MSSQL', 'SQL Server'))).toBeTruthy();
		await fireEvent.click(await screen.findByRole('button', { name: 'Back' }));
	}
});
