import { describe, expect, it } from 'vitest';
import type { ApplicationDto } from '#lib/clients/project-client.js';
import { createApplicationSearch } from './application-search.js';

function app(name: string, extra: Partial<ApplicationDto> = {}): ApplicationDto {
	return {
		id: name,
		environment_id: 'env',
		name,
		description: '',
		template_kind: null,
		catalog_template_id: null,
		catalog_icon_url: null,
		icon_url: null,
		server: null,
		server_group: null,
		created_at: 0,
		updated_at: 0,
		...extra,
	} as ApplicationDto;
}

const apps = [
	app('uptime-kuma-qipb5sec', { catalog_template_id: 'uptime-kuma' }),
	app('pg19-test', { template_kind: 'postgres' }),
	app('hacker-news', { description: 'Clone of a news aggregator' }),
	app('grpc-test', { description: 'gRPC Greeter for LitePod tests' }),
];
const search = createApplicationSearch(apps);
const names = (query: string) => search(query).map((found) => found.name);

describe('createApplicationSearch', () => {
	it('returns every application, in order, without a query', () => {
		expect(names('')).toEqual(apps.map((found) => found.name));
		expect(names('   ')).toEqual(apps.map((found) => found.name));
	});

	it('finds a name from a fragment or a typo', () => {
		expect(names('kuma')[0]).toBe('uptime-kuma-qipb5sec');
		expect(names('hackr')[0]).toBe('hacker-news');
		expect(names('grpc')[0]).toBe('grpc-test');
	});

	it('finds an application by its template', () => {
		expect(names('pstgres')).toContain('pg19-test');
	});

	it('finds an application by its description', () => {
		expect(names('aggregator')).toEqual(['hacker-news']);
	});

	it('returns nothing for a query that matches nothing', () => {
		expect(names('zzzzzz')).toEqual([]);
	});
});
