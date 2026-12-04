import { describe, expect, it } from 'vitest';
import { fromBase64Url, toBase64Url } from './passkey';

describe('passkey base64url', () => {
	it('round-trips bytes that need url-safe characters and no padding', () => {
		const bytes = new Uint8Array([251, 255, 191, 0, 1]);
		const encoded = toBase64Url(bytes.buffer);
		expect(encoded).toBe('-_-_AAE');
		expect(new Uint8Array(fromBase64Url(encoded))).toEqual(bytes);
	});
});
