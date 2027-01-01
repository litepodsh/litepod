import { api } from './base-client';

export type IngressMode = 'central' | 'public_edge' | 'private_relay' | 'private_only';
export type PodmanMode = 'rootless' | 'rootful';
/** `build` servers only build images for build servers; no application runs on them. */
export type ServerRole = 'deploy' | 'build';
export type ServerState =
	| 'needs_verification'
	| 'needs_setup'
	| 'setting_up'
	| 'ready'
	| 'degraded'
	| 'offline'
	| 'unsupported';
export type VulnerabilitySummary = {
	critical: number;
	high: number;
	medium: number;
	low: number;
	other: number;
	fixable: number;
	known_exploited: number;
	urgent: number;
	total: number;
};
export type VulnerabilityFinding = {
	id: string;
	severity: 'critical' | 'high' | 'medium' | 'low' | 'negligible' | 'unknown';
	package: string;
	version: string;
	fixed_in: string | null;
	known_exploited: boolean;
	risk: number;
	url: string | null;
};
export type VulnerabilityScan = {
	enabled: boolean;
	status: 'idle' | 'running' | 'completed' | 'failed' | null;
	started_at: number | null;
	finished_at: number | null;
	scanned_at: number | null;
	error: string | null;
	summary: VulnerabilitySummary | null;
	findings: VulnerabilityFinding[];
	truncated: boolean;
};
export type Server = {
	vulnerabilities?: VulnerabilitySummary | null;
	id: string;
	kind: string;
	name: string;
	ingress_mode: IngressMode;
	podman_mode: PodmanMode;
	state: ServerState;
	public_address: string | null;
	reverse_ssh?: boolean;
	require_pq_kex?: boolean;
	ssh_kex?: string | null;
	ssh_kex_post_quantum?: boolean | null;
	ssh_key_algorithm?: string | null;
	ssh_host: string | null;
	ssh_port: number | null;
	ssh_user: string | null;
	host_key_fingerprint: string | null;
	assigned_application_count: number;
	/** `null` is the instance-wide local server; anything else is owned by that organization. */
	organization_id: string | null;
	role: ServerRole;
	facts: {
		os: string | null;
		version: string | null;
		architecture: string | null;
		cpu_model?: string | null;
		cpu_physical_cores?: number | null;
		cpu_threads?: number | null;
		cpu_virtualization?: string | null;
		incus_version?: string | null;
		kvm_access?: boolean | null;
		iommu_groups?: number | null;
		podman_version: string | null;
		caddy_version: string | null;
		swap_bytes: number | null;
		/** No swap and 16 GiB of RAM or less; the UI offers to create a swap file. */
		swap_recommended: boolean;
		/** The `serverctl` script on a public-edge server; `null` when its version is unknown. */
		helper: {
			/** `0` is a copy too old to report a version. */
			installed: number;
			latest: number;
			outdated: boolean;
			/** What the installed copy is missing, oldest release first. */
			changes: { version: number; summary: string; changes: string[] }[];
		} | null;
		capacity: {
			cpu_cores: number | null;
			memory_bytes: number | null;
			disk_free_bytes: number | null;
		};
	};
	last_error: { code: string; message: string } | null;
};
export type ServerJob = {
	id: string;
	server_id: string;
	kind: string;
	status: 'queued' | 'running' | 'succeeded' | 'failed';
	phase: string;
	log: string;
	error: { code: string; message: string } | null;
	created_at: number;
	started_at: number | null;
	finished_at: number | null;
};
/** One pin on the fleet map. Coordinates are `null` when the address could not be placed. */
export type ServerGeo = {
	server_id: string;
	name: string;
	kind: string;
	state: ServerState;
	ingress_mode: IngressMode;
	/** The instance's own host, the one every remote server hangs off. */
	is_main: boolean;
	latitude: number | null;
	longitude: number | null;
	city: string | null;
	country: string | null;
	/** IANA zone, for the server's own wall clock. */
	timezone: string | null;
	asn: string | null;
	unlocated_reason: 'no_address' | 'private_address' | 'lookup_failed' | null;
};
export type ServerRegistration = { server: Server; generated_public_key: string | null };
export type RemoteServerCapacity = { available: boolean; reason: string | null };
/** `authorized_keys_command` is the paste-ready installer for `public_key`. */
export type ServerPublicKey = { public_key: string; authorized_keys_command: string };
export type ServerPreflight = { server: Server; observed_host_key_fingerprint: string | null };
/** An application blocking a server's removal, named by project and environment. */
export type ServerAssignedApplication = {
	id: string;
	name: string;
	environment_id: string;
	environment_name: string;
	project_id: string;
	project_name: string;
	deploy_type: 'static' | 'git' | 'compose';
	template_kind: string | null;
	icon_url: string | null;
	catalog_icon_url: string | null;
};
/** One published host port, from one of the three sources litepod tracks. */
export type ServerPort = {
	application_id: string;
	application_name: string;
	service: string | null;
	host_ip: string | null;
	host_port: string;
	container_port: string;
	protocol: string;
	source: 'compose' | 'port-override' | 'managed-endpoint' | 'host-network';
};
/** A container that exits non-zero still comes back as a result, so the output can be shown. */
export type ServerTestDeploy = {
	success: boolean;
	image: string;
	exit_code: number;
	stdout: string;
	stderr: string;
	duration_ms: number;
};
export type ServerMaintenanceResult = {
	action: string;
	success: boolean;
	stdout: string;
	stderr: string;
	duration_ms: number;
};

