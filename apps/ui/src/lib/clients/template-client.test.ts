import { describe, expect, it } from 'vitest';

import { catalogArchitectures, catalogTemplatesPath } from './template-client';

describe('catalogTemplatesPath', () => {
	it('encodes every supported catalog search parameter', () => {
		expect(catalogTemplatesPath({ q: 'mail test', category: 'email', limit: 24 })).toBe(
			'/api/v1/catalog-templates?q=mail+test&category=email&limit=24',
		);
	});

	it('omits empty optional search values', () => {
		expect(catalogTemplatesPath({ q: ' ', category: '' })).toBe('/api/v1/catalog-templates');
	});
});

describe('catalogArchitectures', () => {
	it('maps OCI platforms to x86_64 and arm64 labels', () => {
		expect(catalogArchitectures(['linux/arm64', 'linux/amd64', 'linux/arm/v7'])).toEqual([
			'x86_64',
			'arm64',
		]);
		expect(catalogArchitectures(['linux/amd64'])).toEqual(['x86_64']);
		expect(catalogArchitectures([])).toEqual([]);
	});
});
