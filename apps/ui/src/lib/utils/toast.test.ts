import { expect, it, vi } from 'vitest';
import { toast as base } from 'svelte-sonner';
import { toastError } from './toast.js';

vi.mock('svelte-sonner', () => ({ toast: { error: vi.fn() } }));

it('shows the error message or the translated fallback and keeps the copy action', () => {
	toastError(new Error('detail'), 'fallback');
	expect(base.error).toHaveBeenCalledWith(
		'detail',
		expect.objectContaining({ action: expect.anything() }),
	);
	toastError({ message: 'unexpected' }, 'fallback', { id: 'job' });
	expect(base.error).toHaveBeenCalledWith('fallback', expect.objectContaining({ id: 'job' }));
	toastError('plain message');
	expect(base.error).toHaveBeenCalledWith('plain message', expect.anything());
});
