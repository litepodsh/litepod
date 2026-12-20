<script lang="ts">
	import type { DomainInput } from '#lib/clients/project-client.js';
	import { onDestroy, onMount } from 'svelte';
	import { page } from '$app/state';
	import { afterNavigate, goto, refreshAll } from '$app/navigation';
	import SkeletonRows from '#lib/components/custom/skeleton-rows.svelte';
	import ApplicationGeneralTab from '#lib/components/projects/application-general-tab.svelte';
	import ApplicationEnvironmentTab from '#lib/components/projects/application-environment-tab.svelte';
	import ApplicationContainersTab from '#lib/components/projects/application-containers-tab.svelte';
	import ApplicationNetworksTab from '#lib/components/projects/application-networks-tab.svelte';
	import ApplicationVolumesTab from '#lib/components/projects/application-volumes-tab.svelte';
	import ApplicationDomainsTab from '#lib/components/projects/application-domains-tab.svelte';
	import PostgresResourceDetail from '#lib/components/projects/postgres-resource-detail.svelte';
	import MariaDbResourceDetail from '#lib/components/projects/mariadb-resource-detail.svelte';
	import DragonflyDbResourceDetail from '#lib/components/projects/dragonflydb-resource-detail.svelte';
	import KeyDbResourceDetail from '#lib/components/projects/keydb-resource-detail.svelte';
	import SqlServerResourceDetail from '#lib/components/projects/sqlserver-resource-detail.svelte';
	import ServerMark from '#lib/components/servers/server-mark.svelte';
	import OsIcon from '#lib/components/os-icon.svelte';
	import ServerGroupMark from '#lib/components/server-groups/server-group-mark.svelte';
	import { getServerGroup } from '#lib/clients/server-group-client.js';
	import ApplicationIcon from '#lib/components/projects/application-icon.svelte';
	import ProjectIcon from '#lib/components/projects/project-icon.svelte';
	import { isDisplayableImageUrl } from '#lib/utils/application-card-icon.js';
	import { isNamedIcon } from '#lib/utils/organization-icons.js';
	import OrganizationIcon from '#lib/components/organization-icon.svelte';
	import MongoDbResourceDetail from '#lib/components/projects/mongodb-resource-detail.svelte';
	import ClickHouseResourceDetail from '#lib/components/projects/clickhouse-resource-detail.svelte';
	import RedeployConfirmDialog from '#lib/components/projects/redeploy-confirm-dialog.svelte';
	import RedeployWithPullDialog from '#lib/components/projects/redeploy-with-pull-dialog.svelte';
	import ApplicationLogsTab from '#lib/components/projects/application-logs-tab.svelte';
	import { askAboutLogs } from '#lib/components/assistant/thread.svelte.js';
	import CatalogUpdateBanner from '#lib/components/projects/catalog-update-banner.svelte';
	import ApplicationDeploymentTab from '#lib/components/projects/application-deployment-tab.svelte';
	import ApplicationTerminalTab from '#lib/components/projects/application-terminal-tab.svelte';
	import CapsuleTabs from '#lib/components/custom/capsule-tabs.svelte';
	import ApplicationMetricsTab from '#lib/components/projects/application-metrics-tab.svelte';
	import AnalyticsPanel from '#lib/components/analytics/analytics-panel.svelte';
	import {
		getApplicationAnalytics,
		getApplicationPathAnalytics,
	} from '#lib/clients/analytics-client.js';
	import ApplicationTasksTab from '#lib/components/projects/application-tasks-tab.svelte';
	import ApplicationAdvancedTab from '#lib/components/projects/application-advanced-tab.svelte';
	import ApplicationBootPolicyCard from '#lib/components/projects/application-boot-policy-card.svelte';
	import ApplicationBuildServerCard from '#lib/components/projects/application-build-server-card.svelte';
	import ApplicationMoveCard from '#lib/components/projects/application-move-card.svelte';
	import ApplicationPreviewsCard from '#lib/components/projects/application-previews-card.svelte';
	import ApplicationMaintenanceCard from '#lib/components/projects/application-maintenance-card.svelte';
	import ApplicationErrorPageCard from '#lib/components/projects/application-error-page-card.svelte';
	import DatabaseBackupTab from '#lib/components/projects/database-backup-tab.svelte';
	import ApplicationFormDialog from '#lib/components/projects/application-form-dialog.svelte';
	import DeleteResourceDialog from '#lib/components/projects/delete-resource-dialog.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Tooltip from '#lib/components/ui/tooltip/index.js';
	import { tabIndexFromKeydown } from '#lib/utils/tab-shortcut.js';
	import PencilIcon from '@lucide/svelte/icons/pencil';
	import ServerIcon from '@lucide/svelte/icons/server';
	import BoxesIcon from '@lucide/svelte/icons/boxes';
	import BoxIcon from '@lucide/svelte/icons/box';
	import FolderKanbanIcon from '@lucide/svelte/icons/folder-kanban';
	import LayersIcon from '@lucide/svelte/icons/layers';
	import Trash2Icon from '@lucide/svelte/icons/trash-2';
	import GitBranchIcon from '@lucide/svelte/icons/git-branch';
	import FileCode2Icon from '@lucide/svelte/icons/file-code-2';
	import ContainerIcon from '@lucide/svelte/icons/container';
	import {
		applicationVolumeWorkspace,
		managedVolumeWorkspace,
		volumeBackups,
		volumeRestores,
		appVolumeBackups,
		composeContentGet,
		composeContentPut,
		composeDeploy,
		composeStart as composeStartApi,
		composeStatus as composeStatusApi,
		composeStop as composeStopApi,
		composeValidate,
		createDomain,
		deleteApplication,
		deleteDeploymentRun,
		deleteDeploymentRuns,
		deleteDomain,
		deployApplication,
		retryReplicaDeploy,
		generateDomain,
		getApplication,
		getResourceBaseline,
		getApplicationSource,
		getApplicationVolumes,
		listManagedVolumes,
		createManagedVolume,
		attachManagedVolume,
		detachManagedVolume,
		deleteManagedVolume,
		getPortConstraints,
		getProject,
		getDeployment,
		getEnvironmentVariables,
		getDeploymentRun,
		getDeploymentQueueJob,
		listDeploymentQueue,
		listDeploymentRuns,
		listDomains,
		validateDomainDns,
		validateHostDns,
		saveApplicationSource,
		saveEnvironmentVariables,
		setCleanBuild,
		setRuntimeLimits,
		stopApplication,
		startApplication,
		removeApplicationRuntime,
		streamDeploymentQueueEvents,
		updateDomain,
		uploadApplicationArtifact,
		deleteApplicationArtifact,
		applicationArtifactDownloadUrl,
		applicationSourceArchiveDownloadUrl,
		uploadApplicationSourceArchive,
		updateApplication,
		uploadApplicationIcon,
		getContainerStatus,
		getApplicationNetworks,
		listResourceNetworks,
		attachResourceNetwork,
		detachResourceNetwork,
		probeApplicationNetwork,
		getApplicationNetworkStats,
		randomSslipHost,
		listComposeProxyRoutes,
		saveComposeProxyRoute,
		getDomainMarkers,
		getBasicAuth,
		getMaintenance,
		updateBasicAuth,
		addBasicAuthUser,
		deleteBasicAuthUser,
		type ComposeProxyRoute,
		type DomainMarkersDto,
		type ApplicationDto,
		type BasicAuthConfigDto,
		type ComposeServiceStatus,
		type ContainerStatusDto,
		type ApplicationNetworkOverviewDto,
		type ResourceNetworkLinkDto,
		type LinkedApplicationDto,
		type DeploymentDto,
		type DeploymentJobDto,
		type DeploymentQueueEvent,
		type DeploymentRunDetailDto,
		type DeploymentRunDto,
		type DeploymentRunLogDto,
		type DomainDto,
		type EnvironmentDto,
		listProjects,
		type PortConstraintsDto,
		type PortMapping,
		type ProjectDetailDto,
		type ProjectDto,
		type ServerSummaryDto,
		type SourceConfigDto,
		type ValidationResponse,
		type VolumeDto,
		type ManagedVolumeDto,
		type CreateManagedVolumeInput,
		getDeployHook,
		rotateDeployHook,
		rollbackDeploymentRun,
		type DeployHookDto,
		getHealthCheck,
		updateHealthCheck,
		type HealthCheckDto,
		type UpdateHealthCheckInput,
	} from '#lib/clients/project-client.js';
	import {
		listGitBranches,
		listPublicGitBranches,
		listGitProviders,
		listGitRepositories,
		type GitProviderDto,
		type GitRepositoryDto,
	} from '#lib/clients/git-provider-client.js';
	import { getServer, type Server } from '#lib/clients/server-client.js';
	import { listMembers, listOrganizations } from '#lib/clients/organization-client.js';
	import { getMe } from '#lib/clients/auth-client.js';
	import ServerTerminalDialog from '#lib/components/servers/server-terminal-dialog.svelte';
	import { catalogTemplateDocsUrl, getCatalogTemplate } from '#lib/clients/template-client.js';
	import {
		resolveSelectedOrganization,
		setSelectedOrganizationId,
	} from '#lib/utils/selected-organization.js';
	import { setPageBreadcrumbs, setProjectsOnlyCrumb } from '#lib/state/page-header.svelte.js';
	import {
		clearScopeHero,
		clearShellTabs,
		setScopeHero,
		setShellTabs,
	} from '#lib/state/shell.svelte.js';
	import { APPLICATION_TAB_ICONS } from '#lib/navigation/application-tab-icons.js';
	import RefreshCwIcon from '@lucide/svelte/icons/refresh-cw';
	import PlayIcon from '@lucide/svelte/icons/play';
	import SquareIcon from '@lucide/svelte/icons/square';
	import {
		createDeferredTabLoader,
		type ApplicationDeferredTab,
	} from '#lib/utils/application-tab-loaders.js';
	import { environmentApplicationsHref, resolveEnvironment } from '#lib/utils/environment-route.js';
	import { queueEventAction } from '#lib/utils/deployment-queue-events.js';
	import { toast } from '#lib/utils/toast.js';
	import { invalidateOnboarding } from '#lib/state/onboarding.svelte.js';
	import { allowed } from '#lib/state/permissions.svelte.js';
	import { isRunning } from '#lib/utils/container-status.js';
	import { makePrivateNetworkExplicit } from '#lib/utils/compose-private-network.js';
	import {
		metricContainerIds,
		metricIndex,
		streamApplicationContainerMetrics,
		type ContainerMetric,
		type ContainerMetricsSnapshot,
	} from '#lib/clients/container-metrics-client.js';
	import { t } from '#lib/i18n/index.svelte.js';

	const projectId = $derived(page.params.project_id ?? '');
	const environmentReference = $derived(page.params.environment_id ?? '');
	const applicationId = $derived(page.params.application_id ?? '');
	let projects = $state<ProjectDto[]>([]);
	let projectDetail = $state<ProjectDetailDto | null>(null);
	let environment = $state<EnvironmentDto | null>(null);
	let application = $state<ApplicationDto | null>(null);
	// Catalog-provided `ui` path, resolved by the API. Falls back to the derived
	// path while it loads or when the catalog is unreachable.
	let templateUiUrl = $state<string | null>(null);

	const templateDocsUrl = $derived(
		application?.catalog_template_id
			? (templateUiUrl ?? catalogTemplateDocsUrl(application.catalog_template_id))
			: null,
	);

	$effect(() => {
		const templateId = application?.catalog_template_id;
		if (!templateId) {
			templateUiUrl = null;
			return;
		}
		let active = true;
		void getCatalogTemplate(templateId)
			.then((template) => {
				if (active) templateUiUrl = template.ui_url;
			})
			.catch(() => {});
		return () => {
			active = false;
		};
	});
	let loading = $state(true);
	let error = $state<string | null>(null);
	let failedIconApplicationIds = $state<Set<string>>(new Set());
	let projectIconFailed = $state(false);
	$effect(() => {
		// Reset the fallback when the project (or its icon) changes.
		void projectDetail?.project.icon_url;
		projectIconFailed = false;
	});
	let organizationId = $state('');
	let generation = 0;
	let deployment = $state<DeploymentDto | null>(null);
	let runtimeEnvironmentContent = $state('');
	let buildEnvironmentContent = $state('');
	// Names only, so the Compose editor can flag undefined ${VAR} without waiting
	// for the deferred Environment tab to load.
	let runtimeVariableNames = $state<string[]>([]);
	let busy = $state(false);
	let volumes = $state<VolumeDto[]>([]);
	let managedVolumes = $state<ManagedVolumeDto[]>([]);
	let domains = $state<DomainDto[]>([]);
	let domainServer = $state<Server | null>(null);
	// Host shell row on the Terminals tab: same gate as the servers page console
	// (SysAdmin or org Admin), and only for single-server apps; a group app has no
	// one host to open, so the row stays hidden.
	let hostServer = $state<Server | null>(null);
	let hostShellOpen = $state(false);
	let hostServerLoadedFor = '';
	$effect(() => {
		const serverId = application?.server?.id;
		if (activeTab !== 'terminal' || !serverId || !organizationId) return;
		const key = organizationId + '/' + serverId;
		if (hostServerLoadedFor === key) return;
		hostServerLoadedFor = key;
		hostServer = null;
		const orgId = organizationId;
		void (async () => {
			const me = await getMe();
			const canManage =
				me.is_sysadmin ||
				(await listMembers(orgId)).some(
					(member) => member.user_id === me.user_id && member.role_id <= 1,
				);
			if (!canManage) return;
			const server = await getServer(orgId, serverId);
			if (hostServerLoadedFor === key && server.state === 'ready') hostServer = server;
		})().catch(() => {});
	});
	let pinServers = $state<ServerSummaryDto[]>([]);
	let source = $state<SourceConfigDto | null>(null);
	let basicAuth = $state<BasicAuthConfigDto | null>(null);
	/** Visitors are being shown the maintenance page. Read once the application is known,
	 *  and kept current by the Maintenance card when it is switched. */
	let maintenanceEnabled = $state(false);
	$effect(() => {
		if (!organizationId || !environment) return;
		getMaintenance(organizationId, projectId, environment.id, applicationId)
			.then((state) => (maintenanceEnabled = state.enabled))
			.catch(() => {
				// A header hint: not worth an error toast when the read is refused.
			});
	});
	let gitProviders = $state<GitProviderDto[]>([]);
	let deployHook = $state<DeployHookDto | null>(null);
	let healthCheck = $state<HealthCheckDto | null>(null);
	let portConstraints = $state<PortConstraintsDto>({ reserved_ports: [], taken_ports: [] });
	let redeployOpen = $state(false);
	let redeployPort = $state<number | null>(null);
	let redeployWithPullOpen = $state(false);
	let editApplicationOpen = $state(false);
	let deleteDialogOpen = $state(false);
	let deploymentRuns = $state<DeploymentRunDto[]>([]);
	let selectedDeploymentRun = $state<DeploymentRunDetailDto | null>(null);
	let pendingDeploymentRunId = $state<string | null>(null);
	let outputRequest = 0;
	let liveLogsPaused = $state(false);
	let activeDeploymentJobId = $state<string | null>(null);
	let activeDeploymentStatus = $state<string | null>(null);
	const ACTIVE_JOB_STATUSES = ['queued', 'building', 'deploying'];
	// The run a live SSE stream is actually reporting on. `liveStatus` must
	// only reach the deployment tab when this matches the selected run -
	// otherwise selecting an old run shows whatever the live job's status
	// happens to be, not that run's own status.
	let activeDeploymentRunId = $state<string | null>(null);
	const MAX_VISIBLE_DEPLOYMENT_LOGS = 1_000;
	let deploymentStreamState = $state<'idle' | 'live' | 'reconnecting' | 'error'>('idle');
	let deploymentStreamRetryCount = $state(0);
	let deploymentEvents: EventSource | null = null;
	let containerStatus = $state<ContainerStatusDto | null>(null);
	let networkOverview = $state<ApplicationNetworkOverviewDto | null>(null);
	let networkError = $state<string | null>(null);
	let resourceLinks = $state<ResourceNetworkLinkDto[]>([]);
	let resourceConsumers = $state<LinkedApplicationDto[]>([]);
	let resourceLinksLoading = $state(false);
	let metricsDisconnected = $state(false);
	let containerMetrics = $state<Map<string, ContainerMetric>>(new Map());
	let composeContent = $state('');
	let composePortMappings = $state<PortMapping[]>([]);
	let composeServiceStatuses = $state<ComposeServiceStatus[]>([]);
	let composeServices = $state<{ name: string; suggested_internal_ports: number[] }[]>([]);
	let composeProxyRoutes = $state<ComposeProxyRoute[]>([]);
	let domainMarkers = $state<DomainMarkersDto | null>(null);
	let refreshingTab = $state(false);
	// Runtime status is not cosmetic outside General: it gates the Terminal and
	// Containers tabs and the start/stop controls, so it keeps refreshing everywhere,
	// just more slowly where it is not on screen.
	const CONTAINER_STATUS_POLL_ACTIVE_MS = 15_000;
	const CONTAINER_STATUS_POLL_BACKGROUND_MS = 60_000;
	const STATUS_VISIBLE_TABS = ['general', 'containers', 'logs', 'terminal'];
	const baseTabItems = $derived([
		{ value: 'general', label: t('projects.application.general') },
		{ value: 'environment', label: t('projects.application.environment') },
		{ value: 'domains', label: t('projects.application.domains') },
		{ value: 'deployment', label: t('projects.application.deployment') },
		{ value: 'containers', label: t('projects.application.containers') },
		{ value: 'terminal', label: t('projects.application.terminal') },
		{ value: 'logs', label: t('projects.application.logs') },
		{ value: 'analytics', label: t('projects.application.analytics') },
		{ value: 'tasks', label: t('projects.application.tasks') },
		{ value: 'advanced', label: t('projects.application.advanced') },
	]);
	const defaultTab = 'general';
	const containerTabs = $derived([
		{ value: 'containers', label: t('projects.application.overview') },
		{ value: 'metrics', label: t('projects.application.metrics') },
		{ value: 'networks', label: t('projects.application_networks.title') },
		{ value: 'volumes', label: t('projects.application.volumes') },
	]);
	const isInfrastructureTemplate = $derived(
		application?.template_kind === 'postgres' ||
			application?.template_kind === 'mariadb' ||
			application?.template_kind === 'dragonflydb' ||
			application?.template_kind === 'keydb' ||
			application?.template_kind === 'sqlserver' ||
			application?.template_kind === 'mongodb' ||
			application?.template_kind === 'clickhouse',
	);
	// Managed databases with a backup path (SQL Server's .bak flow is excluded).
	const isDatabaseBackupSupported = $derived(
		['postgres', 'mariadb', 'mongodb', 'dragonflydb', 'keydb'].includes(
			application?.template_kind ?? '',
		),
	);
	const hasRunningContainer = $derived(
		source?.deploy_type === 'compose'
			? composeServiceStatuses.some((service) => isRunning(service.status))
			: isRunning(containerStatus?.status ?? ''),
	);
	function buildTabItems() {
		const target = { projectId, environmentId: environment?.id };
		const items = baseTabItems
			// Databases serve no HTTP: no domains, no request analytics.
			.filter(
				(item) =>
					!isInfrastructureTemplate || (item.value !== 'domains' && item.value !== 'analytics'),
			)
			.filter((item) => item.value !== 'terminal' || allowed('app.exec', target))
			.map((item) =>
				isInfrastructureTemplate && item.value === 'general'
					? { ...item, label: t('projects.application.overview') }
					: item,
			)
			.map((item) => {
				if (item.value === 'terminal') {
					return {
						...item,
						disabled: !hasRunningContainer,
						disabledTooltip: t('projects.application.terminal_disabled'),
					};
				}
				return item;
			});
		if (isDatabaseBackupSupported && allowed('backup.read', target)) {
			items.splice(2, 0, { value: 'backups', label: t('projects.application.backups') });
		}
		return items;
	}
	const tabItems = $derived(buildTabItems());

	// Tab selection mirrors ?tab= so it survives reload and deep links. Local
	// state stays the source of truth for rendering; the URL follows it.
	function tabFromUrl(url: typeof page.url) {
		const requested = url.searchParams.get('tab');
		if (requested === 'map') return 'networks';
		return requested && [...tabItems, ...containerTabs].some((item) => item.value === requested)
			? requested
			: defaultTab;
	}

	let activeTab = $state(tabFromUrl(page.url));
	const inContainers = $derived(containerTabs.some((item) => item.value === activeTab));

	// Follow browser history and links from the deployment indicator, skipping our own shallow updates.
	afterNavigate((navigation) => {
		if (navigation.shallow) return;
		const linkedRun = page.url.searchParams.get('run');
		if (navigation.type !== 'popstate' && !linkedRun) return;
		activeTab = tabFromUrl(page.url);
		if (activeTab === 'deployment' && linkedRun && !loading && deploymentRuns.length) {
			void refreshDeploymentRuns(linkedRun).catch(() =>
				toast.error(t('organizations.queue.output_load_failed')),
			);
		} else if (activeTab === 'domains') void enterDomainsTab();
		else void loadDeferredTab(activeTab);
	});

	async function refreshRuntimeStatus(deployType = source?.deploy_type) {
		if (!organizationId || !environment) return;
		if (healthCheck?.enabled) {
			getHealthCheck(organizationId, projectId, environment.id, applicationId)
				.then((next) => (healthCheck = next))
				.catch(() => {
					// Keep the last known health status when a transient check fails.
				});
		}
		if (deployType === 'compose')
			composeServiceStatuses = await composeStatusApi(
				organizationId,
				projectId,
				environment.id,
				applicationId,
			);
		else
			containerStatus = await getContainerStatus(
				organizationId,
				projectId,
				environment.id,
				applicationId,
			);
	}

	// Poll on every tab, faster where the status is actually rendered. A hidden browser
	// tab skips its ticks and refreshes on the way back: the API may have restarted, or
	// the container may have died, while it sat in the background.
	$effect(() => {
		const deployType = source?.deploy_type;
		if (!organizationId || !environment || loading) return;
		const refresh = () =>
			void refreshRuntimeStatus(deployType).catch(() => {
				// Keep the last known status when a transient runtime check fails.
			});
		refresh();
		const interval = setInterval(
			() => {
				if (document.hidden) return;
				refresh();
			},
			STATUS_VISIBLE_TABS.includes(activeTab)
				? CONTAINER_STATUS_POLL_ACTIVE_MS
				: CONTAINER_STATUS_POLL_BACKGROUND_MS,
		);
		const onVisibilityChange = () => {
			if (!document.hidden) refresh();
		};
		document.addEventListener('visibilitychange', onVisibilityChange);
		return () => {
			clearInterval(interval);
			document.removeEventListener('visibilitychange', onVisibilityChange);
		};
	});

	const currentContainer = $derived(
		containerStatus?.container_name && containerStatus.status !== 'not_found'
			? containerStatus
			: null,
	);
	const hasMetricContainers = $derived(
		metricContainerIds(
			currentContainer,
			source?.deploy_type === 'compose' ? composeServiceStatuses : [],
		).length > 0,
	);
	$effect(() => {
		metricsDisconnected = false;
		if (
			activeTab !== 'containers' ||
			application?.server_group ||
			!hasMetricContainers ||
			!organizationId ||
			!environment
		) {
			containerMetrics = new Map();
			return;
		}
		const stream = streamApplicationContainerMetrics(
			organizationId,
			projectId,
			environment.id,
			applicationId,
		);
		stream.onerror = () => {
			containerMetrics = new Map();
			metricsDisconnected = true;
		};
		const updateMetrics = (event: Event) => {
			try {
				containerMetrics = metricIndex(
					JSON.parse((event as MessageEvent<string>).data) as ContainerMetricsSnapshot,
				);
				metricsDisconnected = false;
			} catch {
				// Ignore malformed stream events and preserve the last valid metrics.
			}
		};
		stream.addEventListener('metrics', updateMetrics);
		return () => {
			stream.onerror = null;
			stream.removeEventListener('metrics', updateMetrics);
			stream.close();
		};
	});

	function isDeferredTab(value: string): value is ApplicationDeferredTab {
		return ['containers', 'deployment', 'domains', 'environment', 'networks', 'volumes'].includes(
			value,
		);
	}

	async function refreshNetworks() {
		if (!environment || !organizationId) return;
		networkError = null;
		void refreshResourceLinks();
		try {
			networkOverview = await getApplicationNetworks(
				organizationId,
				projectId,
				environment.id,
				applicationId,
			);
		} catch (caught) {
			networkError = caught instanceof Error ? caught.message : 'Could not load network topology';
			throw caught;
		}
	}

	// Linkable resources come from the database, not from Podman, so a failure
	// here must not blank out the topology the tab is really about.
	async function refreshResourceLinks() {
		if (!environment || !organizationId) return;
		resourceLinksLoading = true;
		try {
			({ linkable: resourceLinks, consumers: resourceConsumers } = await listResourceNetworks(
				organizationId,
				projectId,
				environment.id,
				applicationId,
			));
		} catch (caught) {
			toast.error(
				caught instanceof Error ? caught.message : 'Could not load the database resources',
			);
		} finally {
			resourceLinksLoading = false;
		}
	}

	async function toggleResourceLink(resourceId: string, linked: boolean) {
		if (!environment || !organizationId) return;
		try {
			({ linkable: resourceLinks, consumers: resourceConsumers } = linked
				? await attachResourceNetwork(
						organizationId,
						projectId,
						environment.id,
						applicationId,
						resourceId,
					)
				: await detachResourceNetwork(
						organizationId,
						projectId,
						environment.id,
						applicationId,
						resourceId,
					));
			toast.success('Redeploy the application to apply the network change.');
		} catch (caught) {
			toast.error(caught instanceof Error ? caught.message : 'Could not change the network link');
		}
	}

	async function probeNetworks() {
		if (!environment || !organizationId) return [];
		const result = await probeApplicationNetwork(
			organizationId,
			projectId,
			environment.id,
			applicationId,
		);
		return result.pairs;
	}

	async function statsNetworks() {
		if (!environment || !organizationId) return [];
		const result = await getApplicationNetworkStats(
			organizationId,
			projectId,
			environment.id,
			applicationId,
		);
		return result.containers;
	}

	const deferredTabs = createDeferredTabLoader({
		containers: () => refreshRuntimeStatus(source?.deploy_type),
		deployment: refreshDeploymentRuns,
		domains: async () => {
			await refreshDomains();
			if (application?.server?.kind === 'ssh') {
				domainServer = await getServer(organizationId, application.server.id).catch(() => null);
			} else domainServer = null;
			if (source?.deploy_type === 'compose') {
				composeProxyRoutes = await listComposeProxyRoutes(
					organizationId,
					projectId,
					environment!.id,
					applicationId,
				);
			}
		},
		environment: refreshEnvironmentVariables,
		networks: refreshNetworks,
		volumes: refreshVolumeState,
	});

	async function loadDeferredTab(value: string) {
		if (!isDeferredTab(value) || !environment || !organizationId || loading) return;
		refreshingTab = true;
		try {
			if (value === 'deployment') await deferredTabs.refresh(value);
			else await deferredTabs.load(value);
		} catch (caught) {
			toast.error(caught instanceof Error ? caught.message : `Could not load ${value}`);
		} finally {
			refreshingTab = false;
		}
	}

	// Hovering a tab starts its fetch; the loader dedupes, so the click reuses it.
	// `deployment` always refreshes on entry, so warming it would be wasted.
	function prefetchTab(value: string) {
		if (value === 'deployment' || !isDeferredTab(value) || !environment || !organizationId) return;
		if (loading) return;
		deferredTabs.load(value).catch(() => {});
	}

	// Entering the domains tab is silent: the page-level load already populated
	// `domains` from the deployment, and the deferred loader is the only thing
	// that fetches the rest (ssh server + compose routes) on top of it. A flash
	// of skeleton just to swap those bits in is worse than briefly stale data.
	async function enterDomainsTab() {
		if (!environment || !organizationId || loading) return;
		try {
			await deferredTabs.load('domains');
		} catch (caught) {
			toast.error(caught instanceof Error ? caught.message : 'Could not load domains');
		}
	}

	function selectTab(value: string, container?: string) {
		activeTab = value;
		const url = new URL(page.url.href);

		if (value === defaultTab) url.searchParams.delete('tab');
		else url.searchParams.set('tab', value);
		url.searchParams.delete('run');
		if (container) url.searchParams.set('container', container);
		else url.searchParams.delete('container');

		goto(url, { shallow: true, replace: true, state: page.state });

		if (value === 'domains') void enterDomainsTab();
		else if (isDeferredTab(value)) void loadDeferredTab(value);
		else if (value === 'general' || value === 'advanced') void refreshTab(value);
	}

	function makePrivateNetworkEditable() {
		const result = makePrivateNetworkExplicit(composeContent, applicationId);
		if (result.kind === 'updated') {
			composeContent = result.content;
			selectTab('general');
			toast.success('Private network added to Compose. Review, save, and redeploy to apply it.');
			return;
		}
		toast.info(
			result.kind === 'already-configured'
				? 'This Compose file already has network configuration. Edit it directly.'
				: 'Could not safely add a network. Edit the Compose file directly.',
		);
	}

	function showDeploymentFailure() {
		toast.error('Deployment failed', {
			action: { label: 'View deployment', onClick: () => selectTab('deployment') },
		});
	}

	function handleTabShortcut(event: KeyboardEvent) {
		// Scoped to the active group, so the shortcut never runs past digit 9.
		const index = tabIndexFromKeydown(event, tabItems.length);
		if (index === null) return;
		const target = tabItems[index];
		if ('disabled' in target && target.disabled) return;
		event.preventDefault();
		selectTab(target.value);
	}

	function switchProject(newProjectId: string) {
		void goto(`/projects/${encodeURIComponent(newProjectId)}`);
	}

	function switchEnvironment(newEnvironmentId: string) {
		const target = projectDetail?.environments.find((item) => item.id === newEnvironmentId);
		if (!target || target.id === environment?.id) return;
		void goto(
			`/projects/${encodeURIComponent(projectId)}/environments/${encodeURIComponent(target.name)}`,
		);
	}

	function switchApplication(newApplicationId: string) {
		if (newApplicationId === applicationId) return;
		void goto(
			`${environmentApplicationsHref(projectId, environment?.name ?? environmentReference)}/${encodeURIComponent(newApplicationId)}`,
		);
	}

	async function loadApplication(pId: string, ref: string, appId: string) {
		const gen = ++generation;
		loading = true;
		error = null;
		projectDetail = null;
		environment = null;
		application = null;
		deployment = null;
		source = null;
		deployHook = null;
		containerStatus = null;
		networkOverview = null;
		networkError = null;
		resourceLinks = [];
		resourceConsumers = [];
		gitProviders = [];
		domains = [];
		domainServer = null;
		portConstraints = { reserved_ports: [], taken_ports: [] };
		deploymentRuns = [];
		selectedDeploymentRun = null;
		pendingDeploymentRunId = null;
		outputRequest++;
		liveLogsPaused = false;
		managedVolumes = [];
		volumes = [];
		runtimeEnvironmentContent = '';
		buildEnvironmentContent = '';
		runtimeVariableNames = [];
		composeContent = '';
		composePortMappings = [];
		composeServiceStatuses = [];
		composeServices = [];
		composeProxyRoutes = [];
		domainMarkers = null;
		deferredTabs.reset();
		try {
			const organization = resolveSelectedOrganization(await listOrganizations());
			if (gen !== generation) return;
			if (!organization) {
				error = 'Choose an organization before viewing an application.';
				return;
			}
			organizationId = organization.id;
			setSelectedOrganizationId(organization.id);
			if (gen !== generation) return;
			const [detail, projectList] = await Promise.all([
				getProject(organizationId, pId),
				listProjects(organizationId),
			]);
			if (gen !== generation) return;
			projectDetail = detail;
			projects = projectList;
			const resolvedEnvironment = resolveEnvironment(detail, ref);
			if (!resolvedEnvironment) {
				error = 'Environment not found.';
				return;
			}
			environment = resolvedEnvironment;
			if (gen !== generation) return;

			const [
				app,
				nextDeployment,
				nextSource,
				nextContainerStatus,
				nextDeployHook,
				nextHealthCheck,
				providers,
			] = await Promise.all([
				getApplication(organizationId, pId, resolvedEnvironment.id, appId),
				getDeployment(organizationId, pId, resolvedEnvironment.id, appId),
				getApplicationSource(organizationId, pId, resolvedEnvironment.id, appId),
				getContainerStatus(organizationId, pId, resolvedEnvironment.id, appId),
				getDeployHook(organizationId, pId, resolvedEnvironment.id, appId).catch(() => null),
				getHealthCheck(organizationId, pId, resolvedEnvironment.id, appId).catch(() => null),
				listGitProviders(organizationId),
			]);
			if (gen !== generation) return;
			application = app;
			pinServers = app.server_group
				? await getServerGroup(organizationId, app.server_group.id)
						.then((group) => group.member_servers)
						.catch(() => [])
				: [];
			if (
				[
					'postgres',
					'mariadb',
					'dragonflydb',
					'keydb',
					'sqlserver',
					'mongodb',
					'clickhouse',
				].includes(app.template_kind ?? '') &&
				(activeTab === 'domains' || activeTab === 'analytics')
			) {
				activeTab = defaultTab;
				const url = new URL(page.url.href);
				url.searchParams.delete('tab');
				goto(url, { shallow: true, replace: true, state: page.state });
			}
			deployment = nextDeployment;
			domains = nextDeployment.domains;
			source = nextSource;
			containerStatus = nextContainerStatus;
			deployHook = nextDeployHook;
			healthCheck = nextHealthCheck;
			gitProviders = providers;
			if (nextSource.deploy_type === 'compose') {
				const [contentResult, statusResult, runtimeNamesResult] = await Promise.allSettled([
					composeContentGet(organizationId, pId, resolvedEnvironment.id, appId),
					composeStatusApi(organizationId, pId, resolvedEnvironment.id, appId),
					getEnvironmentVariables(organizationId, pId, resolvedEnvironment.id, appId, 'runtime'),
				]);
				if (gen !== generation) return;
				if (contentResult.status === 'fulfilled') {
					const data = contentResult.value;
					composeContent = data.content;
					composePortMappings = data.port_mappings;
					composeServices = data.catalog?.services ?? [];
				}
				if (statusResult.status === 'fulfilled') {
					composeServiceStatuses = statusResult.value;
				}
				if (runtimeNamesResult.status === 'fulfilled') {
					runtimeVariableNames = runtimeNamesResult.value.map((variable) => variable.name);
				}
			}
			if (
				nextSource.deploy_type === 'git' &&
				nextSource.build_method === 'compose' &&
				nextSource.compose_public_service
			) {
				composeServices = [
					{ name: nextSource.compose_public_service, suggested_internal_ports: [] },
				];
			}
			setPageBreadcrumbs([
				{ label: t('projects.common.projects'), href: '/projects', icon: FolderKanbanIcon },
				{
					label: detail.project.name,
					href: `/projects/${encodeURIComponent(pId)}`,
					iconSnippet: projectCrumbIcon,
					switcher: {
						items: projectList.map((item) => ({
							value: item.id,
							label: item.name,
							description: item.description || undefined,
							icon: item.id,
						})),
						selectedValue: pId,
						onSelect: switchProject,
						itemIcon: projectItemIcon,
						label: t('projects.common.select_project'),
						searchPlaceholder: t('projects.common.search_projects'),
						emptyText: t('projects.common.no_project_found'),
					},
				},
				{
					label: resolvedEnvironment.name,
					href: `/projects/${encodeURIComponent(pId)}/environments/${encodeURIComponent(resolvedEnvironment.name)}`,
					icon: LayersIcon,
					switcher: {
						items: detail.environments.map((item) => ({
							value: item.id,
							label: item.name,
							description: item.description || (item.is_production ? 'prod' : undefined),
						})),
						selectedValue: resolvedEnvironment.id,
						onSelect: switchEnvironment,
						label: t('projects.common.select_environment'),
						searchPlaceholder: t('projects.common.search_environments'),
						emptyText: t('projects.common.no_environment_found'),
					},
				},
				{
					label: app.name,
					iconSnippet: appCrumbIcon,
					switcher: {
						items: resolvedEnvironment.applications.map((item) => ({
							value: item.id,
							label: item.name,
							description: item.template_kind ?? undefined,
							icon: item.id,
						})),
						selectedValue: appId,
						onSelect: switchApplication,
						itemIcon: appItemIcon,
						label: t('projects.application.select_application'),
						searchPlaceholder: t('projects.application.search_applications'),
						emptyText: t('projects.application.no_application_found'),
					},
				},
			]);
			// A deploy started elsewhere (or before a reload) is still running, so
			// reconnect to its persisted history and live queue events.
			if (nextDeployment.status === 'deploying')
				void resumeLiveDeployment().catch(() => {
					if (gen === generation) deploymentStreamState = 'error';
				});
		} catch (caught) {
			if (gen !== generation) return;
			error = caught instanceof Error ? caught.message : 'Failed to load application';
		} finally {
			if (gen === generation) {
				loading = false;
				if (error) setProjectsOnlyCrumb();
				if (activeTab === 'domains') void enterDomainsTab();
				else void loadDeferredTab(activeTab);
				if (activeTab === 'advanced') void refreshTab(activeTab);
			}
		}
	}

	$effect(() => {
		const pId = projectId;
		const ref = environmentReference;
		const appId = applicationId;
		if (!pId || !ref || !appId) return;
		stopDeploymentEvents();
		loadApplication(pId, ref, appId);
	});

	onDestroy(() => {
		++generation;
		stopDeploymentEvents();
		clearScopeHero();
		clearShellTabs();
	});

	// The shell draws the info card and the tab capsule; this page only says what goes in them.
	$effect(() => {
		if (!application || !environment || !projectDetail) return;
		const current = application;
		const compose = source?.deploy_type === 'compose';
		const total = compose ? composeServiceStatuses.length : currentContainer ? 1 : 0;
		const running = compose
			? composeServiceStatuses.filter((service) => isRunning(service.status)).length
			: hasRunningContainer
				? 1
				: 0;
		const primary = domains.find((domain) => domain.is_primary) ?? domains[0];
		const sourceMeta: Record<string, { icon: typeof BoxIcon; label: string }> = {
			static: { icon: BoxIcon, label: t('projects.application_general.static_files') },
			git: { icon: GitBranchIcon, label: t('projects.application_general.git_repository') },
			compose: { icon: FileCode2Icon, label: t('projects.application_general.compose') },
			image: { icon: ContainerIcon, label: t('projects.application_general.registry_image') },
		};
		const sourceStat = source ? sourceMeta[source.deploy_type] : undefined;
		setScopeHero({
			title: current.name,
			avatar: heroAvatar,
			status: heroStatus,
			meta: heroMeta,
			actions: heroActions,
			stats: [
				{ label: t('projects.application.containers'), value: `${running}/${total}` },
				{
					label: t('projects.application.domains'),
					value: primary
						? domains.length > 1
							? `${primary.host} +${domains.length - 1}`
							: primary.host
						: '-',
					href: primary?.url,
					external: Boolean(primary),
				},
				{
					label: t('projects.application_form.server'),
					value: current.server?.name ?? current.server_group?.name ?? '-',
					href: current.server
						? `/organizations/${encodeURIComponent(organizationId)}/servers/${encodeURIComponent(current.server.id)}`
						: undefined,
					external: Boolean(current.server),
					icon: current.server ? OsIcon : undefined,
					iconProps: current.server
						? { os: current.server.os, distribution: current.server.distribution }
						: undefined,
				},
				{
					label: t('projects.application_form.source'),
					value: sourceStat?.label ?? source?.deploy_type ?? '-',
					icon: sourceStat?.icon,
				},
			],
		});
	});

	$effect(() => {
		if (!deployment) return;
		setShellTabs(
			tabItems.map((item) => ({ ...item, icon: APPLICATION_TAB_ICONS[item.value] })),
			inContainers ? 'containers' : activeTab,
			selectTab,
			page.url.pathname,
			prefetchTab,
		);
	});

	// The assistant writes compose files / env vars / source updates and then
	// fires this event from the panel. Any other page already on this
	// application would otherwise keep showing the old buffer; invalidate the
	// route's load so the editor reloads without an F5.
	onMount(() => {
		const handler = (event: Event) => {
			const detail = (event as CustomEvent<{ applicationId?: string }>).detail;
			if (detail?.applicationId !== applicationId) return;
			void refreshAll();
		};
		window.addEventListener('application-updated', handler);
		return () => window.removeEventListener('application-updated', handler);
	});

	async function refreshDeployment() {
		if (!environment || !organizationId) return;
		deployment = await getDeployment(organizationId, projectId, environment.id, applicationId);
	}

	async function refreshEnvironmentVariables() {
		if (!environment || !organizationId) return;
		const [runtimeVariables, buildVariables] = await Promise.all([
			getEnvironmentVariables(organizationId, projectId, environment.id, applicationId, 'runtime'),
			getEnvironmentVariables(organizationId, projectId, environment.id, applicationId, 'build'),
		]);
		runtimeEnvironmentContent = runtimeVariables
			.map((variable) => `${variable.name}=${variable.value}`)
			.join('\n');
		runtimeVariableNames = runtimeVariables.map((variable) => variable.name);
		buildEnvironmentContent = buildVariables
			.map((variable) => `${variable.name}=${variable.value}`)
			.join('\n');
		await refreshDomainMarkers();
	}

	async function refreshGeneral() {
		if (!environment || !organizationId) return;
		const [latestApplication, latestDeployment, latestSource, latestContainerStatus] =
			await Promise.all([
				getApplication(organizationId, projectId, environment.id, applicationId),
				getDeployment(organizationId, projectId, environment.id, applicationId),
				getApplicationSource(organizationId, projectId, environment.id, applicationId),
				getContainerStatus(organizationId, projectId, environment.id, applicationId),
			]);
		application = latestApplication;
		deployment = latestDeployment;
		domains = latestDeployment.domains;
		source = latestSource;
		containerStatus = latestContainerStatus;
		await refreshDeployHook();
		if (latestSource.deploy_type === 'compose') {
			composeServiceStatuses = await composeStatusApi(
				organizationId,
				projectId,
				environment.id,
				applicationId,
			);
		}
	}

	async function refreshTab(value: string) {
		if (!environment || !organizationId || loading) return;
		refreshingTab = true;
		try {
			if (isDeferredTab(value)) await deferredTabs.refresh(value);
			else if (value === 'general') await refreshGeneral();
			else if (value === 'advanced') await refreshAdvanced();
		} catch (caught) {
			toast.error(caught instanceof Error ? caught.message : `Could not refresh ${value}`);
		} finally {
			refreshingTab = false;
		}
	}
	function mergeDeploymentRun(detail: DeploymentRunDetailDto) {
		if (selectedDeploymentRun?.id !== detail.id) {
			selectedDeploymentRun = { ...detail, logs: detail.logs.slice(-MAX_VISIBLE_DEPLOYMENT_LOGS) };
			return;
		}
		const logs = new Map(selectedDeploymentRun.logs.map((log) => [log.sequence, log]));
		for (const log of detail.logs) logs.set(log.sequence, log);
		selectedDeploymentRun = {
			...detail,
			logs: [...logs.values()]
				.sort((left, right) => left.sequence - right.sequence)
				.slice(-MAX_VISIBLE_DEPLOYMENT_LOGS),
		};
	}

	function setRunLink(id: string | null) {
		if (activeTab !== 'deployment' || page.url.searchParams.get('run') === id) return;
		const url = new URL(page.url.href);
		if (id) url.searchParams.set('run', id);
		else url.searchParams.delete('run');
		goto(url, { shallow: true, replace: true, state: page.state });
	}

	async function loadDeploymentRun(runId: string) {
		if (!environment) return;
		const request = ++outputRequest;
		pendingDeploymentRunId = runId;
		try {
			const detail = await getDeploymentRun(
				organizationId,
				projectId,
				environment.id,
				applicationId,
				runId,
			);
			if (request === outputRequest) {
				mergeDeploymentRun(detail);
				setRunLink(runId);
			}
		} finally {
			if (request === outputRequest) pendingDeploymentRunId = null;
		}
	}

	async function selectDeploymentRun(runId: string) {
		const collapse = (pendingDeploymentRunId ?? selectedDeploymentRun?.id) === runId;
		liveLogsPaused = false;
		if (collapse) {
			setRunLink(null);
			outputRequest++;
			pendingDeploymentRunId = null;
			selectedDeploymentRun = null;
			return;
		}
		try {
			await loadDeploymentRun(runId);
		} catch (caught) {
			toast.error(
				caught instanceof Error ? caught.message : t('organizations.queue.output_load_failed'),
			);
		}
	}

	// "Hard" re-enable: drop whatever state accumulated while paused and pull a
	// clean copy from the server before resuming, instead of just flipping the
	// flag back on and letting live events trickle into stale state.
	async function toggleLiveLogs() {
		if (!liveLogsPaused) {
			liveLogsPaused = true;
			return;
		}
		const runId = selectedDeploymentRun?.id;
		if (runId) {
			selectedDeploymentRun = null;
			await loadDeploymentRun(runId);
		}
		liveLogsPaused = false;
	}

	async function deleteDeploymentRunHandler(runId: string) {
		if (!environment) return;
		await deleteDeploymentRun(organizationId, projectId, environment.id, applicationId, runId);
		deploymentRuns = await listDeploymentRuns(
			organizationId,
			projectId,
			environment.id,
			applicationId,
		);
		if (selectedDeploymentRun?.id === runId) {
			selectedDeploymentRun = null;
			if (deploymentRuns[0]) await loadDeploymentRun(deploymentRuns[0].id);
			else setRunLink(null);
		}
	}

	async function deleteAllDeploymentRunsHandler() {
		if (!environment) return;
		await deleteDeploymentRuns(organizationId, projectId, environment.id, applicationId);
		deploymentRuns = await listDeploymentRuns(
			organizationId,
			projectId,
			environment.id,
			applicationId,
		);
		selectedDeploymentRun = null;
		if (deploymentRuns[0]) await loadDeploymentRun(deploymentRuns[0].id);
		else setRunLink(null);
	}

	function stopDeploymentEvents() {
		deploymentEvents?.close();
		deploymentEvents = null;
		deploymentStreamState = 'idle';
		activeDeploymentJobId = null;
		activeDeploymentStatus = null;
		activeDeploymentRunId = null;
	}

	function appendDeploymentLog(log: DeploymentRunLogDto) {
		if (!selectedDeploymentRun) return;
		selectedDeploymentRun.logs = [...selectedDeploymentRun.logs, log].slice(
			-MAX_VISIBLE_DEPLOYMENT_LOGS,
		);
		if (log.server_id) scheduleReplicaRefresh(selectedDeploymentRun.id);
	}

	// Per-server status inside a group run only changes server-side; re-read the
	// run at most every few seconds while its replicas are still writing output.
	let replicaRefreshTimer: ReturnType<typeof setTimeout> | null = null;
	function scheduleReplicaRefresh(runId: string) {
		if (replicaRefreshTimer) return;
		replicaRefreshTimer = setTimeout(() => {
			replicaRefreshTimer = null;
			if (!pendingDeploymentRunId && selectedDeploymentRun?.id === runId)
				void loadDeploymentRun(runId).catch(() => {});
		}, 3000);
	}

	async function retryReplica(serverId: string) {
		if (!environment) return;
		try {
			const job = await retryReplicaDeploy(
				organizationId,
				projectId,
				environment.id,
				applicationId,
				serverId,
			);
			await refreshDeploymentRuns(job.run_id);
			startDeploymentEvents(job);
			toast.success(t('projects.deployment_replicas.retry_queued'));
		} catch (caught) {
			toast.error(
				caught instanceof Error ? caught.message : t('projects.deployment_replicas.retry_failed'),
			);
		}
	}

	// The worker can claim a job before the stream connects, so the `status`
	// events that moved it past `queued` may never arrive; read it back instead.
	async function syncDeploymentJobStatus(jobId: string) {
		const current = await getDeploymentQueueJob(jobId);
		if (
			activeDeploymentJobId !== jobId ||
			!ACTIVE_JOB_STATUSES.includes(activeDeploymentStatus ?? '')
		)
			return;
		if (!ACTIVE_JOB_STATUSES.includes(current.status)) {
			stopDeploymentEvents();
			await Promise.all([refreshDeploymentRuns(), refreshDeployment(), refreshRuntimeStatus()]);
			return;
		}
		const run = deploymentRuns.find((run) => run.id === current.run_id);
		if (run && current.started_at != null) {
			run.execution_started_at = current.started_at;
			run.queue_ms = Math.max(0, current.started_at - current.queued_at);
		}
		// Only move forward: a live event may have landed while this request ran.
		const rank = (status: string | null) => ACTIVE_JOB_STATUSES.indexOf(status ?? '');
		if (rank(current.status) > rank(activeDeploymentStatus))
			activeDeploymentStatus = current.status;
	}

	function startDeploymentEvents(job: DeploymentJobDto) {
		stopDeploymentEvents();
		activeDeploymentJobId = job.id;
		activeDeploymentStatus = job.status;
		activeDeploymentRunId = job.run_id;
		const events = streamDeploymentQueueEvents();
		deploymentEvents = events;
		const syncOutput = () => {
			if (!liveLogsPaused && !pendingDeploymentRunId && selectedDeploymentRun?.id === job.run_id)
				void loadDeploymentRun(job.run_id).catch(() =>
					toast.error(t('organizations.queue.output_load_failed')),
				);
		};
		events.onopen = () => {
			deploymentStreamRetryCount = 0;
			deploymentStreamState = 'live';
			syncOutput();
			void syncDeploymentJobStatus(job.id).catch(() => {});
		};
		events.onerror = () => {
			deploymentStreamRetryCount += 1;
			// The browser retries EventSource connections on its own; after a few
			// failures in a row that's clearly not working, so stop relying on it
			// silently and give the user something to act on.
			if (events.readyState === EventSource.CLOSED || deploymentStreamRetryCount >= 3) {
				events.close();
				deploymentEvents = null;
				deploymentStreamState = 'error';
			} else {
				deploymentStreamState = 'reconnecting';
			}
		};
		const handleQueueEvent = (message: Event) => {
			const event = JSON.parse((message as MessageEvent).data) as DeploymentQueueEvent;
			const action = queueEventAction(event, {
				activeJobId: activeDeploymentJobId,
				livePaused: liveLogsPaused,
				run: selectedDeploymentRun,
				now: Date.now(),
			});
			if (action.type === 'append') appendDeploymentLog(action.log);
			else if (action.type === 'status') {
				activeDeploymentStatus = action.status;
				if (action.status === 'building' || action.status === 'deploying') {
					if (selectedDeploymentRun?.id === job.run_id && !liveLogsPaused) syncOutput();
					else void syncDeploymentJobStatus(job.id).catch(() => {});
				}
			} else if (action.type === 'steps') {
				if (selectedDeploymentRun?.id === job.run_id) selectedDeploymentRun.steps = action.steps;
			} else if (action.type === 'resync') {
				syncOutput();
				void syncDeploymentJobStatus(job.id).catch(() => {});
			} else if (action.type === 'terminal') {
				activeDeploymentStatus = action.status;
				void (async () => {
					await Promise.all([
						refreshDeploymentRuns(),
						refreshDeployment(),
						refreshRuntimeStatus(),
						deferredTabs.refresh('volumes'),
					]);
					if (deploymentEvents !== events) return;
					if (action.status === 'failed') showDeploymentFailure();
					else if (action.status === 'canceled') toast.error('Deployment canceled');
					else if (deployment?.status === 'running') toast.success('Application deployed');
				})()
					.catch(() => toast.error(t('organizations.queue.load_failed')))
					.finally(() => {
						if (deploymentEvents === events) stopDeploymentEvents();
					});
			}
		};
		for (const kind of ['log', 'status', 'terminal', 'resync', 'steps']) {
			events.addEventListener(kind, handleQueueEvent);
		}
	}

	async function resumeLiveDeployment() {
		const gen = generation;
		const job = (await listDeploymentQueue(organizationId)).find(
			(item) => item.application_id === applicationId && ACTIVE_JOB_STATUSES.includes(item.status),
		);
		if (!job || gen !== generation) return;
		startDeploymentEvents(job);
	}

	// Called from the "Reconnect" button once the stream gives up on its own.
	async function retryDeploymentStream() {
		deploymentStreamRetryCount = 0;
		try {
			await resumeLiveDeployment();
			if (!deploymentEvents) {
				stopDeploymentEvents();
				await Promise.all([refreshDeploymentRuns(), refreshDeployment(), refreshRuntimeStatus()]);
			}
		} catch (caught) {
			toast.error(
				caught instanceof Error ? caught.message : 'Could not reconnect to deployment output',
			);
		}
	}

	async function upload(file: File) {
		if (!environment) return;
		busy = true;
		try {
			deployment = await uploadApplicationArtifact(
				organizationId,
				projectId,
				environment.id,
				applicationId,
				file,
			);
			toast.success('Artifact saved and ready to deploy');
		} catch (caught) {
			toast.error(caught instanceof Error ? caught.message : 'Artifact upload failed');
		} finally {
			busy = false;
		}
	}

	async function uploadSourceArchive(file: File) {
		if (!environment) return;
		busy = true;
		try {
			source = await uploadApplicationSourceArchive(
				organizationId,
				projectId,
				environment.id,
				applicationId,
				file,
			);
			toast.success('Source ZIP saved and ready to deploy');
		} catch (caught) {
			toast.error(caught instanceof Error ? caught.message : 'Source upload failed');
		} finally {
			busy = false;
		}
	}

	async function removeArtifact() {
		if (!environment) return;
		busy = true;
		try {
			deployment = await deleteApplicationArtifact(
				organizationId,
				projectId,
				environment.id,
				applicationId,
			);
			toast.success('Artifact removed');
		} catch (caught) {
			toast.error(caught instanceof Error ? caught.message : 'Artifact removal failed');
		} finally {
			busy = false;
		}
	}

	async function refreshDomains() {
		if (!environment) return;
		domains = await listDomains(organizationId, projectId, environment.id, applicationId);
		deployment = await getDeployment(organizationId, projectId, environment.id, applicationId);
		portConstraints = await getPortConstraints(
			organizationId,
			projectId,
			environment.id,
			applicationId,
		);
		await refreshDomainMarkers();
	}

	/** `{{url}}` env markers only exist in Compose apps; the panel is optional, so failures stay quiet. */
	async function refreshDomainMarkers() {
		if (!environment || source?.deploy_type !== 'compose') {
			domainMarkers = null;
			return;
		}
		domainMarkers = await getDomainMarkers(
			organizationId,
			projectId,
			environment.id,
			applicationId,
		).catch(() => null);
	}

	async function refreshAdvanced() {
		if (!environment) return;
		const [latestSource, latestBasicAuth] = await Promise.all([
			getApplicationSource(organizationId, projectId, environment.id, applicationId),
			getBasicAuth(organizationId, projectId, environment.id, applicationId),
		]);
		source = latestSource;
		basicAuth = latestBasicAuth;
	}

	async function saveBasicAuth(input: Parameters<typeof updateBasicAuth>[4]) {
		if (!environment) {
			throw new Error('No environment');
		}
		basicAuth = await updateBasicAuth(
			organizationId,
			projectId,
			environment.id,
			applicationId,
			input,
		);
		return basicAuth;
	}

	async function addBasicAuthUserHandler(input: { username: string; password: string }) {
		if (!environment) throw new Error('No environment');
		busy = true;
		try {
			const user = await addBasicAuthUser(
				organizationId,
				projectId,
				environment.id,
				applicationId,
				input,
			);
			basicAuth = await getBasicAuth(organizationId, projectId, environment.id, applicationId);
			toast.success(`Added user ${user.username}`);
			return user;
		} catch (caught) {
			toast.error(caught instanceof Error ? caught.message : 'Could not add user');
			throw caught;
		} finally {
			busy = false;
		}
	}

	async function deleteBasicAuthUserHandler(userId: string) {
		if (!environment) throw new Error('No environment');
		busy = true;
		try {
			await deleteBasicAuthUser(organizationId, projectId, environment.id, applicationId, userId);
			basicAuth = await getBasicAuth(organizationId, projectId, environment.id, applicationId);
			toast.success('User removed');
		} catch (caught) {
			toast.error(caught instanceof Error ? caught.message : 'Could not remove user');
			throw caught;
		} finally {
			busy = false;
		}
	}

	// A domain write that changes a published port marks the deployment stale.
	// Catch the false -> true transition so the user is asked to redeploy instead
	// of having to notice the banner.
	async function refreshAndPromptIfStale(port: number | null) {
		const wasStale = deployment?.config_stale ?? false;
		await refreshDomains();
		if (!wasStale && deployment?.config_stale) {
			redeployPort = port;
			redeployOpen = true;
		}
	}

	// The dialogs close only on a resolved promise, so these rethrow after
	// toasting — otherwise a rejected save would close the dialog and lose input.
	async function addDomain(input: DomainInput) {
		if (!environment) return;
		busy = true;
		try {
			const saved = await createDomain(
				organizationId,
				projectId,
				environment.id,
				applicationId,
				input,
			);
			await refreshAndPromptIfStale(input.port);
			toast.success('Domain added');
			invalidateOnboarding();
			return saved;
		} catch (caught) {
			toast.error(caught instanceof Error ? caught.message : 'Could not add domain');
			throw caught;
		} finally {
			busy = false;
		}
	}

	async function validateDns(domainId: string) {
		if (!environment) throw new Error('Environment is unavailable');
		return validateDomainDns(organizationId, projectId, environment.id, applicationId, domainId);
	}

	async function validateHostDnsFor(host: string, serverId: string | null) {
		if (!environment) throw new Error('Environment is unavailable');
		return validateHostDns(
			organizationId,
			projectId,
			environment.id,
			applicationId,
			host,
			serverId,
		);
	}

	async function editDomain(domainId: string, input: DomainInput) {
		if (!environment) return;
		busy = true;
		try {
			const saved = await updateDomain(
				organizationId,
				projectId,
				environment.id,
				applicationId,
				domainId,
				input,
			);
			await refreshAndPromptIfStale(input.port);
			toast.success('Domain saved');
			return saved;
		} catch (caught) {
			toast.error(caught instanceof Error ? caught.message : 'Could not save domain');
			throw caught;
		} finally {
			busy = false;
		}
	}

	async function removeDomain(domainId: string) {
		if (!environment) return;
		busy = true;
		try {
			await deleteDomain(organizationId, projectId, environment.id, applicationId, domainId);
			await refreshAndPromptIfStale(null);
			toast.success('Domain deleted');
		} catch (caught) {
			toast.error(caught instanceof Error ? caught.message : 'Could not delete domain');
			throw caught;
		} finally {
			busy = false;
		}
	}
	async function suggestRandomSslipHost() {
		if (!environment) throw new Error('Application is not ready');
		return randomSslipHost(organizationId, projectId, environment.id, applicationId);
	}
	async function saveComposeDomainRoute(domainId: string, service: string, containerPort: number) {
		if (!environment) return;
		const saved = await saveComposeProxyRoute(
			organizationId,
			projectId,
			environment.id,
			applicationId,
			{
				domain_id: domainId,
				service,
				container_port: containerPort,
			},
		);
		composeProxyRoutes = [
			...composeProxyRoutes.filter((route) => route.domain_id !== domainId),
			saved,
		];
		await refreshDomainMarkers();
		toast.success('Caddy target saved');
	}

	async function makeDomain() {
		if (!environment) return;
		busy = true;
		try {
			await generateDomain(organizationId, projectId, environment.id, applicationId);
			await refreshDomains();
			toast.success('Domain generated');
		} catch (caught) {
			toast.error(caught instanceof Error ? caught.message : 'Could not generate domain');
		} finally {
			busy = false;
		}
	}

	async function saveEnvironment(scope: 'runtime' | 'build', content: string) {
		if (!environment) {
			const error = new Error('Environment is unavailable');
			toast.error(error.message);
			throw error;
		}
		busy = true;
		try {
			const variables = await saveEnvironmentVariables(
				organizationId,
				projectId,
				environment.id,
				applicationId,
				content,
				scope,
			);
			const saved = variables.map((variable) => `${variable.name}=${variable.value}`).join('\n');
			if (scope === 'runtime') {
				runtimeEnvironmentContent = saved;
				runtimeVariableNames = variables.map((variable) => variable.name);
				await refreshDomainMarkers();
			} else buildEnvironmentContent = saved;
			toast.success('Environment saved');
			return saved;
		} catch (caught) {
			toast.error(caught instanceof Error ? caught.message : 'Could not save environment');
			throw caught;
		} finally {
			busy = false;
		}
	}

	/**
	 * Appends variables the Compose file references but the runtime scope lacks.
	 *
	 * The API replaces the whole scope on save and deletes anything missing from
	 * the payload, so the current (masked) document has to go along for the ride.
	 * Masked values are left untouched server-side, so re-sending them is safe.
	 */
	async function handleCreateRuntimeVariables(created: { name: string; value: string }[]) {
		if (!created.length) return;
		if (!runtimeEnvironmentContent) await refreshEnvironmentVariables();
		const additions = created.map((variable) => `${variable.name}=${variable.value}`);
		const merged = [runtimeEnvironmentContent, ...additions].filter(Boolean).join('\n');
		await saveEnvironment('runtime', merged);
	}

	async function revealEnvironment(scope: 'runtime' | 'build') {
		if (!environment) {
			const error = new Error('Environment is unavailable');
			toast.error(error.message);
			throw error;
		}
		try {
			const variables = await getEnvironmentVariables(
				organizationId,
				projectId,
				environment.id,
				applicationId,
				scope,
				true,
			);
			return variables.map((variable) => `${variable.name}=${variable.value}`).join('\n');
		} catch (caught) {
			toast.error(caught instanceof Error ? caught.message : 'Could not reveal environment');
			throw caught;
		}
	}

	async function deploy(cleanBuild?: boolean) {
		if (!environment) return;
		busy = true;
		try {
			const result = await deployApplication(
				organizationId,
				projectId,
				environment.id,
				applicationId,
				cleanBuild,
			);
			if ('run_id' in result) {
				await refreshDeployment();
				domains = deployment?.domains ?? domains;
				selectTab('deployment');
				await refreshDeploymentRuns(result.run_id);
				startDeploymentEvents(result);
				toast.success('Deployment queued — streaming build output');
			} else {
				deployment = result;
				domains = deployment.domains;
				await refreshRuntimeStatus();
				await deferredTabs.refresh('volumes');
				toast.success('Application deployed');
			}
		} catch (caught) {
			showDeploymentFailure();
			try {
				await refreshDeployment();
			} catch {
				/* the toast above already reported the failure */
			}
		} finally {
			busy = false;
		}
	}

	async function rollbackRun(runId: string) {
		if (!environment) return;
		busy = true;
		try {
			const job = await rollbackDeploymentRun(
				organizationId,
				projectId,
				environment.id,
				applicationId,
				runId,
			);
			await refreshDeployment();
			domains = deployment?.domains ?? domains;
			await refreshDeploymentRuns(job.run_id);
			startDeploymentEvents(job);
			toast.success('Rollback queued — streaming deploy output');
		} catch (caught) {
			showDeploymentFailure();
			try {
				await refreshDeployment();
			} catch {
				/* the toast above already reported the failure */
			}
		} finally {
			busy = false;
		}
	}

	async function refreshDeploymentRuns(selectedRunId?: string) {
		if (!environment) return;
		// A refresh (Refresh button, tab switch, live-stream events) must never
		// steal the run the user is currently looking at. Only the very first
		// load (nothing fetched yet, nothing selected) gets the convenience of
		// auto-opening the newest run; every later refresh keeps whatever is
		// already selected - or stays collapsed if the user collapsed it.
		const firstLoad = deploymentRuns.length === 0;
		const gen = generation;
		const next = await listDeploymentRuns(organizationId, projectId, environment.id, applicationId);
		if (gen !== generation) return;
		deploymentRuns = next;
		if (pendingDeploymentRunId && !selectedRunId) return;
		const linked = firstLoad ? page.url.searchParams.get('run') : null;
		const runId =
			selectedRunId ?? selectedDeploymentRun?.id ?? linked ?? (firstLoad ? next[0]?.id : undefined);
		if (runId && next.some((run) => run.id === runId)) await loadDeploymentRun(runId);
		else if (runId) {
			selectedDeploymentRun = null;
			setRunLink(null);
			toast.error(t('organizations.queue.run_missing'));
		}
	}

	async function saveSource(input: SourceConfigDto) {
		if (!environment) return;
		busy = true;
		try {
			const cleanBuildChanged = input.clean_build !== source?.clean_build;
			source = await saveApplicationSource(
				organizationId,
				projectId,
				environment.id,
				applicationId,
				input,
			);
			if (cleanBuildChanged && source.deploy_type === 'git' && source.build_method === 'railpack') {
				source = await setCleanBuild(
					organizationId,
					projectId,
					environment.id,
					applicationId,
					input.clean_build,
				);
			}
			await refreshDeployment();
			toast.success('Source saved');
		} catch (caught) {
			toast.error(caught instanceof Error ? caught.message : 'Could not save source');
			throw caught;
		} finally {
			busy = false;
		}
	}

	async function saveRuntimeLimits(limits: {
		runtime_cpu_cores: number | null;
		runtime_memory_mib: number | null;
	}) {
		if (!environment) return;
		busy = true;
		try {
			source = await setRuntimeLimits(
				organizationId,
				projectId,
				environment.id,
				applicationId,
				limits,
			);
			await refreshDeployment();
			toast.success(t('projects.application_advanced.runtime_saved'));
		} catch (caught) {
			toast.error(
				caught instanceof Error
					? caught.message
					: t('projects.application_advanced.runtime_save_failed'),
			);
			throw caught;
		} finally {
			busy = false;
		}
	}

	async function saveHealthCheck(input: UpdateHealthCheckInput) {
		if (!environment) return;
		busy = true;
		try {
			healthCheck = await updateHealthCheck(
				organizationId,
				projectId,
				environment.id,
				applicationId,
				input,
			);
			toast.success(t('projects.health_check.saved'));
		} catch (caught) {
			toast.error(
				caught instanceof Error ? caught.message : t('projects.health_check.save_failed'),
			);
			throw caught;
		} finally {
			busy = false;
		}
	}

	async function handleSetCleanBuild(value: boolean) {
		if (!environment) return;
		busy = true;
		try {
			const saved = await setCleanBuild(
				organizationId,
				projectId,
				environment.id,
				applicationId,
				value,
			);
			// Replacing the entire source also resets unsaved edits in the form.
			if (source) source.clean_build = saved.clean_build;
		} catch (caught) {
			toast.error(caught instanceof Error ? caught.message : 'Could not update clean build');
			throw caught;
		} finally {
			busy = false;
		}
	}

	async function refreshDeployHook() {
		if (!environment) return;
		try {
			deployHook = await getDeployHook(organizationId, projectId, environment.id, applicationId);
		} catch {
			deployHook = null;
		}
	}

	async function rotateHook() {
		if (!environment) return;
		busy = true;
		try {
			const rotated = deployHook?.configured;
			deployHook = await rotateDeployHook(organizationId, projectId, environment.id, applicationId);
			if (rotated) toast.success('Deploy URL rotated — the old one no longer works');
		} catch (caught) {
			toast.error(caught instanceof Error ? caught.message : 'Could not rotate the deploy URL');
		} finally {
			busy = false;
		}
	}

	async function loadRepositories(providerId: string): Promise<GitRepositoryDto[]> {
		try {
			return await listGitRepositories(organizationId, providerId);
		} catch (caught) {
			toast.error(caught instanceof Error ? caught.message : 'Could not load repositories');
			return [];
		}
	}

	async function loadBranches(providerId: string, repoUrl: string): Promise<string[]> {
		try {
			return await listGitBranches(organizationId, providerId, repoUrl);
		} catch (caught) {
			toast.error(caught instanceof Error ? caught.message : 'Could not load branches');
			return [];
		}
	}

	async function loadPublicBranches(repoUrl: string): Promise<string[]> {
		try {
			return await listPublicGitBranches(organizationId, repoUrl);
		} catch (caught) {
			toast.error(caught instanceof Error ? caught.message : 'Could not load branches');
			return [];
		}
	}

	async function stop() {
		if (!environment) return;
		busy = true;
		try {
			deployment = await stopApplication(organizationId, projectId, environment.id, applicationId);
			await refreshRuntimeStatus();
			toast.success('Application stopped');
		} catch (caught) {
			toast.error(caught instanceof Error ? caught.message : 'Could not stop application');
		} finally {
			busy = false;
		}
	}

	async function start() {
		if (!environment) return;
		busy = true;
		try {
			deployment = await startApplication(organizationId, projectId, environment.id, applicationId);
			await refreshRuntimeStatus();
			toast.success('Application started');
		} catch (caught) {
			toast.error(caught instanceof Error ? caught.message : 'Could not start application');
		} finally {
			busy = false;
		}
	}

	async function restart() {
		if (!environment) return;
		busy = true;
		try {
			await stopApplication(organizationId, projectId, environment.id, applicationId);
			deployment = await startApplication(organizationId, projectId, environment.id, applicationId);
			await refreshRuntimeStatus();
			toast.success('Application restarted');
		} catch (caught) {
			toast.error(caught instanceof Error ? caught.message : 'Could not restart application');
		} finally {
			busy = false;
		}
	}

	async function removeRuntime() {
		if (!environment) return;
		busy = true;
		try {
			deployment = await removeApplicationRuntime(
				organizationId,
				projectId,
				environment.id,
				applicationId,
			);
			await refreshRuntimeStatus();
			toast.success('Application runtime deleted');
		} catch (caught) {
			toast.error(
				caught instanceof Error ? caught.message : 'Could not delete application runtime',
			);
		} finally {
			busy = false;
		}
	}

	async function handleComposeSave(content: string, portMappings: PortMapping[]) {
		if (!environment) throw new Error('Application is not ready');
		busy = true;
		try {
			const saved = await composeContentPut(
				organizationId,
				projectId,
				environment.id,
				applicationId,
				{
					content,
					port_mappings: portMappings,
				},
			);
			composeContent = saved.content;
			composePortMappings = saved.port_mappings;
			// Keep the domain tab's service dropdown in sync with services the
			// user just added/removed in the file, without a full page reload.
			composeServices = saved.catalog?.services ?? [];
			toast.success('Compose file saved');
			return saved;
		} catch (caught) {
			toast.error(caught instanceof Error ? caught.message : 'Failed to save compose file');
			throw caught;
		} finally {
			busy = false;
		}
	}

	async function handleComposeValidate(content: string): Promise<ValidationResponse> {
		if (!environment) return { valid: false, errors: [{ message: 'Not ready' }] };
		try {
			return await composeValidate(
				organizationId,
				projectId,
				environment.id,
				applicationId,
				content,
			);
		} catch (caught) {
			return {
				valid: false,
				errors: [{ message: caught instanceof Error ? caught.message : 'Validation failed' }],
			};
		}
	}

	async function handleComposeDeploy() {
		if (!environment) return;
		// Redeploys hit live containers; force the user to confirm by typing
		// the application name. First-time deploys have nothing to recreate and
		// run straight through the queue.
		if (hasRunningContainer && application) {
			redeployWithPullOpen = true;
			return;
		}
		await runComposeDeploy();
	}

	async function runComposeDeploy(confirmation?: string) {
		if (!environment) return;
		selectTab('deployment');
		busy = true;
		try {
			const job = await composeDeploy(
				organizationId,
				projectId,
				environment.id,
				applicationId,
				confirmation,
			);
			await refreshDeployment();
			await refreshDeploymentRuns(job.run_id);
			startDeploymentEvents(job);
			toast.success('Deployment queued — streaming Compose output');
		} catch (caught) {
			showDeploymentFailure();
			try {
				await refreshDeployment();
				await refreshDeploymentRuns();
			} catch {
				// Keep the deploy error visible if the history refresh also fails.
			}
		} finally {
			busy = false;
		}
	}

	async function handleComposeStop() {
		if (!environment) return;
		busy = true;
		try {
			deployment = await composeStopApi(organizationId, projectId, environment.id, applicationId);
			toast.success('Compose services stopped');
			await refreshRuntimeStatus();
		} catch (caught) {
			toast.error(caught instanceof Error ? caught.message : 'Stop failed');
		} finally {
			busy = false;
		}
	}

	async function handleComposeStart() {
		if (!environment) return;
		busy = true;
		try {
			deployment = await composeStartApi(organizationId, projectId, environment.id, applicationId);
			toast.success('Compose services started');
			await refreshRuntimeStatus();
		} catch (caught) {
			toast.error(caught instanceof Error ? caught.message : 'Start failed');
		} finally {
			busy = false;
		}
	}

	async function refreshVolumeState() {
		if (!environment) return;
		busy = true;
		try {
			deployment = await getDeployment(organizationId, projectId, environment.id, applicationId);
			managedVolumes = await listManagedVolumes(
				organizationId,
				projectId,
				environment.id,
				applicationId,
			);
			// Always ask the server, instead of gating on deployment.status here:
			// for remote/compose apps that column can lag the live container
			// state, and the API already returns [] on its own when nothing is
			// actually running (mod.rs `volumes()` checks the real state itself).
			volumes = await getApplicationVolumes(
				organizationId,
				projectId,
				environment.id,
				applicationId,
			);
		} catch (caught) {
			toast.error(caught instanceof Error ? caught.message : 'Could not refresh volumes');
		} finally {
			busy = false;
		}
	}

	async function handleCreateManagedVolume(input: CreateManagedVolumeInput) {
		if (!environment) return;
		await createManagedVolume(organizationId, projectId, environment.id, applicationId, input);
		await refreshVolumeState();
		toast.success('Volume created');
	}
	async function handleAttachManagedVolume(volumeId: string) {
		if (!environment) return;
		await attachManagedVolume(organizationId, projectId, environment.id, applicationId, volumeId);
		await refreshVolumeState();
		toast.success('Volume will attach on the next deployment');
	}
	async function handleDetachManagedVolume(volumeId: string) {
		if (!environment) return;
		await detachManagedVolume(organizationId, projectId, environment.id, applicationId, volumeId);
		await refreshVolumeState();
		toast.success('Volume detached; its files are retained');
	}
	async function handleDeleteManagedVolume(volumeId: string) {
		if (!environment) return;
		await deleteManagedVolume(organizationId, projectId, environment.id, applicationId, volumeId);
		await refreshVolumeState();
		toast.success('Volume permanently deleted');
	}

	async function handleEditApplication(input: {
		name: string;
		description: string;
		icon_url?: string | null;
	}) {
		if (!environment) return;
		await updateApplication(organizationId, projectId, environment.id, applicationId, input);
		application = {
			...application!,
			name: input.name,
			description: input.description,
			icon_url: input.icon_url === undefined ? application!.icon_url : input.icon_url,
		};
		toast.success('Application updated');
	}
	async function handleUploadApplicationIcon(file: File) {
		if (!environment) throw new Error('Environment not loaded');
		const updated = await uploadApplicationIcon(
			organizationId,
			projectId,
			environment.id,
			applicationId,
			file,
		);
		return updated.icon_url ?? '';
	}
	async function handleDeleteApplication() {
		if (!environment) return;
		await deleteApplication(organizationId, projectId, environment.id, applicationId);
		goto(
			`/projects/${encodeURIComponent(projectId)}/environments/${encodeURIComponent(environment.id)}`,
		);
	}
	function workspaceFor(source: string) {
		return applicationVolumeWorkspace(
			organizationId,
			projectId,
			environment!.id,
			applicationId,
			source,
		);
	}
	function managedWorkspaceFor(volumeId: string) {
		return managedVolumeWorkspace(
			organizationId,
			projectId,
			environment!.id,
			applicationId,
			volumeId,
		);
	}
