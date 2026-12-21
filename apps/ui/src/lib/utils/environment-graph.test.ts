import { expect, test } from 'vitest';
import { buildEnvironmentGraph } from './environment-graph.js';

test('draws domain and configured database links between current resources only', () => {
	const { nodes, edges } = buildEnvironmentGraph(
		[
			{ id: 'web', name: 'Web', template_kind: null },
			{ id: 'api', name: 'API', template_kind: null },
			{ id: 'db', name: 'DB', template_kind: 'postgres' },
		],
		{
			web: {
				domains: [
					{
						id: 'web-route',
						application_id: 'web',
						host: 'example.org',
						path: '/portal',
						port: 3000,
						https: true,
						https_redirect: true,
						protocol: 'http',
						is_primary: true,
						url: 'https://example.org/portal',
						is_local: false,
						required_dns_target: null,
						ingress_mode: 'central',
						route_health: 'ready',
						route_health_reason: null,
						server_id: null,
						created_at: 0,
						updated_at: 0,
					},
				],
			},
		},
		{
			db: [
				{ application_id: 'api', name: 'API' },
				{ application_id: 'outside', name: 'Other environment' },
			],
		},
	);

	expect(edges.map(({ source, target }) => [source, target])).toEqual([
		['domain:web-route', 'app:web'],
		['app:api', 'app:db'],
	]);
	expect(nodes.find((node) => node.id === 'domain:web-route')?.data).toEqual({
		kind: 'domain',
		applicationId: 'web',
		host: 'example.org/portal',
	});
	const columns = Object.fromEntries(nodes.map(({ id, position }) => [id, position.x]));
	expect(columns['domain:web-route']).toBeLessThan(columns['app:web']);
	expect(columns['app:api']).toBeLessThan(columns['app:db']);
});
