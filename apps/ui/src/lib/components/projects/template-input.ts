import type { ServerSummaryDto } from '#lib/clients/project-client.js';
import { t } from '#lib/i18n/index.svelte.js';
import { toast } from '#lib/utils/toast.js';

export type TemplateFormProps<Created> = {
	organizationId: string;
	projectId: string;
	environmentId: string;
	takenNames: ReadonlySet<string>;
	servers?: ServerSummaryDto[];
	serverId: string;
	onCreated: (created: Created) => Promise<void>;
	onBack: () => void;
	onCancel: () => void;
};

type NumberInput = number | '';

export function optionalNumber(value: NumberInput): number | undefined {
	return value === '' || !Number.isFinite(value) ? undefined : value;
}

export function validateTemplateName(applicationName: string): boolean {
	if (!applicationName.trim()) {
		toast.error(t('projects.template_common.application_name_required'));
		return false;
	}
	return true;
}

export function validatePublicPort(publicAccess: boolean, hostPort: NumberInput): boolean {
	const port = optionalNumber(hostPort);
	if (publicAccess && (port === undefined || !Number.isInteger(port) || port < 1 || port > 65535)) {
		toast.error(t('projects.template_common.public_port_invalid'));
		return false;
	}
	return true;
}

export function validateRuntimeLimits(
	runtimeCpuCores: NumberInput,
	runtimeMemoryMib: NumberInput,
): boolean {
	if (
		(runtimeCpuCores !== '' || runtimeMemoryMib !== '') &&
		(!optionalNumber(runtimeCpuCores) || !optionalNumber(runtimeMemoryMib))
	) {
		toast.error(t('projects.template_common.runtime_limits_both_required'));
		return false;
	}
	return true;
}
