import { t } from '#lib/i18n/index.svelte.js';
import type { DeploymentRunActorDto } from '#lib/clients/project-client.js';

export const isActiveDeployment = (status: string) =>
	['queued', 'building', 'deploying', 'cancel_requested'].includes(status);

export function deploymentActionLabel(triggeredBy: string | null): string {
	switch (triggeredBy) {
		case 'manual_start':
			return t('projects.environment.start');
		case 'manual_stop':
			return t('projects.environment.stop');
		case 'manual_remove':
			return t('projects.domain_form.remove');
		default:
			return t('organizations.queue.deploy');
	}
}

export function deploymentTriggerLabel(triggeredBy: string | null): string {
	if (triggeredBy === 'assistant_deploy') return 'AI assistant';
	return triggeredBy === 'webhook' || triggeredBy === 'deploy_hook' ? 'Automatic' : 'Manual';
}

export function deploymentActorLabel(
	actor: DeploymentRunActorDto | null,
	triggeredBy: string | null,
): string {
	// A run the assistant queued names the assistant first: the actor is the
	// person who confirmed it, which is true but not what the row is about.
	if (triggeredBy === 'assistant_deploy') {
		return actor ? `AI assistant · confirmed by ${actor.name}` : 'AI assistant';
	}
	if (actor) return `${actor.name} · ${actor.email}`;
	if (triggeredBy?.startsWith('manual_')) return 'Deleted user';
	return deploymentTriggerLabel(triggeredBy);
}
