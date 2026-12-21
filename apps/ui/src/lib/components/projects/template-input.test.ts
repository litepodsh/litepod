import { expect, it, vi } from 'vitest';
import {
	optionalNumber,
	validatePublicPort,
	validateRuntimeLimits,
	validateTemplateName,
} from './template-input.js';

vi.mock('#lib/utils/toast.js', () => ({ toast: { error: vi.fn() } }));

it('checks only published ports and requires a nonblank name', () => {
	expect(validateTemplateName('   ')).toBe(false);
	expect(validateTemplateName('db')).toBe(true);
	expect(validatePublicPort(false, '')).toBe(true);
	for (const port of ['' as const, 0, 1.5, 65536])
		expect(validatePublicPort(true, port)).toBe(false);
	expect(validatePublicPort(true, 1)).toBe(true);
	expect(validatePublicPort(true, 65535)).toBe(true);
});

it('keeps optional limits paired', () => {
	expect(optionalNumber(NaN)).toBeUndefined();
	expect(validateRuntimeLimits('', '')).toBe(true);
	expect(validateRuntimeLimits(1, '')).toBe(false);
	expect(validateRuntimeLimits('', 128)).toBe(false);
	expect(validateRuntimeLimits(0.5, 128)).toBe(true);
});
