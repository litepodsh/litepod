import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, expect, it, vi } from 'vitest';
import { api } from '#lib/clients/base-client.js';
import Activate from './+page.svelte';

vi.mock('#lib/clients/auth-client.js', () => ({
	getMe: vi.fn().mockResolvedValue({ email: 'user@example.com' }),
}));
vi.mock('#lib/clients/base-client.js', () => ({ api: vi.fn() }));

afterEach(async () => {
	cleanup();
	// Bits UI schedules PIN input events at 0, 10 and 50 ms. Keep jsdom alive
	// until they finish so they don't use Node's Event after teardown.
	await new Promise<void>((resolve) => setTimeout(resolve, 60));
	vi.unstubAllGlobals();
	vi.clearAllMocks();
});

it('authorizes a paste once, then requires manual submission after failure', async () => {
	vi.stubGlobal(
		'ResizeObserver',
		class {
			observe() {}
			disconnect() {}
		},
	);
	vi.mocked(api)
		.mockRejectedValueOnce(new Error('Invalid'))
		.mockResolvedValueOnce({ error: null, data: null });
	render(Activate);
	const input = screen.getByRole('textbox') as HTMLInputElement;
	await waitFor(() => expect(document.activeElement).toBe(input));
	expect(input.maxLength).toBe(10);
	const paste = () => fireEvent.paste(input, { clipboardData: { getData: () => 'abcde-12345' } });
	await paste();
	await screen.findByRole('alert');
	expect(input.value).toBe('');
	expect(api).toHaveBeenCalledExactlyOnceWith('/api/v1/account/cli/authorize', {
		method: 'POST',
		body: JSON.stringify({
			user_code: 'ABCDE12345',
			approve: true,
			allow_deploy: false,
			allow_exec: false,
		}),
	});
	await paste();
	expect(api).toHaveBeenCalledTimes(1);
	await fireEvent.click(screen.getByRole('checkbox', { name: /deploying/i }));
	await fireEvent.submit(input.form!);
	await screen.findByRole('status');
	expect(api).toHaveBeenCalledTimes(2);
	expect(api).toHaveBeenLastCalledWith('/api/v1/account/cli/authorize', {
		method: 'POST',
		body: JSON.stringify({
			user_code: 'ABCDE12345',
			approve: true,
			allow_deploy: true,
			allow_exec: false,
		}),
	});
});
