<script lang="ts">
	import { allowed } from '#lib/state/permissions.svelte.js';
	import * as Dialog from '#lib/components/ui/dialog/index.js';
	import AccessPanel from '#lib/components/access/access-panel.svelte';
	import ShieldIcon from '@lucide/svelte/icons/shield';
	import { onDestroy, untrack } from 'svelte';
	import { toneBadge, toneClass, toneDot } from '#lib/utils/status-tone.js';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { Button } from '#lib/components/ui/button/index.js';
	import ProjectFormDialog from '#lib/components/projects/project-form-dialog.svelte';
	import EnvironmentFormDialog from '#lib/components/projects/environment-form-dialog.svelte';
	import ApplicationFormDialog from '#lib/components/projects/application-form-dialog.svelte';
	import DatabaseTemplateDialog from '#lib/components/projects/database-template-dialog.svelte';
	import DeleteResourceDialog from '#lib/components/projects/delete-resource-dialog.svelte';
	import SearchableDropdown, {
		type SearchableDropdownItem,
	} from '#lib/components/custom/searchable-dropdown.svelte';
	import {
		createApplication,
		createEnvironment,
		deleteApplication,
		deployApplication,
		startApplication,
		stopApplication,
		getDeployment,
		listResourceNetworks,
		type LinkedApplicationDto,
		type DeploymentDto,
		deleteEnvironment,
		deleteProject,
		getProject,
		listProjects,
		updateApplication,
		uploadApplicationIcon,
		updateEnvironment,
		updateProject,
		uploadProjectIcon,
		type ApplicationDto,
		type EnvironmentDto,
		type ProjectDetailDto,
		type ProjectDto,
		type ServerSummaryDto,
		listReadyServers,
		catalogUpdatesForEnvironment,
	} from '#lib/clients/project-client.js';
	import { getSystemVersion, type SystemVersion } from '#lib/clients/system-client.js';
	import { createCatalogTemplateApplication } from '#lib/clients/template-client.js';
	import ApplicationIcon from '#lib/components/projects/application-icon.svelte';
	import ProjectIcon from '#lib/components/projects/project-icon.svelte';
	import { isDisplayableImageUrl } from '#lib/utils/application-card-icon.js';
	import { isNamedIcon } from '#lib/utils/organization-icons.js';
	import OrganizationIcon from '#lib/components/organization-icon.svelte';
	import { listOrganizations } from '#lib/clients/organization-client.js';
	import {
		resolveSelectedOrganization,
		setSelectedOrganizationId,
	} from '#lib/utils/selected-organization.js';
	import { toast } from '#lib/utils/toast.js';
	import { invalidateOnboarding } from '#lib/state/onboarding.svelte.js';
	import { setPageBreadcrumbs, setProjectsOnlyCrumb } from '#lib/state/page-header.svelte.js';
	import EnvironmentCanvas from '#lib/components/projects/environment-canvas.svelte';
	import EnvironmentNetworkDialog from '#lib/components/projects/environment-network-dialog.svelte';
	import { isDatabaseResource } from '#lib/utils/environment-graph.js';
	import CellChart from '#lib/components/custom/cell-chart.svelte';
	import {
		compactNumber,
		getRequestSparklines,
		sparklineTime,
		type Sparklines,
	} from '#lib/clients/analytics-client.js';
	import { environmentApplicationsHref, resolveEnvironment } from '#lib/utils/environment-route.js';
	import { deploymentTargetNotice } from '#lib/utils/server-visibility.js';
	import ServerMark from '#lib/components/servers/server-mark.svelte';
	import ServerGroupMark from '#lib/components/server-groups/server-group-mark.svelte';
	import NetworkIcon from '@lucide/svelte/icons/network';
	import LayoutGridIcon from '@lucide/svelte/icons/layout-grid';
	import { Switch } from '#lib/components/ui/switch/index.js';
	import { readCanvasView, saveCanvasView } from '#lib/state/project-view.js';
	import SettingsIcon from '@lucide/svelte/icons/settings-2';
	import BoxesIcon from '@lucide/svelte/icons/boxes';
	import FolderKanbanIcon from '@lucide/svelte/icons/folder-kanban';
	import LayersIcon from '@lucide/svelte/icons/layers';
	import EllipsisIcon from '@lucide/svelte/icons/ellipsis';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import Trash2Icon from '@lucide/svelte/icons/trash-2';
	import PencilIcon from '@lucide/svelte/icons/pencil';
	import AppWindowIcon from '@lucide/svelte/icons/app-window';
	import DatabaseIcon from '@lucide/svelte/icons/database';
	import TriangleAlertIcon from '@lucide/svelte/icons/triangle-alert';
	import PlayIcon from '@lucide/svelte/icons/play';
	import SquareIcon from '@lucide/svelte/icons/square';
	import RotateCwIcon from '@lucide/svelte/icons/rotate-cw';
	import SearchIcon from '@lucide/svelte/icons/search';
	import XIcon from '@lucide/svelte/icons/x';
	import { createApplicationSearch } from '#lib/utils/application-search.js';
	import * as InputGroup from '#lib/components/ui/input-group/index.js';
	import * as DropdownMenu from '#lib/components/ui/dropdown-menu/index.js';
	import SoftCheckbox from '#lib/components/custom/soft-checkbox.svelte';
	import { i18n, t } from '#lib/i18n/index.svelte.js';

	const projectId = $derived(page.params.project_id ?? '');
	const environmentReference = $derived(page.params.environment_id ?? '');

	let organizationId = $state<string | null>(null);
	let accessOpen = $state(false);
	let projects = $state<ProjectDto[]>([]);
	let detail = $state<ProjectDetailDto | null>(null);
	let environment = $state<EnvironmentDto | null>(null);
	let loading = $state(true);
	let error = $state<string | null>(null);
	let cancelled = false;
	let projectDialogOpen = $state(false);
	let deleteDialogOpen = $state(false);
	let environmentDialogOpen = $state(false);
	let applicationDialogOpen = $state(false);
	let applicationCreateMode = $state<'blank' | 'catalog'>('blank');
	let databaseTemplateDialogOpen = $state(false);
	let editingEnvironment = $state<EnvironmentDto | null>(null);
	let editingApplication = $state<ApplicationDto | null>(null);
	let readyServers = $state<ServerSummaryDto[]>([]);
	let systemVersion = $state<SystemVersion | null>(null);
	let failedIconApplicationIds = $state<Set<string>>(new Set());
	let projectIconFailed = $state(false);
	$effect(() => {
		// Reset the fallback when the project (or its icon) changes.
		void detail?.project.icon_url;
		projectIconFailed = false;
	});
	let canvasView = $derived(readCanvasView(projectId));
	let deployments = $state.raw<Record<string, DeploymentDto>>({});
	let consumers = $state.raw<Record<string, LinkedApplicationDto[]>>({});
	let overviewLoading = $state(false);
	let overviewLoaded = $state(false);
	let overviewFailed = $state(false);
	let overviewRevision = 0;
	let projectRevision = 0;
	let networkApplication = $state<ApplicationDto | null>(null);
	const applicationsById = $derived(new Map(environment?.applications.map((app) => [app.id, app])));
	const canUpdateApps = $derived(allowed('app.update', { projectId, environmentId: environment?.id }));
	const canDeployApps = $derived(allowed('app.deploy', { projectId, environmentId: environment?.id }));
	const canDeleteApps = $derived(allowed('app.delete', { projectId, environmentId: environment?.id }));
	let sparklines = $state<Sparklines | null>(null);
	let hoveredRequests = $state<{ id: string; index: number } | null>(null);
	// Fuzzy filter over the environment's applications (see `createApplicationSearch`).
	let appQuery = $state('');
	const searchApplications = $derived(createApplicationSearch(environment?.applications ?? []));
	const matches = $derived(searchApplications(appQuery));
	const regularApplications = $derived(matches.filter((app) => !isDatabaseResource(app)));
	const databaseApplications = $derived(matches.filter(isDatabaseResource));
	const visibleApplications = $derived([...regularApplications, ...databaseApplications]);
	// A query belongs to the environment it was typed in. The page swaps in a fresh
	// `environment` object on every reload, so compare ids, not objects.
	let queryEnvironmentId: string | undefined;
	$effect(() => {
		const id = environment?.id;
		if (id === queryEnvironmentId) return;
		queryEnvironmentId = id;
		appQuery = '';
		selectMode = false;
		networkApplication = null;
	});
	let selectMode = $state(false);
	let selectedIds = $state<Set<string>>(new Set());
	let bulkBusy = $state(false);
	let bulkDeleteDialogOpen = $state(false);
	let paintValue: boolean | null = null;
	// Anchor for arrow-key selection: index into the current environment's applications.
	let cursorIndex = $state<number | null>(null);

	function typingInField() {
		const el = document.activeElement as HTMLElement | null;
		return !!el && (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA' || el.isContentEditable);
	}

	// Column count of the card grid (`sm:grid-cols-2 xl:grid-cols-3`).
	function gridCols() {
		if (window.matchMedia('(min-width: 1280px)').matches) return 3;
		if (window.matchMedia('(min-width: 640px)').matches) return 2;
		return 1;
	}

	function markCursor(id: string) {
		const idx = visibleApplications.findIndex((application) => application.id === id);
		if (idx >= 0) cursorIndex = idx;
	}

	const statusMeta = $derived({
		running: { dot: toneDot('ok'), label: t('projects.environment.running') },
		deploying: { dot: `${toneDot('warn')} motion-safe:animate-pulse`, label: t('projects.environment.deploying') },
		failed: { dot: toneDot('danger'), label: t('projects.environment.failed') },
		stopped: { dot: toneDot('neutral'), label: t('projects.environment.stopped') },
		ready: { dot: toneDot('info'), label: t('projects.environment.ready') },
		not_deployed: { dot: toneDot('neutral'), label: t('projects.environment.not_deployed') },
	});
	// With a search, "select all" and the arrow keys work on the matching applications.
	const allSelected = $derived(
		visibleApplications.length > 0 &&
			visibleApplications.every((application) => selectedIds.has(application.id)),
	);

	function toggleSelected(id: string) {
		const next = new Set(selectedIds);
		if (next.has(id)) next.delete(id);
		else next.add(id);
		selectedIds = next;
		markCursor(id);
	}

	function setSelected(id: string, on: boolean) {
		const next = new Set(selectedIds);
		if (on) next.add(id);
		else next.delete(id);
		selectedIds = next;
		if (on) markCursor(id);
	}

	function toggleSelectAll() {
		if (!environment) return;
		selectedIds = allSelected
			? new Set()
			: new Set(visibleApplications.map((application) => application.id));
	}

	// ponytail: Ctrl/⌘+hover paints a selection like a file explorer. First card touched
	// in the hold decides whether the pass selects or deselects; releasing the key resets.
	function paintEnter(event: MouseEvent, id: string) {
		if (!selectMode || !(event.ctrlKey || event.metaKey)) return;
		if (paintValue === null) paintValue = !selectedIds.has(id);
		setSelected(id, paintValue);
	}

	$effect(() => {
		if (!selectMode) {
			selectedIds = new Set();
			paintValue = null;
			cursorIndex = null;
			return;
		}
		const onKeyUp = (event: KeyboardEvent) => {
			if (event.key === 'Control' || event.key === 'Meta') paintValue = null;
		};
		window.addEventListener('keyup', onKeyUp);
		return () => window.removeEventListener('keyup', onKeyUp);
	});

	// While multi-select is on: arrow keys extend the selection across the grid from
	// the last-touched card (like Shift + arrows in a file manager); Esc leaves the mode.
	$effect(() => {
		const DIRS: Record<string, (cols: number) => number> = {
			ArrowRight: () => 1,
			ArrowLeft: () => -1,
			ArrowDown: (cols) => cols,
			ArrowUp: (cols) => -cols,
		};
		const onKeyDown = (event: KeyboardEvent) => {
			if (!selectMode) return;
			// Esc leaves multi-select (unless a dialog is open — let it close that first).
			if (event.key === 'Escape') {
				if (!document.querySelector('[role="dialog"][data-state="open"]')) selectMode = false;
				return;
			}
			if (!(event.key in DIRS) || typingInField()) return;
			const apps = visibleApplications;
			if (apps.length === 0 || selectedIds.size === 0) return;
			let from = cursorIndex;
			if (from === null || from < 0 || from >= apps.length) {
				from = apps.reduce((last, app, i) => (selectedIds.has(app.id) ? i : last), -1);
			}
			if (from < 0) return;
			const next = Math.min(apps.length - 1, Math.max(0, from + DIRS[event.key](gridCols())));
			if (next === from) return;
			event.preventDefault();
			setSelected(apps[next].id, true);
			cursorIndex = next;
			document.querySelector(`[data-app-index="${next}"]`)?.scrollIntoView({ block: 'nearest' });
		};
		window.addEventListener('keydown', onKeyDown);
		return () => window.removeEventListener('keydown', onKeyDown);
	});

	// Hold Ctrl (or ⌘ on macOS) for a moment on this page to auto-enable multi-select.
	$effect(() => {
		const HOLD_MS = 550;
		let holdTimer: ReturnType<typeof setTimeout> | null = null;
		const clear = () => {
			if (holdTimer) clearTimeout(holdTimer);
			holdTimer = null;
		};
		const isModifier = (key: string) => key === 'Control' || key === 'Meta';
		const onKeyDown = (event: KeyboardEvent) => {
			if (event.repeat) return;
			if (!isModifier(event.key)) {
				clear(); // another key = a real shortcut (Ctrl+C/A/…), not a hold
				return;
			}
			if (canvasView || selectMode || holdTimer || typingInField()) return;
			if (!environment || environment.applications.length === 0) return;
			holdTimer = setTimeout(() => {
				holdTimer = null;
				selectMode = true;
			}, HOLD_MS);
		};
		const onKeyUp = (event: KeyboardEvent) => {
			if (isModifier(event.key)) clear();
		};
		window.addEventListener('keydown', onKeyDown);
		window.addEventListener('keyup', onKeyUp);
		window.addEventListener('blur', clear);
		return () => {
			clear();
			window.removeEventListener('keydown', onKeyDown);
			window.removeEventListener('keyup', onKeyUp);
			window.removeEventListener('blur', clear);
		};
	});

	// Application id -> template version it could update to. Best effort: a slow
	// or unreachable catalog just means no tags.
	let templateUpdates = $state<Record<string, string>>({});
	async function refreshTemplateUpdates(env: EnvironmentDto, revision: number) {
		if (!organizationId) return;
		try {
			const updates = await catalogUpdatesForEnvironment(organizationId, projectId, env.id);
			if (!cancelled && revision === projectRevision) templateUpdates = updates;
		} catch {
			/* no tags */
		}
	}

	async function refreshOverview(env: EnvironmentDto, pId = projectId) {
		const org = organizationId;
		if (!org || env.id !== environment?.id) return;
		const revision = ++overviewRevision;
		overviewLoading = true;
		const databases = env.applications.filter(isDatabaseResource);
		const [statusResults, linkResults] = await Promise.all([
			Promise.allSettled(env.applications.map((app) => getDeployment(org, pId, env.id, app.id))),
			Promise.allSettled(databases.map((app) => listResourceNetworks(org, pId, env.id, app.id))),
		]);
		if (cancelled || revision !== overviewRevision) return;
		const nextDeployments: typeof deployments = {};
		const nextConsumers: typeof consumers = {};
		for (const [index, app] of env.applications.entries()) {
			const result = statusResults[index];
			const deployment = result.status === 'fulfilled' ? result.value : deployments[app.id];
			if (deployment) nextDeployments[app.id] = deployment;
		}
		for (const [index, app] of databases.entries()) {
			const result = linkResults[index];
			const links = result.status === 'fulfilled' ? result.value.consumers : consumers[app.id];
			if (links) nextConsumers[app.id] = links;
		}
		deployments = nextDeployments;
		consumers = nextConsumers;
		overviewFailed = [...statusResults, ...linkResults].some((result) => result.status === 'rejected');
		overviewLoaded = true;
		overviewLoading = false;
	}

	function applicationHref(id: string) {
		return `${environmentApplicationsHref(projectId, environment?.name ?? '')}/${encodeURIComponent(id)}`;
	}

	function changeView(checked: boolean) {
		canvasView = checked;
		saveCanvasView(projectId, checked);
		selectMode = false;
	}

	$effect(() => {
		const org = organizationId;
		if (canvasView || !org || sparklines) return;
		let active = true;
		getRequestSparklines(org).then(
			(result) => { if (active) sparklines = result; },
			() => {},
		);
		return () => { active = false; };
	});

	async function runApplicationAction(action: 'start' | 'stop' | 'redeploy', ids = [...selectedIds]) {
		if (!organizationId || !environment || !ids.length || bulkBusy) return;
		const env = environment;
		const fn =
			action === 'start'
				? startApplication
				: action === 'stop'
					? stopApplication
					: deployApplication;
		bulkBusy = true;
		try {
			const results = await Promise.allSettled(
				ids.map((id) => fn(organizationId!, projectId, env.id, id)),
			);
			const failed = results.filter((result) => result.status === 'rejected').length;
			const verb =
				action === 'redeploy'
					? t('projects.environment.redeploy')
					: action === 'start'
						? t('projects.environment.start')
						: t('projects.environment.stop');
			if (failed)
				toast.error(
					t('projects.environment.bulk_toast_failed', {
						verb,
						succeeded: ids.length - failed,
						failed,
					}),
				);
			else
				toast.success(
					t(`projects.environment.bulk_toast_success_${ids.length === 1 ? 'one' : 'many'}`, {
						verb,
						count: ids.length,
					}),
				);
		} finally {
			bulkBusy = false;
		}
		selectMode = false;
		await refreshOverview(env);
	}

	async function handleBulkDelete() {
		if (!organizationId || !environment)
			throw new Error(t('projects.environment.choose_environment_before_delete'));
		const env = environment;
		const ids = [...selectedIds];
		const results = await Promise.allSettled(
			ids.map((id) => deleteApplication(organizationId!, projectId, env.id, id)),
		);
		const failed = results.filter((result) => result.status === 'rejected').length;
		if (failed)
			toast.error(
				t('projects.environment.bulk_delete_toast_failed', {
					succeeded: ids.length - failed,
					failed,
				}),
			);
		else
			toast.success(
				t(`projects.environment.bulk_delete_toast_success_${ids.length === 1 ? 'one' : 'many'}`, {
					count: ids.length,
				}),
			);
		selectMode = false;
		await loadProject(projectId, environmentReference);
	}
	let deleteTarget = $state<{
		type: 'project' | 'environment' | 'application';
		name: string;
		environment?: EnvironmentDto;
		application?: ApplicationDto;
	} | null>(null);
	let environmentItems = $derived<SearchableDropdownItem[]>(
		detail?.environments.map((item) => ({
			value: item.id,
			label: item.name,
			description: item.description || (item.is_production ? 'prod' : undefined),
		})) ?? [],
	);
	let projectItems = $derived<SearchableDropdownItem[]>(
		projects.map((item) => ({
			value: item.id,
			label: item.name,
			description: item.description || undefined,
			icon: item.id,
		})),
	);
	const deploymentNotice = $derived(
		deploymentTargetNotice(systemVersion?.is_cloud ?? false, readyServers.length),
	);

	function switchEnvironment(environmentId: string) {
		const target = detail?.environments.find((item) => item.id === environmentId);
		if (!target || target.id === environment?.id) return;
		void goto(
			`/projects/${encodeURIComponent(projectId)}/environments/${encodeURIComponent(target.name)}`,
		);
	}

	function switchProject(newProjectId: string) {
		void goto(`/projects/${encodeURIComponent(newProjectId)}`);
	}

	async function loadProject(pId: string, ref: string) {
		if (!organizationId) return;
		const revision = ++projectRevision;
		overviewRevision++;
		loading = true;
		error = null;
		try {
			const [projectDetail, projectList] = await Promise.all([
				getProject(organizationId, pId),
				listProjects(organizationId),
			]);
			if (cancelled || revision !== projectRevision) return;
			const resolvedEnvironment = resolveEnvironment(projectDetail, ref);
			if (!resolvedEnvironment) {
				error = t('projects.common.no_environment_found');
				return;
			}
			detail = projectDetail;
			projects = projectList;
			if (environment?.id !== resolvedEnvironment.id) {
				overviewLoaded = false;
				overviewFailed = false;
				deployments = {};
				consumers = {};
				templateUpdates = {};
			}
			environment = resolvedEnvironment;
			void refreshOverview(resolvedEnvironment, pId);
			void refreshTemplateUpdates(resolvedEnvironment, revision);
			setPageBreadcrumbs([
				{ label: t('projects.common.projects'), href: '/projects', icon: FolderKanbanIcon },
				{
					label: projectDetail.project.name,
					href: `/projects/${encodeURIComponent(pId)}`,
					iconSnippet: projectCrumbIcon,
					switcher: {
						items: projectItems,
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
					icon: LayersIcon,
					switcher: {
						items: environmentItems,
						selectedValue: resolvedEnvironment.id,
						onSelect: switchEnvironment,
						label: t('projects.common.select_environment'),
						searchPlaceholder: t('projects.common.search_environments'),
						emptyText: t('projects.common.no_environment_found'),
					},
				},
			]);
		} catch (caught) {
			if (cancelled || revision !== projectRevision) return;
			detail = null;
			environment = null;
			error = caught instanceof Error ? caught.message : t('projects.projects.unable_to_load');
		} finally {
			if (!cancelled && revision === projectRevision) {
				loading = false;
				if (error) setProjectsOnlyCrumb();
			}
		}
	}

	$effect(() => {
		const pId = projectId;
		const ref = environmentReference;
		if (!pId || !ref) return;
		void untrack(async () => {
			if (!organizationId) {
				try {
					const organization = resolveSelectedOrganization(await listOrganizations());
					if (cancelled) return;
					if (!organization) {
						error = t('projects.projects.choose_organization');
						loading = false;
						return;
					}
					organizationId = organization.id;
					setSelectedOrganizationId(organization.id);
				} catch (caught) {
					if (cancelled) return;
					error =
						caught instanceof Error
							? caught.message
							: t('projects.environment.load_organizations_failed');
					loading = false;
					return;
				}
			}
			await loadProject(pId, ref);
			if (cancelled) return;
			const [version, servers] = await Promise.all([
				getSystemVersion().catch(() => null),
				listReadyServers(organizationId!).catch(() => []),
			]);
			if (cancelled) return;
			systemVersion = version;
			readyServers = servers;
		});
	});

	// The assistant fires this after a confirmed create or delete that has no
	// application to name - a new application in this environment, among others.
	$effect(() => {
		const reload = () => void loadProject(projectId, environmentReference);
		const refresh = (event: Event) => {
			const applicationId = (event as CustomEvent<{ applicationId: string }>).detail?.applicationId;
			if (environment && applicationId && applicationsById.has(applicationId)) {
				void refreshOverview(environment);
			}
		};
		window.addEventListener('projects-updated', reload);
		window.addEventListener('application-updated', refresh);
		return () => {
			window.removeEventListener('projects-updated', reload);
			window.removeEventListener('application-updated', refresh);
		};
	});

	onDestroy(() => {
		cancelled = true;
	});

	async function handleSaveProject(input: {
		name: string;
		description?: string;
		icon_url?: string | null;
	}) {
		if (!organizationId)
			throw new Error(t('projects.environment.choose_organization_before_save_project'));
		await updateProject(organizationId, projectId, input);
		await loadProject(projectId, environmentReference);
		toast.success(t('projects.projects.updated'));
	}

	async function handleUploadProjectIcon(file: File) {
		if (!organizationId)
			throw new Error(t('projects.environment.choose_organization_before_upload_icon'));
		const updated = await uploadProjectIcon(organizationId, projectId, file);
		return updated.icon_url ?? '';
	}

	async function handleSaveEnvironment(input: { name: string; description: string }) {
		if (!organizationId)
			throw new Error(t('projects.environment.choose_organization_before_save_environment'));
		if (editingEnvironment) {
			await updateEnvironment(organizationId, projectId, editingEnvironment.id, input);
			toast.success(t('projects.environment.environment_updated'));
		} else {
			await createEnvironment(organizationId, projectId, input);
			toast.success(t('projects.environment.environment_created'));
		}
		await loadProject(projectId, environmentReference);
	}

	async function handleSaveApplication(input: {
		name: string;
		description: string;
		server_id?: string;
		server_group_id?: string;
		icon_url?: string | null;
	}) {
		if (!organizationId || !environment)
			throw new Error(t('projects.environment.choose_environment_before_save_application'));
		if (editingApplication) {
			await updateApplication(
				organizationId,
				projectId,
				environment.id,
				editingApplication.id,
				input,
			);
			toast.success(t('projects.environment.application_updated'));
			invalidateOnboarding();
		} else {
			const app = await createApplication(organizationId, projectId, environment.id, input);
			toast.success(t('projects.environment.application_created'));
			invalidateOnboarding();
			await loadProject(projectId, environmentReference);
			await goto(
				`${environmentApplicationsHref(projectId, environment.name)}/${encodeURIComponent(app.id)}`,
			);
			return;
		}
		await loadProject(projectId, environmentReference);
	}

	async function handleUploadApplicationIcon(file: File) {
		if (!organizationId || !environment || !editingApplication)
			throw new Error(t('projects.environment.choose_application_before_upload_icon'));
		const updated = await uploadApplicationIcon(
			organizationId,
			projectId,
			environment.id,
			editingApplication.id,
			file,
		);
		return updated.icon_url ?? '';
	}

	async function handleCreateCatalogTemplate(templateId: string, serverId: string) {
		if (!organizationId || !environment)
			throw new Error(t('projects.environment.choose_environment_before_create_application'));
		const application = await createCatalogTemplateApplication(
			organizationId,
			projectId,
			environment.id,
			templateId,
			serverId,
		);
		await loadProject(projectId, environmentReference);
		toast.success(t('projects.environment.application_created_review'));
		await goto(
			`${environmentApplicationsHref(projectId, environment.name)}/${encodeURIComponent(application.id)}`,
		);
	}

	function openCreateEnvironment() {
		editingEnvironment = null;
		environmentDialogOpen = true;
	}

	function openEditEnvironment(target: EnvironmentDto) {
		editingEnvironment = target;
		environmentDialogOpen = true;
	}

	// The sidebar's "+" lands here with ?new=app; open the dialog once and drop the param.
	$effect(() => {
		if (page.url.searchParams.get('new') !== 'app') return;
		void goto(page.url.pathname, { replaceState: true });
		void openCreateApplication();
	});

	async function openCreateApplication() {
		if (deploymentNotice) {
			toast.info(deploymentNotice);
			return;
		}
		editingApplication = null;
		applicationCreateMode = 'blank';
		applicationDialogOpen = true;
		try {
			readyServers = organizationId ? await listReadyServers(organizationId) : [];
		} catch (caught) {
			toast.error(
				caught instanceof Error
					? caught.message
					: t('projects.environment.failed_load_ready_servers'),
			);
		}
	}

	function openCreateCatalogTemplate() {
		if (deploymentNotice) {
			toast.info(deploymentNotice);
			return;
		}
		editingApplication = null;
		applicationCreateMode = 'catalog';
		applicationDialogOpen = true;
		if (organizationId)
			void listReadyServers(organizationId)
				.then((servers) => (readyServers = servers))
				.catch((caught) =>
					toast.error(
						caught instanceof Error
							? caught.message
							: t('projects.environment.failed_load_ready_servers'),
					),
				);
	}

	function openCreateDatabase() {
		if (deploymentNotice) {
			toast.info(deploymentNotice);
			return;
		}
		databaseTemplateDialogOpen = true;
		if (organizationId)
			void listReadyServers(organizationId)
				.then((servers) => (readyServers = servers))
				.catch((caught) =>
					toast.error(
						caught instanceof Error
							? caught.message
							: t('projects.environment.failed_load_ready_servers'),
					),
				);
	}

	async function handlePostgresCreated(created: { application: ApplicationDto }) {
		if (!environment) return;
		await loadProject(projectId, environmentReference);
		toast.success(t('projects.environment.created_postgres'));
		await goto(
			`${environmentApplicationsHref(projectId, environment.name)}/${encodeURIComponent(created.application.id)}`,
		);
	}

	async function handleMariaDbCreated(created: { application: ApplicationDto }) {
		if (!environment) return;
		await loadProject(projectId, environmentReference);
		toast.success(t('projects.environment.created_mariadb'));
		await goto(
			`${environmentApplicationsHref(projectId, environment.name)}/${encodeURIComponent(created.application.id)}`,
		);
	}

	async function handleDragonflyDbCreated(created: { application: ApplicationDto }) {
		if (!environment) return;
		await loadProject(projectId, environmentReference);
		toast.success(t('projects.environment.created_dragonfly'));
		await goto(
			`${environmentApplicationsHref(projectId, environment.name)}/${encodeURIComponent(created.application.id)}`,
		);
	}

	async function handleKeyDbCreated(created: { application: ApplicationDto }) {
		if (!environment) return;
		await loadProject(projectId, environmentReference);
		toast.success(t('projects.environment.created_keydb'));
		await goto(
			`${environmentApplicationsHref(projectId, environment.name)}/${encodeURIComponent(created.application.id)}`,
		);
	}

	async function handleSqlServerCreated(created: { application: ApplicationDto }) {
		if (!environment) return;
		await loadProject(projectId, environmentReference);
		toast.success(t('projects.environment.created_sqlserver'));
		await goto(
			`${environmentApplicationsHref(projectId, environment.name)}/${encodeURIComponent(created.application.id)}`,
		);
	}

	async function handleMongoDbCreated(created: { application: ApplicationDto }) {
		if (!environment) return;
		await loadProject(projectId, environmentReference);
		toast.success(t('projects.environment.created_mongodb'));
		await goto(
			`${environmentApplicationsHref(projectId, environment.name)}/${encodeURIComponent(created.application.id)}`,
		);
	}

	async function handleClickHouseCreated(created: { application: ApplicationDto }) {
		if (!environment) return;
		await loadProject(projectId, environmentReference);
		toast.success(t('projects.environment.created_clickhouse'));
		await goto(
			`${environmentApplicationsHref(projectId, environment.name)}/${encodeURIComponent(created.application.id)}`,
		);
	}

	function openEditApplication(application: ApplicationDto) {
		editingApplication = application;
		applicationDialogOpen = true;
	}

	function confirmDeleteEnvironment(target: EnvironmentDto) {
		deleteTarget = { type: 'environment', name: target.name, environment: target };
		deleteDialogOpen = true;
	}

	function confirmDeleteApplication(target: EnvironmentDto, application: ApplicationDto) {
		deleteTarget = {
			type: 'application',
			name: application.name,
			environment: target,
			application,
		};
		deleteDialogOpen = true;
	}

	async function handleDelete() {
		if (!organizationId || !deleteTarget)
			throw new Error(t('projects.environment.nothing_selected_for_deletion'));
		if (deleteTarget.type === 'project') {
			await deleteProject(organizationId, projectId);
			toast.success(t('projects.projects.deleted'));
			window.location.assign('/projects');
			return;
		}
		if (deleteTarget.type === 'environment' && deleteTarget.environment) {
			await deleteEnvironment(organizationId, projectId, deleteTarget.environment.id);
			toast.success(t('projects.environment.environment_deleted'));
			await goto(`/projects/${encodeURIComponent(projectId)}`);
			return;
		}
		if (
			deleteTarget.type === 'application' &&
			deleteTarget.environment &&
			deleteTarget.application
		) {
			await deleteApplication(
				organizationId,
				projectId,
				deleteTarget.environment.id,
				deleteTarget.application.id,
			);
			toast.success(t('projects.environment.application_deleted'));
		}
		await loadProject(projectId, environmentReference);
	}

	function requestProjectDelete() {
		deleteTarget = { type: 'project', name: detail?.project.name ?? '' };
		deleteDialogOpen = true;
	}

	function deleteCascadeDescription() {
		if (deleteTarget?.type === 'project') return t('projects.environment.cascade_project');
		if (deleteTarget?.type === 'environment') return t('projects.environment.cascade_environment');
		return t('projects.environment.cascade_application');
	}
</script>

{#snippet projectItemIcon(id: string)}
	<ProjectIcon iconUrl={projects.find((item) => item.id === id)?.icon_url} />
{/snippet}

{#snippet projectCrumbIcon()}
	{#if isNamedIcon(detail?.project.icon_url)}
		<OrganizationIcon icon={detail.project.icon_url} class="size-3.5" />
	{:else if isDisplayableImageUrl(detail?.project.icon_url) && !projectIconFailed}
		<img
			src={detail?.project.icon_url}
			alt=""
			class="size-4 rounded-[4px] object-contain"
			onerror={() => (projectIconFailed = true)} />
	{:else}
		<FolderKanbanIcon class="text-muted-foreground size-3.5" />
	{/if}
{/snippet}

{#snippet createResource(variant: 'default' | 'outline' = 'default')}
	<DropdownMenu.Root>
		<DropdownMenu.Trigger>
			{#snippet child({ props })}
				<Button {...props} {variant} size="sm" disabled={Boolean(deploymentNotice)}>
					<PlusIcon />{t('projects.environment.new_resource')}
				</Button>
			{/snippet}
		</DropdownMenu.Trigger>
		<DropdownMenu.Content align="end">
			<DropdownMenu.Item onclick={openCreateApplication}>
				<AppWindowIcon />{t('projects.environment.application')}
			</DropdownMenu.Item>
			<DropdownMenu.Item onclick={openCreateCatalogTemplate}>
				<BoxesIcon />{t('projects.environment.template')}
			</DropdownMenu.Item>
			<DropdownMenu.Item onclick={openCreateDatabase}>
				<DatabaseIcon />{t('projects.environment.database')}
			</DropdownMenu.Item>
		</DropdownMenu.Content>
	</DropdownMenu.Root>
{/snippet}

{#snippet resourceMenu(application: ApplicationDto)}
	<DropdownMenu.Root>
		<DropdownMenu.Trigger>
			{#snippet child({ props })}
				<Button {...props} variant="ghost" size="icon-sm" class="nodrag nopan"
					aria-label={t('projects.common.actions_for', { name: application.name })}>
					<EllipsisIcon />
				</Button>
			{/snippet}
		</DropdownMenu.Trigger>
		<DropdownMenu.Content align="end">
			<DropdownMenu.Item onclick={() => void goto(applicationHref(application.id))}>
				<AppWindowIcon />{t('projects.environment.open_resource')}
			</DropdownMenu.Item>
			{#if canDeployApps}
				<DropdownMenu.Separator />
				{#if deployments[application.id]?.status === 'running'}
					<DropdownMenu.Item disabled={bulkBusy} onclick={() => void runApplicationAction('stop', [application.id])}>
						<SquareIcon />{t('projects.environment.stop')}
					</DropdownMenu.Item>
				{:else}
					<DropdownMenu.Item disabled={bulkBusy} onclick={() => void runApplicationAction('start', [application.id])}>
						<PlayIcon />{t('projects.environment.start')}
					</DropdownMenu.Item>
				{/if}
				<DropdownMenu.Item disabled={bulkBusy} onclick={() => void runApplicationAction('redeploy', [application.id])}>
					<RotateCwIcon />{t('projects.environment.redeploy')}
				</DropdownMenu.Item>
			{/if}
			{#if canUpdateApps && !isDatabaseResource(application)}
				<DropdownMenu.Item onclick={() => (networkApplication = application)}>
					<NetworkIcon />{t('projects.application_networks.database_networks')}
				</DropdownMenu.Item>
			{/if}
			{#if canUpdateApps}
				<DropdownMenu.Item onclick={() => openEditApplication(application)}>
					<PencilIcon />{t('projects.environment.edit_application_named', { name: application.name })}
				</DropdownMenu.Item>
			{/if}
			{#if canDeleteApps && environment}
				<DropdownMenu.Separator />
				<DropdownMenu.Item variant="destructive" onclick={() => {
					if (environment) confirmDeleteApplication(environment, application);
				}}>
					<Trash2Icon />{t('projects.environment.delete_application_named', { name: application.name })}
				</DropdownMenu.Item>
			{/if}
		</DropdownMenu.Content>
	</DropdownMenu.Root>
{/snippet}

{#snippet resourceIcon(application: ApplicationDto)}
	<ApplicationIcon
		templateKind={application.template_kind}
		catalogIconUrl={application.catalog_icon_url}
		iconUrl={application.icon_url}
		applicationId={application.id}
		bind:failedApplicationIds={failedIconApplicationIds}
		class="size-5" />
{/snippet}

{#snippet resourceType(application: ApplicationDto)}
	{isDatabaseResource(application)
		? t('projects.environment.database')
		: t('projects.environment.application')}
{/snippet}

{#snippet resourceStatus(application: ApplicationDto)}
	{@const status = deployments[application.id]?.status}
	{@const meta = status ? statusMeta[status] : undefined}
	<span class="inline-flex min-w-0 items-center gap-1.5 text-xs text-muted-foreground">
		<span class={`size-1.5 shrink-0 rounded-full ${meta?.dot ?? toneDot('neutral')}`}></span>
		<span class="truncate">{meta?.label ?? '—'}</span>
	</span>
{/snippet}

{#snippet canvasResource(id: string)}
	{@const application = applicationsById.get(id)}
	{#if application}
		<article class="w-60 rounded-lg border bg-card text-card-foreground">
			<div class="flex items-center gap-2 px-3 pt-2">
				<span class="text-muted-foreground">{@render resourceIcon(application)}</span>
				<div class="min-w-0 flex-1">
					<a class="nodrag nopan block truncate rounded-sm text-sm font-semibold hover:underline focus-visible:outline-ring"
						href={applicationHref(id)} title={application.name}>{application.name}</a>
					<p class="truncate text-xs text-muted-foreground">
						{@render resourceType(application)}
						{#if application.preview_number}
							· {t('projects.previews.badge', { number: application.preview_number })}
						{/if}
					</p>
				</div>
				{@render resourceMenu(application)}
			</div>
			<div class="mt-2 flex min-h-8 items-center justify-between gap-1.5 border-t px-3">
				{@render resourceStatus(application)}
				<span class="max-w-[55%] truncate text-xs text-muted-foreground"
					title={application.server?.name ?? application.server_group?.name}>
					{application.server?.name ?? application.server_group?.name ?? ''}
				</span>
			</div>
		</article>
	{/if}
{/snippet}

<div class="flex w-full flex-col gap-4 px-4 py-5 sm:px-6">
	{#if loading}
		<p role="status" class="text-sm text-muted-foreground">{t('projects.common.loading_project')}</p>
	{:else if error}
		<div class="rounded-lg border border-destructive/30 bg-destructive/5 p-4" role="alert">
			<p class="font-medium">{t('projects.projects.unable_to_load')}</p>
			<p class="mt-1 text-sm text-muted-foreground">{error}</p>
		</div>
	{:else if detail && environment}
		{@const currentEnvironment = environment}
		<header class="flex flex-wrap items-center justify-between gap-x-4 gap-y-3">
			<div class="flex min-w-0 items-center gap-3">
				<span class="grid size-8 shrink-0 place-items-center rounded-md border bg-card">
					{@render projectCrumbIcon()}
				</span>
				<div class="min-w-0">
					<h1 class="truncate text-xl font-semibold tracking-tight">{detail.project.name}</h1>
					{#if detail.project.description}
						<p class="max-w-xl truncate text-xs text-muted-foreground" title={detail.project.description}>
							{detail.project.description}
						</p>
					{/if}
				</div>
			</div>
			<div class="flex items-center gap-2">
				<DropdownMenu.Root>
					<DropdownMenu.Trigger>
						{#snippet child({ props })}
							<Button {...props} variant="outline" size="sm">
								<SettingsIcon />{t('projects.environment.settings')}
							</Button>
						{/snippet}
					</DropdownMenu.Trigger>
					<DropdownMenu.Content align="end">
						<DropdownMenu.Item onclick={openCreateEnvironment}>
							<PlusIcon />{t('projects.environment.add_environment')}
						</DropdownMenu.Item>
						{#if !currentEnvironment.is_production}
							<DropdownMenu.Item onclick={() => openEditEnvironment(currentEnvironment)}>
								<PencilIcon />{t('projects.environment.edit_environment')}
							</DropdownMenu.Item>
							<DropdownMenu.Item variant="destructive" onclick={() => confirmDeleteEnvironment(currentEnvironment)}>
								<Trash2Icon />{t('projects.environment.delete_environment')}
							</DropdownMenu.Item>
						{/if}
						<DropdownMenu.Separator />
						<DropdownMenu.Item onclick={() => (accessOpen = true)}>
							<ShieldIcon />{t('organizations.access.access')}
						</DropdownMenu.Item>
						<DropdownMenu.Item onclick={() => (projectDialogOpen = true)}>
							<PencilIcon />{t('projects.environment.edit_project')}
						</DropdownMenu.Item>
						<DropdownMenu.Item variant="destructive" onclick={requestProjectDelete}>
							<Trash2Icon />{t('projects.environment.delete_project')}
						</DropdownMenu.Item>
					</DropdownMenu.Content>
				</DropdownMenu.Root>
				{@render createResource()}
			</div>
		</header>

		{#if deploymentNotice}
			<div class={`flex flex-wrap items-center justify-between gap-3 rounded-lg border p-3 text-sm ${toneBadge('warn')}`} role="alert">
				<span class="flex items-center gap-2">
					<TriangleAlertIcon class="size-4 shrink-0" />{deploymentNotice}
				</span>
				{#if organizationId}
					<Button variant="outline" size="sm" href={`/organizations/${encodeURIComponent(organizationId)}/servers`}>
						{t('projects.environment.connect_server')}
					</Button>
				{/if}
			</div>
		{/if}

		<div class="flex flex-wrap items-center justify-between gap-x-3 border-b">
			<div role="group" aria-label={t('projects.environment.resource_views')}
				class="flex h-10 items-center gap-3 text-sm font-medium">
				<span class="flex items-center gap-2" class:text-muted-foreground={canvasView}>
					<LayoutGridIcon class="size-4" />{t('projects.environment.cards')}
				</span>
				<Switch size="sm" checked={canvasView} onCheckedChange={changeView}
					aria-label={t('projects.environment.canvas')} />
				<span class="flex items-center gap-2" class:text-muted-foreground={!canvasView}>
					<NetworkIcon class="size-4" />{t('projects.environment.canvas')}
				</span>
			</div>
			{#if currentEnvironment.applications.length}
				<Button variant="ghost" size="icon-sm" title={t('projects.application_general.refresh')}
					aria-label={t('projects.application_general.refresh')} disabled={overviewLoading}
					onclick={() => void refreshOverview(currentEnvironment)}>
					<RotateCwIcon class={overviewLoading ? 'motion-safe:animate-spin' : ''} />
				</Button>
			{/if}
		</div>

		{#if overviewFailed}
			<p role="status" class="text-sm text-muted-foreground">{t('projects.environment.overview_incomplete')}</p>
		{/if}

		{#if currentEnvironment.applications.length === 0}
			<div class="grid min-h-64 place-items-center rounded-lg border bg-card p-6 text-center">
				<div>
					<BoxesIcon class="mx-auto size-6 text-muted-foreground" />
					<h2 class="mt-3 font-medium">{t('projects.environment.no_applications', { name: currentEnvironment.name })}</h2>
					<p class="mt-1 text-sm text-muted-foreground">{t('projects.environment.no_applications_hint')}</p>
					{#if !deploymentNotice}
						<div class="mt-4">{@render createResource('outline')}</div>
					{/if}
				</div>
			</div>
		{:else if canvasView}
			{#if overviewLoaded}
				<div class="flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted-foreground">
					<span class="inline-flex items-center gap-2">
						<span class="w-5 border-t border-muted-foreground" aria-hidden="true"></span>
						{t('projects.environment.domain_route')}
					</span>
					<span class="inline-flex items-center gap-2">
						<span class="w-5 border-t border-dashed border-primary" aria-hidden="true"></span>
						{t('projects.environment.private_network')}
					</span>
				</div>
				{#key currentEnvironment.id}
					<EnvironmentCanvas
						applications={currentEnvironment.applications}
						{deployments} {consumers} {applicationHref} resource={canvasResource} />
				{/key}
			{:else}
				<p role="status" class="grid min-h-64 place-items-center rounded-lg border text-sm text-muted-foreground">
					{t('projects.environment.loading_canvas')}
				</p>
			{/if}
		{:else}
			<div class="flex flex-wrap items-center justify-between gap-3">
				<InputGroup.Root class="w-full sm:max-w-xs">
					<InputGroup.Addon><SearchIcon class="size-4" /></InputGroup.Addon>
					<InputGroup.Input
						type="search"
						bind:value={appQuery}
						placeholder={t('projects.environment.search_resources')}
						aria-label={t('projects.environment.search_resources')}
						onkeydown={(event) => {
							if (event.key === 'Escape' && appQuery) {
								event.stopPropagation();
								appQuery = '';
							}
						}} />
					{#if appQuery}
						<InputGroup.Addon align="inline-end">
							<InputGroup.Button size="icon-xs" aria-label={t('projects.common.clear')}
								onclick={() => (appQuery = '')}><XIcon class="size-3.5" /></InputGroup.Button>
						</InputGroup.Addon>
					{/if}
				</InputGroup.Root>
				<div class="flex flex-wrap items-center gap-2">
					<Button variant="outline" size="sm" aria-pressed={selectMode} onclick={() => (selectMode = !selectMode)}>
						{t('projects.environment.select_multiple')}
					</Button>
					{#if selectMode}
						<Button variant="ghost" size="sm" onclick={toggleSelectAll}>
							{allSelected ? t('projects.common.clear') : t('projects.environment.select_all')}
						</Button>
						<span class="text-xs text-muted-foreground">{t('projects.environment.selected', { count: selectedIds.size })}</span>
					{/if}
				</div>
			</div>
			{#if selectMode}
				<div class="flex flex-wrap items-center gap-2">
					{#if canDeployApps}
						<Button variant="outline" size="sm" disabled={selectedIds.size === 0 || bulkBusy} onclick={() => runApplicationAction('start')}>
							<PlayIcon />{t('projects.environment.start')}
						</Button>
						<Button variant="outline" size="sm" disabled={selectedIds.size === 0 || bulkBusy} onclick={() => runApplicationAction('stop')}>
							<SquareIcon />{t('projects.environment.stop')}
						</Button>
						<Button variant="outline" size="sm" disabled={selectedIds.size === 0 || bulkBusy} onclick={() => runApplicationAction('redeploy')}>
							<RotateCwIcon />{t('projects.environment.redeploy')}
						</Button>
					{/if}
					{#if canDeleteApps}
						<Button variant="outline" size="sm" class="text-destructive hover:text-destructive"
							disabled={selectedIds.size === 0 || bulkBusy} onclick={() => (bulkDeleteDialogOpen = true)}>
							<Trash2Icon />{t('projects.common.delete')}
						</Button>
					{/if}
				</div>
			{/if}
			{#if visibleApplications.length === 0}
				<p class="rounded-lg border p-6 text-sm text-muted-foreground">
					{t('projects.environment.no_applications_match', { query: appQuery.trim() })}
				</p>
			{:else}
				{#snippet applicationCard(application: ApplicationDto, appIndex: number)}
					{@const selected = selectMode && selectedIds.has(application.id)}
					<article
						data-app-index={appIndex}
						class="lp-lifted group relative overflow-hidden rounded-2xl bg-card ring-1 ring-foreground/8 transition-[background-color,box-shadow] hover:bg-accent/30 hover:ring-primary/40"
						class:ring-2={selected}
						class:ring-inset={selected}
						class:ring-primary={selected}>
						<a
							class="absolute inset-0 rounded-2xl outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2"
							class:pointer-events-none={selectMode}
							href={applicationHref(application.id)}
							aria-label={t('projects.environment.open_application_aria', {
								name: application.name,
							})}
							tabindex={selectMode ? -1 : 0}></a>
						{#if selectMode}
							<button
								type="button"
								class="absolute inset-0 z-10 rounded-2xl outline-none focus-visible:ring-2 focus-visible:ring-ring"
								aria-pressed={selectedIds.has(application.id)}
								aria-label={t('projects.environment.select_application_named', {
									name: application.name,
								})}
								onclick={() => toggleSelected(application.id)}
								onmouseenter={(event) => paintEnter(event, application.id)}></button>
							<div class="absolute right-3 top-3 z-20 rounded-md bg-card/80 backdrop-blur-sm">
								<SoftCheckbox
									checked={selectedIds.has(application.id)}
									onCheckedChange={(value) => setSelected(application.id, value === true)}
									aria-label={t('projects.environment.select_application_named', {
										name: application.name,
									})} />
							</div>
						{/if}
						<div class="flex items-start gap-3 p-4">
							<div class="bg-muted flex size-10 shrink-0 items-center justify-center rounded-lg">
								{@render resourceIcon(application)}
							</div>
							<div class="min-w-0 flex-1">
								<div class="flex min-w-0 items-center gap-2">
									<h3 class="truncate font-semibold">{application.name}</h3>
									{#if application.preview_number}
										<span
											class={`shrink-0 rounded-full px-2 py-0.5 text-[11px] font-medium ${toneClass('warn')}`}
											>{t('projects.previews.badge', { number: application.preview_number })}</span>
									{/if}
									{#if templateUpdates[application.id]}
										<span
											class={`shrink-0 rounded-full px-2 py-0.5 text-[11px] font-medium ${toneClass('info')}`}
											title={t('projects.catalog_update.title', {
												version: templateUpdates[application.id],
											})}>{t('projects.catalog_update.badge')}</span>
									{/if}
								</div>
								<p class="mt-1 line-clamp-2 min-h-10 text-sm text-muted-foreground">
									{application.description || t('projects.projects.no_description')}
								</p>
							</div>
						</div>
						{#if sparklines}
							{@const requests = sparklines.applications[application.id] ?? []}
							{@const hovered =
								hoveredRequests?.id === application.id ? hoveredRequests.index : null}
							<!-- relative: lift above the card's stretched link so the chart gets hover -->
							<div class="relative flex flex-col gap-1.5 px-4 pb-3">
								<CellChart
									values={requests}
									cols={48}
									rows={6}
									tone="muted"
									onhover={(index) =>
										(hoveredRequests = index === null ? null : { id: application.id, index })}
									ariaLabel={t('projects.environment.requests_24h')} />
								<span class="flex items-center justify-between text-[11px] text-muted-foreground">
									{#if hovered !== null}
										<span class="font-mono">{sparklineTime(sparklines, i18n.locale)(hovered)}</span>
										<b class="font-mono font-medium text-foreground tabular-nums"
											>{t('analytics.panel.requests_count', { count: requests[hovered] ?? 0 })}</b>
									{:else}
										{t('projects.environment.requests_24h')}
										<span class="tabular-nums"
											>{compactNumber(
												requests.reduce((a, b) => a + b, 0),
												i18n.locale,
											)}</span>
									{/if}
								</span>
							</div>
						{/if}
						<div class="lp-groove-t flex items-center justify-between gap-2 px-4 py-3">
							<div class="flex min-w-0 items-center gap-2">
								{#if application.server}
									<ServerMark server={application.server} />
								{:else if application.server_group}
									<ServerGroupMark group={application.server_group} />
								{/if}
								{@render resourceStatus(application)}
							</div>
							{#if !selectMode}
								<div class="relative">{@render resourceMenu(application)}</div>
							{/if}
						</div>
					</article>
				{/snippet}

				{#if regularApplications.length > 0}
					<div class="grid gap-4 sm:grid-cols-2 xl:grid-cols-3">
						{#each regularApplications as application, appIndex (application.id)}
							{@render applicationCard(application, appIndex)}
						{/each}
					</div>
				{/if}
				{#if databaseApplications.length > 0}
					<div class="mt-8 flex items-center gap-2">
						<DatabaseIcon class="size-4" />
						<h2 class="text-sm font-semibold tracking-tight">
							{t('projects.environment.databases')}
						</h2>
					</div>
					<div class="mt-3 grid gap-4 sm:grid-cols-2 xl:grid-cols-3">
						{#each databaseApplications as application, appIndex (application.id)}
							{@render applicationCard(application, regularApplications.length + appIndex)}
						{/each}
					</div>
				{/if}
			{/if}
		{/if}
	{/if}
</div>

{#if networkApplication && organizationId && environment}
	{@const currentEnvironment = environment}
	{#key networkApplication.id}
		<EnvironmentNetworkDialog
			{organizationId} {projectId} environmentId={currentEnvironment.id}
			applicationId={networkApplication.id} name={networkApplication.name}
			href={applicationHref(networkApplication.id)}
			onClose={() => (networkApplication = null)}
			onChange={() => void refreshOverview(currentEnvironment)} />
	{/key}
{/if}

{#if detail}
	<ProjectFormDialog
		bind:open={projectDialogOpen}
		project={detail.project}
		onsave={handleSaveProject}
		onUploadIcon={handleUploadProjectIcon} />
{/if}
<EnvironmentFormDialog
	bind:open={environmentDialogOpen}
	environment={editingEnvironment}
	onSubmit={handleSaveEnvironment} />
<ApplicationFormDialog
	bind:open={applicationDialogOpen}
	application={editingApplication}
	servers={readyServers}
	{organizationId}
	initialCreateMode={applicationCreateMode}
	onSubmit={handleSaveApplication}
	onUploadIcon={handleUploadApplicationIcon}
	onCreateFromTemplate={handleCreateCatalogTemplate} />
{#if organizationId && environment}
	<DatabaseTemplateDialog
		bind:open={databaseTemplateDialogOpen}
		{organizationId}
		{projectId}
		environmentId={environment.id}
		servers={readyServers}
		onPostgresCreated={handlePostgresCreated}
		onMariaDbCreated={handleMariaDbCreated}
		onDragonflyDbCreated={handleDragonflyDbCreated}
		onKeyDbCreated={handleKeyDbCreated}
		onSqlServerCreated={handleSqlServerCreated}
		onMongoDbCreated={handleMongoDbCreated}
		onClickHouseCreated={handleClickHouseCreated} />
{/if}
<DeleteResourceDialog
	bind:open={deleteDialogOpen}
	resourceName={deleteTarget?.name ?? ''}
	resourceType={deleteTarget?.type ?? 'project'}
	cascadeDescription={deleteCascadeDescription()}
	ondelete={handleDelete} />
<DeleteResourceDialog
	bind:open={bulkDeleteDialogOpen}
	resourceName={t(
		`projects.environment.bulk_delete_name_${selectedIds.size === 1 ? 'one' : 'many'}`,
		{ count: selectedIds.size },
	)}
	resourceType="application"
	cascadeDescription={t('projects.environment.bulk_cascade')}
	ondelete={handleBulkDelete} />

{#if organizationId && accessOpen}
	<Dialog.Root bind:open={accessOpen}>
		<Dialog.Content class="flex flex-col gap-0 overflow-y-hidden p-0 sm:max-w-2xl">
			<Dialog.Header class="border-b p-6 pr-14">
				<Dialog.Title>{t('organizations.access.access')}</Dialog.Title>
				<Dialog.Description>{t('organizations.access.dialog_hint')}</Dialog.Description>
			</Dialog.Header>
			<div class="min-h-0 flex-1 overflow-y-auto p-6 space-y-8">
				<AccessPanel {organizationId} scopeType="project" scopeId={projectId} />
				{#if environment}
					{#key environment.id}
						<AccessPanel
							{organizationId}
							scopeType="environment"
							scopeId={environment.id}
							{projectId} />
					{/key}
				{/if}
			</div>
		</Dialog.Content>
	</Dialog.Root>
{/if}