export type SshKeyType = 'ed25519' | 'ecdsa' | 'mldsa44-ed25519' | 'mldsa87-p384';

export type CreateServerInput = {
	require_pq_kex?: boolean;
	reverse_ssh?: boolean;
	name: string;
	host: string;
	port: number;
	user: string;
	ingress_mode: Exclude<IngressMode, 'central'>;
	podman_mode: PodmanMode;
	public_address?: string;
	credential:
		| { kind: 'auto' }
		| { kind: 'generate'; key_type?: SshKeyType }
		| { kind: 'import'; private_key: string };
	role: ServerRole;
};

/** Keeps registration payload construction testable and avoids UI-specific defaults. */
export function createServerRequest(input: CreateServerInput): CreateServerInput {
	return { ...input, credential: { ...input.credential } };
}

/** The primary next action is derived only from safe server state. */
export function serverActionLabel(server: Pick<Server, 'state'>): string {
	if (server.state === 'needs_setup') return 'Set up server';
	if (server.state === 'degraded') return 'Repair server';
	return 'Continue setup';
}

/** Servers are owned by an organization, so every call is scoped to one. */
const base = (organizationId: string) =>
	`/api/v1/organizations/${encodeURIComponent(organizationId)}/servers`;
const path = (organizationId: string, id: string, suffix = '') =>
	`${base(organizationId)}/${encodeURIComponent(id)}${suffix}`;

export type VirtualMachine = {
	name: string;
	status: string;
	cpu: number | null;
	memory: number | null;
	disk: number | null;
	iso: string | null;
};
export type VmRequest =
	| { action: 'list' }
	| { action: 'start' | 'stop' | 'eject'; name: string }
	| {
			action: 'create';
			name: string;
			iso: string;
			cpu: number;
			memory: number;
			disk: number;
			windows: boolean;
	  };

export async function runnerVm(org: string, request: VmRequest) {
	const { data } = await api<{ vms: VirtualMachine[] }>(path(org, 'local', '/runner-vm'), {
		method: 'POST',
		body: JSON.stringify(request),
	});
	if (!Array.isArray(data?.vms)) throw new Error('Invalid VM response');
	return data.vms;
}

