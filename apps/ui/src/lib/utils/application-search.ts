import Fuse from 'fuse.js';
import type { ApplicationDto } from '#lib/clients/project-client.js';

/**
 * Fuzzy match over an environment's applications: `kuma` finds `uptime-kuma-x1y2`,
 * `pstgres` still finds a Postgres. The name weighs most; the template, the
 * description and where it runs only break ties. Best match first.
 */
export function createApplicationSearch(applications: ApplicationDto[]) {
	const fuse = new Fuse(applications, {
		keys: [
			{ name: 'name', weight: 3 },
			{ name: 'catalog_template_id', weight: 2 },
			{ name: 'template_kind', weight: 2 },
			{ name: 'description', weight: 1 },
			{ name: 'server.name', weight: 0.5 },
			{ name: 'server_group.name', weight: 0.5 },
		],
		threshold: 0.4,
		ignoreLocation: true,
	});
	return (query: string): ApplicationDto[] => {
		const term = query.trim();
		return term ? fuse.search(term).map((result) => result.item) : applications;
	};
}