</script>

{#snippet appCrumbIcon()}
	<span class="bg-muted grid size-4 shrink-0 place-items-center overflow-hidden rounded-[4px]">
		<ApplicationIcon
			templateKind={application?.template_kind ?? null}
			catalogIconUrl={application?.catalog_icon_url ?? null}
			iconUrl={application?.icon_url ?? null}
			applicationId={application?.id ?? ''}
			bind:failedApplicationIds={failedIconApplicationIds}
			class="size-full" />
	</span>
{/snippet}

{#snippet projectItemIcon(id: string)}
	<ProjectIcon iconUrl={projects.find((item) => item.id === id)?.icon_url} />
{/snippet}

{#snippet appItemIcon(id: string)}
	{@const item = environment?.applications.find((candidate) => candidate.id === id)}
	{#if item}
		<span class="bg-muted grid size-4 shrink-0 place-items-center overflow-hidden rounded-[4px]">
			<ApplicationIcon
				templateKind={item.template_kind}
				catalogIconUrl={item.catalog_icon_url}
				iconUrl={item.id === application?.id ? application.icon_url : item.icon_url}
				applicationId={item.id}
				bind:failedApplicationIds={failedIconApplicationIds}
				class="size-full" />
		</span>
	{/if}
{/snippet}

{#snippet projectCrumbIcon()}
	{#if isNamedIcon(projectDetail?.project.icon_url)}
		<OrganizationIcon icon={projectDetail.project.icon_url} class="size-3.5" />
	{:else if isDisplayableImageUrl(projectDetail?.project.icon_url) && !projectIconFailed}
		<img
			src={projectDetail?.project.icon_url}
			alt=""
			class="size-4 rounded-[4px] object-contain"
			onerror={() => (projectIconFailed = true)} />
	{:else}
		<FolderKanbanIcon class="text-muted-foreground size-3.5" />
	{/if}
{/snippet}

{#snippet heroAvatar()}
	{#if application}
		<span class="grid size-full place-items-center bg-muted">
			<ApplicationIcon
				templateKind={application.template_kind}
				catalogIconUrl={application.catalog_icon_url}
				iconUrl={application.icon_url}
				applicationId={application.id}
				bind:failedApplicationIds={failedIconApplicationIds}
				class="size-full" />
		</span>
	{/if}
{/snippet}

{#snippet heroStatus()}
	{#if deployment}
		<span
			class="rounded-full corner-soft px-2 py-0.5 text-xs font-medium {hasRunningContainer
				? 'bg-success/12 text-success'
				: 'bg-muted text-muted-foreground'}"
			>{hasRunningContainer
				? t('projects.environment.running')
				: t('projects.environment.stopped')}</span>
	{/if}
	{#if maintenanceEnabled}
		<!-- Visitors see the maintenance page, whatever the containers are doing. -->
		<span
			class="rounded-full corner-soft bg-amber-500/15 px-2 py-0.5 text-xs font-medium text-amber-700 dark:text-amber-400"
			title={t('projects.maintenance.on_hint')}>{t('projects.maintenance.active_badge')}</span>
	{/if}
{/snippet}

{#snippet heroMeta()}
	{#if environment}<span>{environment.name}</span>{/if}
	{#if application?.description}
		<span aria-hidden="true">·</span>
		<span class="line-clamp-1 break-words">{application.description}</span>
	{/if}
	{#if application?.server}
		<ServerMark server={application.server} />
	{:else if application?.server_group}
		<ServerGroupMark group={application.server_group} />
	{/if}
{/snippet}

{#snippet heroActions()}
	<Tooltip.Root delayDuration={200}>
		<Tooltip.Trigger>
			{#snippet child({ props })}
				<Button
					{...props}
					variant="ghost"
					size="icon-sm"
					onclick={() => (editApplicationOpen = true)}
					aria-label={t('projects.application.edit')}><PencilIcon /></Button>
			{/snippet}
		</Tooltip.Trigger>
		<Tooltip.Content class="max-w-xs">{t('projects.application.edit_hint')}</Tooltip.Content>
	</Tooltip.Root>
	<Tooltip.Root delayDuration={200}>
		<Tooltip.Trigger>
			{#snippet child({ props })}
				<Button
					{...props}
					variant="ghost"
					size="icon-sm"
					class="text-destructive hover:text-destructive"
					onclick={() => (deleteDialogOpen = true)}
					aria-label={t('projects.application.delete')}><Trash2Icon /></Button>
			{/snippet}
		</Tooltip.Trigger>
		<Tooltip.Content class="max-w-xs">{t('projects.application.delete_hint')}</Tooltip.Content>
	</Tooltip.Root>
	{#if deployment && (activeTab !== 'general' || isInfrastructureTemplate || !source) && allowed( 'app.deploy', { projectId, environmentId: environment?.id } )}
		{#if hasRunningContainer}
			<Button variant="outline" size="sm" disabled={busy} onclick={() => void stop()}>
				<SquareIcon />{t('projects.environment.stop')}
			</Button>
		{:else}
			<Button variant="outline" size="sm" disabled={busy} onclick={() => void start()}>
				<PlayIcon />{t('projects.environment.start')}
			</Button>
		{/if}
		<Button size="sm" disabled={busy} onclick={() => void deploy()}>
			<RefreshCwIcon class={busy ? 'animate-spin' : ''} />{t('projects.environment.redeploy')}
		</Button>
	{/if}
{/snippet}

<svelte:window onkeydown={handleTabShortcut} />

<div class="flex w-full min-w-0 flex-col gap-4 px-4 py-4 sm:px-6">
	{#if loading}
		<SkeletonRows rows={3} height="h-20" label={t('projects.application.loading')} />
	{:else if error}
		<div class="rounded-lg border border-destructive/30 bg-destructive/5 p-4">
			<p class="font-medium">{t('projects.application.unable_to_load')}</p>
			<p class="mt-1 text-sm text-muted-foreground">{error}</p>
		</div>
	{:else if application && environment && projectDetail}
		{#if deployment}
			{#if application.catalog_template_id}
				<CatalogUpdateBanner
					{organizationId}
					{projectId}
					environmentId={environment.id}
					{applicationId}
					onApplied={() => refreshTab(activeTab)} />
			{/if}
			{#if application.preview_number}
				<p class="rounded-lg border border-warning/30 bg-warning/10 px-4 py-3 text-sm">
					<span class="font-medium"
						>{t('projects.previews.badge', { number: application.preview_number })}</span>
					· {t('projects.previews.banner', { number: application.preview_number })}
				</p>
			{/if}
			<div class="min-w-0 max-w-full">
				{#if inContainers}
					<CapsuleTabs
						class="mb-4 max-w-full max-sm:[&_button]:h-10! max-sm:[&_button]:px-1.5!"
						label={t('projects.application.containers')}
						items={containerTabs}
						value={activeTab}
						onchange={selectTab} />
				{/if}
				{#if refreshingTab && !inContainers && !['general', 'deployment'].includes(activeTab)}
					<SkeletonRows rows={4} height="h-20" label={t('projects.application.loading')} />
				{:else if activeTab === 'general' && application.template_kind === 'postgres'}
					<PostgresResourceDetail
						{organizationId}
						{projectId}
						environmentId={environment.id}
						{applicationId}
						onDeploy={deploy}
						onStart={start}
						onStop={stop}
						onRestart={restart}
						runtimeBusy={busy}
						deploymentStatus={deployment.status}
						{composeContent}
						{composePortMappings}
						{runtimeVariableNames}
						onComposeSave={handleComposeSave}
						onComposeDeploy={handleComposeDeploy}
						onComposeValidate={handleComposeValidate}
						onComposeContentChange={(content) => (composeContent = content)}
						onCreateRuntimeVariables={handleCreateRuntimeVariables} />
				{:else if activeTab === 'general' && application.template_kind === 'mariadb'}
					<MariaDbResourceDetail
						{organizationId}
						{projectId}
						environmentId={environment.id}
						{applicationId}
						onDeploy={deploy}
						onStart={start}
						onStop={stop}
						onRestart={restart}
						runtimeBusy={busy}
						deploymentStatus={deployment.status}
						{composeContent}
						{composePortMappings}
						{runtimeVariableNames}
						onComposeSave={handleComposeSave}
						onComposeDeploy={handleComposeDeploy}
						onComposeValidate={handleComposeValidate}
						onComposeContentChange={(content) => (composeContent = content)}
						onCreateRuntimeVariables={handleCreateRuntimeVariables} />
				{:else if activeTab === 'general' && application.template_kind === 'dragonflydb'}
					<DragonflyDbResourceDetail
						{organizationId}
						{projectId}
						environmentId={environment.id}
						{applicationId}
						onDeploy={deploy}
						onStart={start}
						onStop={stop}
						onRestart={restart}
						runtimeBusy={busy}
						deploymentStatus={deployment.status}
						{composeContent}
						{composePortMappings}
						{runtimeVariableNames}
						onComposeSave={handleComposeSave}
						onComposeDeploy={handleComposeDeploy}
						onComposeValidate={handleComposeValidate}
						onComposeContentChange={(content) => (composeContent = content)}
						onCreateRuntimeVariables={handleCreateRuntimeVariables} />
				{:else if activeTab === 'general' && application.template_kind === 'keydb'}
					<KeyDbResourceDetail
						{organizationId}
						{projectId}
						environmentId={environment.id}
						{applicationId}
						onDeploy={deploy}
						onStart={start}
						onStop={stop}
						onRestart={restart}
						runtimeBusy={busy}
						deploymentStatus={deployment.status}
						{composeContent}
						{composePortMappings}
						{runtimeVariableNames}
						onComposeSave={handleComposeSave}
						onComposeDeploy={handleComposeDeploy}
						onComposeValidate={handleComposeValidate}
						onComposeContentChange={(content) => (composeContent = content)}
						onCreateRuntimeVariables={handleCreateRuntimeVariables} />
				{:else if activeTab === 'general' && application.template_kind === 'sqlserver'}
					<SqlServerResourceDetail
						{organizationId}
						{projectId}
						environmentId={environment.id}
						{applicationId}
						onDeploy={deploy}
						onStart={start}
						onStop={stop}
						onRestart={restart}
						runtimeBusy={busy}
						deploymentStatus={deployment.status}
						{composeContent}
						{composePortMappings}
						{runtimeVariableNames}
						onComposeSave={handleComposeSave}
						onComposeDeploy={handleComposeDeploy}
						onComposeValidate={handleComposeValidate}
						onComposeContentChange={(content) => (composeContent = content)}
						onCreateRuntimeVariables={handleCreateRuntimeVariables} />
				{:else if activeTab === 'general' && application.template_kind === 'mongodb'}
					<MongoDbResourceDetail
						{organizationId}
						{projectId}
						environmentId={environment.id}
						{applicationId}
						onDeploy={deploy}
						onStart={start}
						onStop={stop}
						onRestart={restart}
						runtimeBusy={busy}
						deploymentStatus={deployment.status}
						{composeContent}
						{composePortMappings}
						{runtimeVariableNames}
						onComposeSave={handleComposeSave}
						onComposeDeploy={handleComposeDeploy}
						onComposeValidate={handleComposeValidate}
						onComposeContentChange={(content) => (composeContent = content)}
						onCreateRuntimeVariables={handleCreateRuntimeVariables} />
				{:else if activeTab === 'general' && application.template_kind === 'clickhouse'}
					<ClickHouseResourceDetail
						{organizationId}
						{projectId}
						environmentId={environment.id}
						{applicationId}
						onDeploy={deploy}
						onStart={start}
						onStop={stop}
						onRestart={restart}
						runtimeBusy={busy}
						deploymentStatus={deployment.status}
						{composeContent}
						{composePortMappings}
						{runtimeVariableNames}
						onComposeSave={handleComposeSave}
						onComposeDeploy={handleComposeDeploy}
						onComposeValidate={handleComposeValidate}
						onComposeContentChange={(content) => (composeContent = content)}
						onCreateRuntimeVariables={handleCreateRuntimeVariables} />
				{:else if activeTab === 'backups' && isDatabaseBackupSupported}
					<DatabaseBackupTab
						{organizationId}
						{projectId}
						environmentId={environment.id}
						{applicationId}
						engine={application.template_kind ?? ''} />
				{:else if activeTab === 'general' && source}
					<ApplicationGeneralTab
						{deployment}
						{source}
						providers={gitProviders}
						{busy}
						onUpload={upload}
						onUploadSourceArchive={uploadSourceArchive}
						sourceArchiveDownloadUrl={environment && source?.source_upload
							? applicationSourceArchiveDownloadUrl(
									organizationId,
									projectId,
									environment.id,
									applicationId,
								)
							: null}
						onRemoveArtifact={removeArtifact}
						artifactDownloadUrl={environment && deployment.artifact
							? applicationArtifactDownloadUrl(
									organizationId,
									projectId,
									environment.id,
									applicationId,
								)
							: null}
						onDeploy={deploy}
						onStop={stop}
						onStart={start}
						onRemoveRuntime={removeRuntime}
						{containerStatus}
						onSaveSource={saveSource}
						onSetCleanBuild={handleSetCleanBuild}
						onLoadBranches={loadBranches}
						onLoadPublicBranches={loadPublicBranches}
						onLoadRepositories={loadRepositories}
						{deployHook}
						onRotateDeployHook={rotateHook}
						{composeContent}
						{composePortMappings}
						composeStatus={composeServiceStatuses}
						{runtimeVariableNames}
						onComposeSave={handleComposeSave}
						onComposeDeploy={handleComposeDeploy}
						onComposeValidate={handleComposeValidate}
						onComposeStop={handleComposeStop}
						onComposeStart={handleComposeStart}
						onComposeContentChange={(content) => (composeContent = content)}
						onCreateRuntimeVariables={handleCreateRuntimeVariables}
						{templateDocsUrl} />
					{#if environment && organizationId}
						{#if !application.preview_of && source.deploy_type === 'git'}
							<div class="mt-6">
								<ApplicationPreviewsCard
									{organizationId}
									{projectId}
									environmentId={environment.id}
									{applicationId}
									deployType={source.deploy_type}
									canWrite={allowed('app.update', {
										projectId,
										environmentId: environment.id,
									})} />
							</div>
						{/if}
					{/if}
				{:else if activeTab === 'advanced' && application.template_kind === 'postgres'}
					<PostgresResourceDetail
						{organizationId}
						{projectId}
						environmentId={environment.id}
						{applicationId}
						onDeploy={deploy}
						onStart={start}
						onStop={stop}
						onRestart={restart}
						runtimeBusy={busy}
						deploymentStatus={deployment.status}
						{composeContent}
						{composePortMappings}
						{runtimeVariableNames}
						onComposeSave={handleComposeSave}
						onComposeDeploy={handleComposeDeploy}
						onComposeValidate={handleComposeValidate}
						onComposeContentChange={(content) => (composeContent = content)}
						onCreateRuntimeVariables={handleCreateRuntimeVariables}
						mode="configuration" />
				{:else if activeTab === 'advanced' && application.template_kind === 'mariadb'}
					<MariaDbResourceDetail
						{organizationId}
						{projectId}
						environmentId={environment.id}
						{applicationId}
						onDeploy={deploy}
						onStart={start}
						onStop={stop}
						onRestart={restart}
						runtimeBusy={busy}
						deploymentStatus={deployment.status}
						{composeContent}
						{composePortMappings}
						{runtimeVariableNames}
						onComposeSave={handleComposeSave}
						onComposeDeploy={handleComposeDeploy}
						onComposeValidate={handleComposeValidate}
						onComposeContentChange={(content) => (composeContent = content)}
						onCreateRuntimeVariables={handleCreateRuntimeVariables}
						mode="configuration" />
				{:else if activeTab === 'advanced' && application.template_kind === 'dragonflydb'}
					<DragonflyDbResourceDetail
						{organizationId}
						{projectId}
						environmentId={environment.id}
						{applicationId}
						onDeploy={deploy}
						onStart={start}
						onStop={stop}
						onRestart={restart}
						runtimeBusy={busy}
						deploymentStatus={deployment.status}
						{composeContent}
						{composePortMappings}
						{runtimeVariableNames}
						onComposeSave={handleComposeSave}
						onComposeDeploy={handleComposeDeploy}
						onComposeValidate={handleComposeValidate}
						onComposeContentChange={(content) => (composeContent = content)}
						onCreateRuntimeVariables={handleCreateRuntimeVariables}
						mode="configuration" />
				{:else if activeTab === 'advanced' && application.template_kind === 'keydb'}
					<KeyDbResourceDetail
						{organizationId}
						{projectId}
						environmentId={environment.id}
						{applicationId}
						onDeploy={deploy}
						onStart={start}
						onStop={stop}
						onRestart={restart}
						runtimeBusy={busy}
						deploymentStatus={deployment.status}
						{composeContent}
						{composePortMappings}
						{runtimeVariableNames}
						onComposeSave={handleComposeSave}
						onComposeDeploy={handleComposeDeploy}
						onComposeValidate={handleComposeValidate}
						onComposeContentChange={(content) => (composeContent = content)}
						onCreateRuntimeVariables={handleCreateRuntimeVariables}
						mode="configuration" />
				{:else if activeTab === 'advanced' && application.template_kind === 'sqlserver'}
					<SqlServerResourceDetail
						{organizationId}
						{projectId}
						environmentId={environment.id}
						{applicationId}
						onDeploy={deploy}
						onStart={start}
						onStop={stop}
						onRestart={restart}
						runtimeBusy={busy}
						deploymentStatus={deployment.status}
						{composeContent}
						{composePortMappings}
						{runtimeVariableNames}
						onComposeSave={handleComposeSave}
						onComposeDeploy={handleComposeDeploy}
						onComposeValidate={handleComposeValidate}
						onComposeContentChange={(content) => (composeContent = content)}
						onCreateRuntimeVariables={handleCreateRuntimeVariables}
						mode="configuration" />
				{:else if activeTab === 'advanced' && application.template_kind === 'mongodb'}
					<MongoDbResourceDetail
						{organizationId}
						{projectId}
						environmentId={environment.id}
						{applicationId}
						onDeploy={deploy}
						onStart={start}
						onStop={stop}
						onRestart={restart}
						runtimeBusy={busy}
						deploymentStatus={deployment.status}
						{composeContent}
						{composePortMappings}
						{runtimeVariableNames}
						onComposeSave={handleComposeSave}
						onComposeDeploy={handleComposeDeploy}
						onComposeValidate={handleComposeValidate}
						onComposeContentChange={(content) => (composeContent = content)}
						onCreateRuntimeVariables={handleCreateRuntimeVariables}
						mode="configuration" />
				{:else if activeTab === 'advanced' && application.template_kind === 'clickhouse'}
					<ClickHouseResourceDetail
						{organizationId}
						{projectId}
						environmentId={environment.id}
						{applicationId}
						onDeploy={deploy}
						onStart={start}
						onStop={stop}
						onRestart={restart}
						runtimeBusy={busy}
						deploymentStatus={deployment.status}
						{composeContent}
						{composePortMappings}
						{runtimeVariableNames}
						onComposeSave={handleComposeSave}
						onComposeDeploy={handleComposeDeploy}
						onComposeValidate={handleComposeValidate}
						onComposeContentChange={(content) => (composeContent = content)}
						onCreateRuntimeVariables={handleCreateRuntimeVariables}
						mode="configuration" />
				{:else if activeTab === 'advanced' && source && basicAuth}
					<ApplicationAdvancedTab
						server={application.server}
						onLoadResourceBaseline={() =>
							getResourceBaseline(organizationId, projectId, environment!.id, applicationId)}
						{source}
						{domains}
						{basicAuth}
						{busy}
						onSaveSource={saveSource}
						onSaveBasicAuth={saveBasicAuth}
						onAddBasicAuthUser={addBasicAuthUserHandler}
						onDeleteBasicAuthUser={deleteBasicAuthUserHandler}
						{healthCheck}
						onSaveHealthCheck={saveHealthCheck}
						onSaveRuntimeLimits={saveRuntimeLimits}>
						{#if environment && organizationId}
							{#if source.deploy_type === 'git'}
								<ApplicationBuildServerCard
									{organizationId}
									{projectId}
									environmentId={environment.id}
									{applicationId}
									deployType={source.deploy_type}
									buildMethod={source.build_method}
									runsOn={application.server?.name ?? application.server_group?.name ?? null}
									canWrite={allowed('app.update', {
										projectId,
										environmentId: environment.id,
									})} />
							{/if}
							{#if application.server}
								<ApplicationMoveCard
									{organizationId}
									{projectId}
									environmentId={environment.id}
									{applicationId}
									serverId={application.server.id}
									canWrite={allowed('app.update', {
										projectId,
										environmentId: environment.id,
									})}
									onMoved={() => void refreshGeneral()} />
							{/if}
							<ApplicationBootPolicyCard
								{organizationId}
								{projectId}
								environmentId={environment.id}
								{applicationId} />
							{#if !isInfrastructureTemplate}
								<ApplicationMaintenanceCard
									{organizationId}
									{projectId}
									environmentId={environment.id}
									{applicationId}
									onChange={(enabled) => (maintenanceEnabled = enabled)}
									canWrite={allowed('app.update', {
										projectId,
										environmentId: environment.id,
									})} />
								<ApplicationErrorPageCard
									{organizationId}
									{projectId}
									environmentId={environment.id}
									{applicationId}
									canWrite={allowed('app.update', {
										projectId,
										environmentId: environment.id,
									})} />
							{/if}
						{/if}
					</ApplicationAdvancedTab>
				{:else if activeTab === 'deployment'}<ApplicationDeploymentTab
						runs={deploymentRuns}
						selected={selectedDeploymentRun}
						liveRunId={activeDeploymentRunId}
						liveStatus={activeDeploymentStatus}
						pendingId={pendingDeploymentRunId}
						streamState={deploymentStreamState}
						applicationName={application.name}
						onSelect={selectDeploymentRun}
						onDeleteRun={deleteDeploymentRunHandler}
						onDeleteAll={deleteAllDeploymentRunsHandler}
						onRefresh={() => refreshTab('deployment')}
						onRedeploy={() => deploy()}
						onRollback={rollbackRun}
						refreshing={refreshingTab}
						livePaused={liveLogsPaused}
						onToggleLive={toggleLiveLogs}
						onRetryStream={retryDeploymentStream}
						onRetryReplica={retryReplica}
						onAskAssistant={(text) =>
							askAboutLogs(
								projectDetail?.project.name ?? '',
								application?.name ?? '',
								'deployment',
								text,
							)} />
				{:else if activeTab === 'domains' && !isInfrastructureTemplate}
					<ApplicationDomainsTab
						{domains}
						server={domainServer ?? application.server}
						{pinServers}
						{busy}
						refreshing={refreshingTab}
						configStale={deployment.config_stale}
						constraints={portConstraints}
						onRefresh={() => refreshTab('domains')}
						onCreate={addDomain}
						onUpdate={editDomain}
						onDelete={removeDomain}
						onGenerate={makeDomain}
						onValidateDns={validateDns}
						onValidateHostDns={validateHostDnsFor}
						onDeploy={deploy}
						onRandomSslipHost={suggestRandomSslipHost}
						composeServices={source?.deploy_type === 'compose' ? composeServices : []}
						composeRoutes={composeProxyRoutes}
						{domainMarkers}
						onSaveComposeRoute={saveComposeDomainRoute} />{:else if activeTab === 'environment'}<ApplicationEnvironmentTab
						runtimeContent={runtimeEnvironmentContent}
						buildContent={buildEnvironmentContent}
						{busy}
						onSave={saveEnvironment}
						onReveal={application.preview_of ? undefined : revealEnvironment}
						{domainMarkers} />{:else if activeTab === 'containers'}
					{#if metricsDisconnected}
						<p role="status" class="mb-3 text-sm text-muted-foreground">
							{t('projects.application_metrics.stream_error')}
						</p>
					{/if}
					<ApplicationContainersTab
						{containerStatus}
						composeServices={composeServiceStatuses}
						{containerMetrics}
						deployType={source?.deploy_type}
						{busy}
						isCompose={source?.deploy_type === 'compose'}
						isGroup={!!application?.server_group}
						{organizationId}
						{projectId}
						environmentId={environment.id}
						{applicationId}
						onRefresh={() => refreshRuntimeStatus(source?.deploy_type)}
						onDeploy={deploy}
						onComposeStart={handleComposeStart}
						onComposeStop={handleComposeStop}
						onOpenTerminal={(name) => selectTab('terminal', name)}
						onMetrics={(name) => selectTab('metrics', name)} />
				{:else if activeTab === 'networks'}
					<ApplicationNetworksTab
						overview={networkOverview}
						loading={refreshingTab}
						error={networkError}
						isCompose={source?.deploy_type === 'compose'}
						onRefresh={() => deferredTabs.refresh('networks')}
						onMakePrivateNetworkExplicit={makePrivateNetworkEditable}
						{resourceLinks}
						{resourceConsumers}
						{resourceLinksLoading}
						isResource={isInfrastructureTemplate}
						onToggleResourceLink={toggleResourceLink}
						organizationId={organizationId ?? ''}
						serverId={application?.server?.id ?? null}
						onProbe={probeNetworks}
						onStats={statsNetworks} />
				{:else if activeTab === 'volumes'}
					<ApplicationVolumesTab
						{volumes}
						{managedVolumes}
						isCompose={source?.deploy_type === 'compose' ||
							(source?.deploy_type === 'git' && source?.build_method === 'compose')}
						composeServices={composeServices.map((service) => service.name)}
						{busy}
						loading={refreshingTab}
						onRefresh={refreshVolumeState}
						onCreateManagedVolume={handleCreateManagedVolume}
						onAttachManagedVolume={handleAttachManagedVolume}
						onDetachManagedVolume={handleDetachManagedVolume}
						onDeleteManagedVolume={handleDeleteManagedVolume}
						{workspaceFor}
						{managedWorkspaceFor}
						{organizationId}
						restores={volumeRestores(organizationId, projectId, environment!.id, applicationId)}
						appBackups={appVolumeBackups(organizationId, projectId, environment!.id, applicationId)}
						backupsFor={(volumeName) =>
							volumeBackups(
								organizationId,
								projectId,
								environment!.id,
								applicationId,
								volumeName,
							)} />
				{:else if activeTab === 'metrics'}
					<ApplicationMetricsTab
						replicaServers={application.server_group ? pinServers : undefined}
						containerName={page.url.searchParams.get('container') ?? ''}
						onContainerChange={(name) => selectTab('metrics', name)}
						organizationId={organizationId ?? ''}
						{projectId}
						environmentId={environment.id}
						{applicationId} />
				{:else if activeTab === 'terminal'}
					<ApplicationTerminalTab
						{organizationId}
						{projectId}
						environmentId={environment.id}
						{applicationId}
						hostServerName={hostServer?.name}
						onOpenHostShell={hostServer ? () => (hostShellOpen = true) : undefined} />
					<ServerTerminalDialog
						open={hostShellOpen}
						{organizationId}
						server={hostServer}
						onOpenChange={(next) => (hostShellOpen = next)} />
				{:else if activeTab === 'analytics'}
					<AnalyticsPanel
						separateRoutes
						description={t('analytics.panel.app_description')}
						load={(range) =>
							getApplicationAnalytics(
								organizationId ?? '',
								projectId,
								environment!.id,
								applicationId,
								range,
							)}
						loadPath={(path, range) =>
							getApplicationPathAnalytics(
								organizationId ?? '',
								projectId,
								environment!.id,
								applicationId,
								path,
								range,
							)} />
				{:else if activeTab === 'tasks'}
					<ApplicationTasksTab
						organizationId={organizationId ?? ''}
						{projectId}
						environmentId={environment.id}
						{applicationId}
						applicationName={application.name} />
				{:else if activeTab === 'logs'}
					<ApplicationLogsTab
						{organizationId}
						{projectId}
						environmentId={environment.id}
						{applicationId}
						onAskAssistant={(text) =>
							askAboutLogs(
								projectDetail?.project.name ?? '',
								application?.name ?? '',
								'runtime',
								text,
							)} />
				{/if}
				<!-- Database templates render their own Advanced view above; moving still applies. -->
				{#if activeTab === 'advanced' && isInfrastructureTemplate && application.server && environment && organizationId}
					<div class="mt-6">
						<ApplicationMoveCard
							{organizationId}
							{projectId}
							environmentId={environment.id}
							{applicationId}
							serverId={application.server.id}
							canWrite={allowed('app.update', {
								projectId,
								environmentId: environment.id,
							})}
							onMoved={() => void refreshGeneral()} />
					</div>
				{/if}
			</div>
		{/if}
	{/if}
</div>

<RedeployConfirmDialog bind:open={redeployOpen} port={redeployPort} ondeploy={deploy} />
<RedeployWithPullDialog
	bind:open={redeployWithPullOpen}
	applicationName={application?.name ?? ''}
	ondeploy={runComposeDeploy} />
<ApplicationFormDialog
	bind:open={editApplicationOpen}
	{application}
	onSubmit={handleEditApplication}
	onUploadIcon={handleUploadApplicationIcon} />
<DeleteResourceDialog
	bind:open={deleteDialogOpen}
	resourceName={application?.name ?? ''}
	resourceType="application"
	ondelete={handleDeleteApplication} />
