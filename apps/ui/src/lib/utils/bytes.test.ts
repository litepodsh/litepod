import { expect, it } from 'vitest';
import { formatBytes, formatFileSize } from './bytes.js';

it('keeps metric and file labels consistent at unit boundaries', () => {
	expect(formatFileSize(null)).toBe('—');
	expect(formatFileSize(NaN)).toBe('—');
	expect(formatFileSize(0)).toBe('0 B');
	expect(formatFileSize(1023)).toBe('1023 B');
	expect(formatFileSize(2048)).toBe('2.0 KB');
	expect(formatBytes(2048)).toBe('2 KiB');
	expect(formatBytes(1536)).toBe('1.5 KiB');
	expect(formatBytes(1024 ** 5)).toBe('1024 TiB');
});