export async function listServers(organizationId: string): Promise<Server[]> {
	return (await api<Server[]>(base(organizationId))).data ?? [];
}
export async function getSshKeyTypes(organizationId: string): Promise<SshKeyType[]> {
	return (await api<SshKeyType[]>(`${base(organizationId)}/ssh-key-types`)).data ?? [];
}
/** Every server this organization can see, geolocated from its public address. */
export async function listServerGeo(organizationId: string): Promise<ServerGeo[]> {
	return (await api<ServerGeo[]>(`${base(organizationId)}/geo`)).data ?? [];
}
export async function getRemoteServerCapacity(
	organizationId: string,
): Promise<RemoteServerCapacity> {
	return (await api<RemoteServerCapacity>(`${base(organizationId)}/remote-capacity`)).data!;
}
export async function getServer(organizationId: string, id: string): Promise<Server> {
	return (await api<Server>(path(organizationId, id))).data!;
}
export async function createServer(
	organizationId: string,
	input: CreateServerInput,
): Promise<ServerRegistration> {
	return (
		await api<ServerRegistration>(base(organizationId), {
			method: 'POST',
			body: JSON.stringify(createServerRequest(input)),
		})
	).data!;
}
export async function deleteServer(organizationId: string, id: string): Promise<void> {
	await api(path(organizationId, id), { method: 'DELETE' });
}
export async function renameServer(
	organizationId: string,
	id: string,
	name: string,
): Promise<Server> {
	return (
		await api<Server>(path(organizationId, id), {
			method: 'PATCH',
			body: JSON.stringify({ name }),
		})
	).data!;
}
export async function getServerPublicKey(
	organizationId: string,
	id: string,
): Promise<ServerPublicKey> {
	return (await api<ServerPublicKey>(path(organizationId, id, '/public-key'))).data!;
}
export async function getTunnelCommand(organizationId: string, id: string): Promise<string | null> {
	return (
		(await api<string | null>(path(organizationId, id, '/tunnel-command'), { method: 'POST' }))
			.data ?? null
	);
}
export async function preflightServer(
	organizationId: string,
	id: string,
): Promise<ServerPreflight> {
	return (await api<ServerPreflight>(path(organizationId, id, '/preflight'), { method: 'POST' }))
		.data!;
}
export async function confirmHostKey(
	organizationId: string,
	id: string,
	fingerprint: string,
): Promise<Server> {
	return (
		await api<Server>(path(organizationId, id, '/confirm-host-key'), {
			method: 'POST',
			body: JSON.stringify({ fingerprint }),
		})
	).data!;
}
export async function setupServer(
	organizationId: string,
	id: string,
	repair = false,
): Promise<ServerJob> {
	return (
		await api<ServerJob>(path(organizationId, id, repair ? '/repair' : '/setup'), {
			method: 'POST',
		})
	).data!;
}
export async function healthcheckServer(organizationId: string, id: string): Promise<Server> {
	return (await api<Server>(path(organizationId, id, '/healthcheck'), { method: 'POST' })).data!;
}
async function runMaintenance(
	organizationId: string,
	id: string,
	action: string,
): Promise<ServerMaintenanceResult> {
	return (
		await api<ServerMaintenanceResult>(path(organizationId, id, `/maintenance/${action}`), {
			method: 'POST',
		})
	).data!;
}
export function updateServerPackages(
	organizationId: string,
	id: string,
): Promise<ServerMaintenanceResult> {
	return runMaintenance(organizationId, id, 'update-packages');
}
export function restartServer(
	organizationId: string,
	id: string,
): Promise<ServerMaintenanceResult> {
	return runMaintenance(organizationId, id, 'restart');
}
export function pruneServerImages(
	organizationId: string,
	id: string,
): Promise<ServerMaintenanceResult> {
	return runMaintenance(organizationId, id, 'prune-images');
}
export function restartServerPodman(
	organizationId: string,
	id: string,
): Promise<ServerMaintenanceResult> {
	return runMaintenance(organizationId, id, 'restart-podman');
}
export function checkServerDisk(
	organizationId: string,
	id: string,
): Promise<ServerMaintenanceResult> {
	return runMaintenance(organizationId, id, 'check-disk');
}
export function createServerSwap(
	organizationId: string,
	id: string,
): Promise<ServerMaintenanceResult> {
	return runMaintenance(organizationId, id, 'create-swap');
}
export type ServerSecurity = {
	password_login: boolean | null;
	root_login: string | null;
	ssh_level: 'recommended' | 'strict' | null;
	firewall: 'ufw' | 'firewalld' | null;
	firewall_active: boolean;
	fail2ban: 'active' | 'inactive' | 'missing';
	banned_ips: number | null;
	auto_updates: boolean | null;
	security_updates: number | null;
	reboot_required: boolean;
	public_ports: number[];
	ssh_settings: { recommended: string; strict: string } | null;
};
export type SecurityAction = 'ssh_recommended' | 'ssh_strict' | 'fail2ban' | 'auto_updates';
export async function auditServerSecurity(
	organizationId: string,
	id: string,
): Promise<ServerSecurity> {
	return (
		await api<ServerSecurity>(path(organizationId, id, '/security/audit'), { method: 'POST' })
	).data!;
}
export async function applyServerSecurity(
	organizationId: string,
	id: string,
	action: SecurityAction,
): Promise<ServerMaintenanceResult> {
	return (
		await api<ServerMaintenanceResult>(path(organizationId, id, '/security/apply'), {
			method: 'POST',
			body: JSON.stringify({ action }),
		})
	).data!;
}
export async function getServerVulnerabilities(
	organizationId: string,
	id: string,
): Promise<VulnerabilityScan> {
	return (await api<VulnerabilityScan>(path(organizationId, id, '/vulnerabilities'))).data!;
}
export async function scanServerVulnerabilities(
	organizationId: string,
	id: string,
): Promise<VulnerabilityScan> {
	return (
		await api<VulnerabilityScan>(path(organizationId, id, '/vulnerabilities/scan'), {
			method: 'POST',
		})
	).data!;
}
export async function disableServerVulnerabilities(
	organizationId: string,
	id: string,
): Promise<{ disk_freed: boolean }> {
	return (
		await api<{ disk_freed: boolean }>(path(organizationId, id, '/vulnerabilities'), {
			method: 'DELETE',
		})
	).data!;
}
export function updateServerHelper(
	organizationId: string,
	id: string,
): Promise<ServerMaintenanceResult> {
	return runMaintenance(organizationId, id, 'update-helper');
}
export async function listServerApplications(
	organizationId: string,
	id: string,
): Promise<ServerAssignedApplication[]> {
	return (
		(await api<ServerAssignedApplication[]>(path(organizationId, id, '/applications'))).data ?? []
	);
}
export async function listServerPorts(organizationId: string, id: string): Promise<ServerPort[]> {
	return (await api<ServerPort[]>(path(organizationId, id, '/ports'))).data ?? [];
}
export async function testDeployServer(
	organizationId: string,
	id: string,
): Promise<ServerTestDeploy> {
	return (await api<ServerTestDeploy>(path(organizationId, id, '/test-deploy'), { method: 'POST' }))
		.data!;
}
export async function listServerJobs(organizationId: string, id: string): Promise<ServerJob[]> {
	return (await api<ServerJob[]>(path(organizationId, id, '/jobs'))).data ?? [];
}

/** A registry login saved once for the organization; the password never comes back. */
export type RegistryCredential = {
	id: string;
	registry: string;
	username: string;
	updated_at: number;
};

const registries = (organizationId: string) =>
	`/api/v1/organizations/${encodeURIComponent(organizationId)}/registry-credentials`;

export async function listRegistryCredentials(
	organizationId: string,
): Promise<RegistryCredential[]> {
	return (await api<RegistryCredential[]>(registries(organizationId))).data ?? [];
}
/** Saving a registry that already has a login replaces it. */
export async function saveRegistryCredential(
	organizationId: string,
	input: { registry: string; username: string; password: string },
): Promise<RegistryCredential> {
	return (
		await api<RegistryCredential>(registries(organizationId), {
			method: 'POST',
			body: JSON.stringify(input),
		})
	).data!;
}
export async function deleteRegistryCredential(organizationId: string, id: string): Promise<void> {
	await api(`${registries(organizationId)}/${encodeURIComponent(id)}`, { method: 'DELETE' });
}
