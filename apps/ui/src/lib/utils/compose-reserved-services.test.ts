import { describe, expect, it } from 'vitest';

import {
	findReservedServices,
	findServices,
	isReservedApplicationName,
	isReservedServiceName,
} from './compose-reserved-services';

const names = (content: string) => findReservedServices(content).map((service) => service.name);

it('matches the API rules for application slugs and literal Compose service names', () => {
	for (const name of [' API ', 'app', 'BuildKit', 'caddy', 'dragonfly', 'libsql']) {
		expect(isReservedServiceName(name)).toBe(true);
		expect(isReservedApplicationName(name)).toBe(true);
	}
	for (const name of ['API!!', 'Litepod', 'litepod-api', 'Litepod web']) {
		expect(isReservedApplicationName(name)).toBe(true);
		expect(isReservedServiceName(name)).toBe(false);
	}
	for (const name of ['api-ventas', 'litepodx', 'backend']) {
		expect(isReservedApplicationName(name)).toBe(false);
		expect(isReservedServiceName(name)).toBe(false);
	}
});

describe('findReservedServices', () => {
	it('locates quoted names at the service indentation', () => {
		const content = 'services:\n    "API":\n        image: x\n        app: y\n';
		expect(findReservedServices(content)).toEqual([{ name: 'API', line: 2, column: 6, length: 3 }]);
	});

	it('flags a service that shadows a control-plane container', () => {
		const content = 'services:\n  libsql:\n    image: x\n  web:\n    image: y\n';
		expect(names(content)).toEqual(['libsql']);
	});

	it('reports 1-based positions covering the service name', () => {
		const [service] = findReservedServices('services:\n  app:\n    image: x\n');
		expect(service).toMatchObject({ name: 'app', line: 2, column: 3, length: 3 });
	});

	it('matches regardless of case and reports each name once', () => {
		const content = 'services:\n  Caddy:\n    image: x\n  caddy:\n    image: y\n';
		expect(names(content)).toEqual(['Caddy']);
	});

	it('ignores keys inside a service body', () => {
		const content = 'services:\n  web:\n    image: x\n    api:\n      enabled: true\n';
		expect(names(content)).toEqual([]);
	});

	it('stops at the end of the services block', () => {
		const content = 'services:\n  web:\n    image: x\nvolumes:\n  app:\n';
		expect(names(content)).toEqual([]);
	});

	it('skips comments and leaves safe names alone', () => {
		const content = 'services:\n  # libsql:\n  libsql-db:\n    image: x\n';
		expect(names(content)).toEqual([]);
	});
});

it('lists services without the keys of their bodies', () => {
	const content =
		'services:\n  prosody:\n    image: x\n    ports:\n      - "5222:5222"\n    environment:\n      A: b\n  "db":\n    image: y\nvolumes:\n  data:\n';
	expect(findServices(content).map((service) => service.name)).toEqual(['prosody', 'db']);
});
