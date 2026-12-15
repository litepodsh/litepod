import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, expect, test, vi } from 'vitest';
import DatabaseNetworkSwitches from './database-network-switches.svelte';

afterEach(cleanup);

test('the database switch follows the saved link after a network change', async () => {
	const link = {
		resource_application_id: 'db',
		name: 'PostgreSQL',
		template_kind: 'postgres',
		network_name: 'db_db',
		linked: false,
	};
	const onToggle = vi.fn(async () => {});
	const { rerender } = render(DatabaseNetworkSwitches, { links: [link], loading: false, onToggle });
	const toggle = screen.getByRole('switch', { name: link.name });

	await fireEvent.click(toggle);
	expect(onToggle).toHaveBeenCalledExactlyOnceWith('db', true);
	await waitFor(() => expect(toggle.hasAttribute('disabled')).toBe(false));
	expect(toggle.getAttribute('aria-checked')).toBe('false');

	await rerender({ links: [{ ...link, linked: true }], loading: false, onToggle });
	expect(toggle.getAttribute('aria-checked')).toBe('true');
});
