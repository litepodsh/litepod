import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, expect, it, vi } from 'vitest';
import SearchableDropdown from './searchable-dropdown.svelte';

Element.prototype.scrollIntoView = () => {};
afterEach(cleanup);

it('keeps the current choice distinct from search results and clears search on reopen', async () => {
	const onSelect = vi.fn();
	render(SearchableDropdown, {
		id: 'destination',
		items: [
			{ value: '', label: 'Default storage' },
			{ value: 'west', label: 'Archive', description: 'Oregon' },
		],
		selectedValue: '',
		label: 'Destination',
		searchPlaceholder: 'Find storage',
		onSelect,
	});
	const trigger = screen.getByRole('combobox');
	expect(trigger.id).toBe('destination');
	await fireEvent.click(trigger);
	expect(screen.getByRole('option', { name: 'Default storage' }).getAttribute('aria-current')).toBe(
		'true',
	);
	await fireEvent.input(screen.getByPlaceholderText('Find storage'), {
		target: { value: 'Oregon' },
	});
	await fireEvent.click(await screen.findByRole('option', { name: /Archive/ }));
	expect(onSelect).toHaveBeenCalledExactlyOnceWith('west');
	await fireEvent.click(trigger);
	expect((screen.getByPlaceholderText('Find storage') as HTMLInputElement).value).toBe('');
	expect(screen.getAllByRole('option')).toHaveLength(2);
});
