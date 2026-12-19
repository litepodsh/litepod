import { afterEach, expect, it, vi } from 'vitest';
import { readCanvasView, saveCanvasView } from './project-view.js';

afterEach(() => vi.unstubAllGlobals());

it('defaults to cards and remembers canvas independently for each project', () => {
	const storage = new Map<string, string>();
	vi.stubGlobal('localStorage', {
		getItem: (key: string) => storage.get(key) ?? null,
		setItem: (key: string, value: string) => storage.set(key, value),
		removeItem: (key: string) => storage.delete(key),
	});

	expect(readCanvasView('a')).toBe(false);
	saveCanvasView('a', true);
	expect(readCanvasView('b')).toBe(false);
	expect(readCanvasView('a')).toBe(true);
	saveCanvasView('b', true);
	saveCanvasView('a', false);
	expect(readCanvasView('a')).toBe(false);
	expect(readCanvasView('b')).toBe(true);
});

it('falls back to cards when storage is unavailable', () => {
	vi.stubGlobal('localStorage', undefined);
	saveCanvasView('a', true);
	expect(readCanvasView('a')).toBe(false);
});
