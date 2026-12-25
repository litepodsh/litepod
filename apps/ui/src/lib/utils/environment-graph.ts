import type { Edge, Node } from '@xyflow/svelte';
import type {
	ApplicationDto,
	DeploymentDto,
	LinkedApplicationDto,
} from '#lib/clients/project-client.js';

export function isDatabaseResource(application: Pick<ApplicationDto, 'template_kind'>) {
	return [
		'postgres',
		'mariadb',
		'mongodb',
		'dragonflydb',
		'keydb',
		'sqlserver',
		'clickhouse',
	].includes(application.template_kind ?? '');
}

export type EnvironmentNodeData =
	| { kind: 'resource'; applicationId: string }
	| { kind: 'domain'; applicationId: string; host: string };

export function buildEnvironmentGraph(
	applications: Pick<ApplicationDto, 'id' | 'name' | 'template_kind'>[],
	deployments: Record<string, Pick<DeploymentDto, 'domains'>>,
	consumers: Record<string, LinkedApplicationDto[]>,
) {
	const nodes: Node<EnvironmentNodeData>[] = [];
	const edges: Edge[] = [];
	const applicationNames = new Map(applications.map(({ id, name }) => [id, name]));
	const hasDomains = applications.some(({ id }) => deployments[id]?.domains.length);
	const hasApplications = applications.some((app) => !isDatabaseResource(app));
	const hasDatabaseDomains = applications.some(
		(app) => isDatabaseResource(app) && deployments[app.id]?.domains.length,
	);
	const domainColumn = hasDomains ? 264 : 0;
	let appY = 0;
	let databaseY = 0;

	for (const app of applications) {
		const database = isDatabaseResource(app);
		const domains = deployments[app.id]?.domains ?? [];
		const y = database ? databaseY : appY;
		const x =
			domainColumn + (database && hasApplications ? 356 + (hasDatabaseDomains ? 264 : 0) : 0);
		const height = Math.max(132, domains.length * 54 + 16);
		const id = `app:${app.id}`;
		nodes.push({
			id,
			type: 'environment',
			position: { x, y: y + (height - 132) / 2 },
			data: { kind: 'resource', applicationId: app.id },
		});
		if (database) databaseY += height;
		else appY += height;

		for (const [index, domain] of domains.entries()) {
			const domainId = `domain:${domain.id}`;
			const host = domain.host + (domain.path ?? '');
			nodes.push({
				id: domainId,
				type: 'environment',
				draggable: false,
				position: { x: x - domainColumn, y: y + (height - domains.length * 54) / 2 + index * 54 },
				data: { kind: 'domain', applicationId: app.id, host },
			});
			edges.push({
				id: domainId,
				source: domainId,
				target: id,
				ariaLabel: `${host} → ${app.name}`,
			});
		}
		for (const consumer of consumers[app.id] ?? []) {
			const sourceName = applicationNames.get(consumer.application_id);
			if (!sourceName || consumer.application_id === app.id) continue;
			edges.push({
				id: JSON.stringify([consumer.application_id, app.id]),
				source: `app:${consumer.application_id}`,
				target: id,
				class: 'environment-private-edge',
				ariaLabel: `${sourceName} → ${app.name}`,
			});
		}
	}
	return { nodes, edges };
}
