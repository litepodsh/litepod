<script lang="ts">
	import { getErrorMessage } from '#lib/utils/error-message.js';
	import { brandedTitle } from '#lib/ee/branding/branding.svelte.js';
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import ArrowUpRightIcon from '@lucide/svelte/icons/arrow-up-right';
	import RefreshCwIcon from '@lucide/svelte/icons/refresh-cw';
	import RocketIcon from '@lucide/svelte/icons/rocket';
	import { Button } from '#lib/components/ui/button/index.js';
	import SkeletonRows from '#lib/components/custom/skeleton-rows.svelte';
	import DeploymentList from '#lib/components/deployments/deployment-list.svelte';
	import DeploymentLogViewer from '#lib/components/projects/deployment-log-viewer.svelte';
	import {
		cancelDeploymentQueueJob,
		getDeploymentRun,
		listDeploymentQueue,
		streamDeploymentQueueEvents,
		type DeploymentJobDto,
		type DeploymentQueueEvent,
		type DeploymentRunDetailDto,
	} from '#lib/clients/project-client.js';
	import { allowed } from '#lib/state/permissions.svelte.js';
	import { applicationHref } from '#lib/utils/organization-apps.js';
	import { queueEventAction } from '#lib/utils/deployment-queue-events.js';
	import { isActiveDeployment } from '#lib/utils/deployment-run-presentation.js';
	import { runSteps } from '#lib/utils/deployment-steps.js';
	import { toast, toastError } from '#lib/utils/toast.js';
	import { t } from '#lib/i18n/index.svelte.js';

	const organizationId = $derived(page.params.id!);
	let jobs = $state<DeploymentJobDto[]>([]);
	let loading = $state(true);
	let loadError = $state('');
	let selected = $state<string | null>(null);
	const selectedJob = $derived(jobs.find((job) => job.id === selected));
	let selectedRun = $state<DeploymentRunDetailDto | null>(null);
	let outputError = $state('');
	let canceling = $state<string | null>(null);
	let streamState = $state<'live' | 'reconnecting' | 'error'>('reconnecting');
	let queueEvents: EventSource | null = null;
	let queueGeneration = 0;
	let outputGeneration = 0;

	async function loadQueue(org: string) {
		const generation = ++queueGeneration;
		try {
			const next = await listDeploymentQueue(org);
			if (generation !== queueGeneration) return;
			jobs = next;
			loadError = '';
		} catch (error) {
			if (generation === queueGeneration)
				loadError = getErrorMessage(error, t('organizations.queue.load_failed'));
		} finally {
			if (generation === queueGeneration) loading = false;
		}
	}

	$effect(() => {
		jobs = [];
		loading = true;
		selected = null;
		selectedRun = null;
		loadError = '';
		canceling = null;
		void loadQueue(organizationId);
	});

	async function loadOutput(job: DeploymentJobDto) {
		const generation = ++outputGeneration;
		outputError = '';
		try {
			const detail = await getDeploymentRun(
				job.organization_id,
				job.project_id,
				job.environment_id,
				job.application_id,
				job.run_id,
			);
			if (selected !== job.id || generation !== outputGeneration) return;
			selectedRun = detail;
		} catch (error) {
			if (selected === job.id && generation === outputGeneration)
				outputError = getErrorMessage(error, t('organizations.queue.output_load_failed'));
		}
	}

	function selectJob(id: string) {
		selected = selected === id ? null : id;
		selectedRun = null;
		outputError = '';
		if (selectedJob) void loadOutput(selectedJob);
	}

	function refresh() {
		loading = true;
		void loadQueue(organizationId);
		if (selectedJob) void loadOutput(selectedJob);
	}

	async function cancel(job: DeploymentJobDto) {
		canceling = job.id;
		try {
			const updated = await cancelDeploymentQueueJob(job.id);
			jobs = jobs.map((item) => (item.id === updated.id ? updated : item));
			toast.success(t('organizations.queue.cancel_requested'));
		} catch (error) {
			toastError(error, t('organizations.queue.cancel_failed'));
		} finally {
			canceling = null;
		}
	}

	function handleEvent(message: Event) {
		const event = JSON.parse((message as MessageEvent).data) as DeploymentQueueEvent;
		if (event.kind === 'terminal' || event.kind === 'status' || event.kind === 'resync')
			void loadQueue(organizationId);
		const action = queueEventAction(event, {
			activeJobId: selected,
			livePaused: false,
			run: selectedRun,
			now: Date.now(),
		});
		if (action.type === 'append' && selectedRun) {
			selectedRun.logs = [...selectedRun.logs, action.log].slice(-1000);
		} else if (action.type === 'steps' && selectedRun) {
			selectedRun.steps = action.steps;
		} else if ((action.type === 'terminal' || action.type === 'resync') && selectedJob) {
			void loadOutput(selectedJob);
		}
	}

	function connectStream() {
		queueEvents?.close();
		streamState = 'reconnecting';
		const events = streamDeploymentQueueEvents();
		queueEvents = events;
		let retries = 0;
		for (const kind of ['status', 'terminal', 'resync', 'steps', 'log'])
			events.addEventListener(kind, handleEvent);
		events.onopen = () => {
			retries = 0;
			streamState = 'live';
			refresh();
		};
		events.onerror = () => {
			if (events.readyState === EventSource.CLOSED || ++retries >= 3) {
				events.close();
				streamState = 'error';
			} else streamState = 'reconnecting';
		};
	}
	onMount(() => {
		connectStream();
		return () => queueEvents?.close();
	});
</script>

<svelte:head>
	<title>{brandedTitle(t('organizations.queue.title'))}</title>
</svelte:head>

<div class="flex min-w-0 flex-col gap-4 px-4 py-5 sm:px-6">
	<header class="flex flex-wrap items-center justify-between gap-3">
		<div class="flex flex-wrap items-center gap-3">
			<h1 class="text-xl font-semibold tracking-tight">{t('organizations.queue.title')}</h1>
			<span role="status" class="inline-flex items-center gap-1.5 text-xs text-muted-foreground">
				<span class="size-1.5 rounded-full {streamState === 'live' ? 'bg-success' : 'bg-warning'}"
				></span>
				{streamState === 'live'
					? t('organizations.queue.live')
					: streamState === 'error'
						? t('organizations.queue.connection_lost')
						: t('organizations.queue.reconnecting')}
			</span>
		</div>
		<div class="flex flex-wrap gap-2">
			{#if streamState === 'error'}
				<Button size="sm" onclick={connectStream}>{t('organizations.queue.reconnect')}</Button>
			{/if}
			<Button variant="outline" size="sm" onclick={refresh} disabled={loading}>
				<RefreshCwIcon class={loading ? 'motion-safe:animate-spin' : ''} />{t(
					'organizations.common.refresh',
				)}
			</Button>
		</div>
	</header>
	{#if loadError}
		<p role="alert" class="rounded-xl border border-destructive/30 p-4 text-sm text-destructive">
			{loadError}
		</p>
	{/if}
	{#if loading && !jobs.length}
		<SkeletonRows rows={5} height="h-16" label={t('organizations.queue.loading')} />
	{:else if jobs.length}
		{#key organizationId}
			<DeploymentList rows={jobs} selectedId={selected} onSelect={selectJob}>
				{#if selectedJob}
					{@const job = selectedJob}
					<div class="flex flex-wrap items-center justify-between gap-2 px-2 py-3 text-xs">
						<a
							class="inline-flex items-center gap-1 font-medium hover:underline"
							href={applicationHref(job.project_id, job.environment_id, job.application_id) +
								'?tab=deployment&run=' +
								encodeURIComponent(job.run_id)}>
							{t('organizations.queue.open_app')}
							<ArrowUpRightIcon class="size-3.5" />
						</a>
						{#if job.status === 'queued'}
							<span class="text-muted-foreground"
								>{job.waiting_for_memory
									? t('organizations.queue.waiting_memory')
									: t('organizations.queue.waiting_slot')}</span>
						{/if}
						{#if isActiveDeployment(job.status) && allowed( 'app.deploy', { projectId: job.project_id, environmentId: job.environment_id } )}
							<Button
								variant="outline"
								size="sm"
								class="text-destructive hover:text-destructive"
								onclick={() => cancel(job)}
								disabled={canceling !== null || job.cancel_requested}>
								{canceling === job.id || job.cancel_requested
									? t('organizations.queue.canceling')
									: t('organizations.queue.cancel_deploy')}
							</Button>
						{/if}
					</div>
					{#if outputError}
						<div
							role="alert"
							class="flex flex-wrap items-center gap-3 p-3 text-sm text-destructive">
							{outputError}
							<Button size="sm" variant="outline" onclick={() => loadOutput(job)}
								>{t('common.home.retry')}</Button>
						</div>
					{/if}
					{#if selectedRun}
						{@const bar = runSteps(selectedRun, job.status)}
						<DeploymentLogViewer
							logs={selectedRun.logs}
							label={t('organizations.queue.output')}
							title={job.commit_message || job.application_name}
							subtitle={[job.run_id, job.build_method, job.builder_container_name]
								.filter(Boolean)
								.join(' · ')}
							steps={bar.steps}
							stepsPreview={bar.preview}
							showLineNumbers={false}
							error={job.sanitized_error || selectedRun.last_error}>
							{#snippet empty()}
								{isActiveDeployment(job.status)
									? t('organizations.queue.waiting_output')
									: t('organizations.queue.no_logs')}
							{/snippet}
						</DeploymentLogViewer>
						{#if selectedRun.truncated}<p class="mt-2 text-xs text-muted-foreground">
								{t('projects.application_deployment.truncated_note')}
							</p>{/if}
					{:else if !outputError}
						<SkeletonRows rows={3} height="h-10" label={t('organizations.queue.loading_output')} />
					{/if}
				{/if}
			</DeploymentList>
		{/key}
	{:else if !loadError}
		<section
			class="flex flex-col items-center gap-2 rounded-xl border border-dashed p-10 text-center text-sm text-muted-foreground">
			<RocketIcon class="size-5" aria-hidden="true" />
			<h2 class="font-medium text-foreground">{t('organizations.queue.empty')}</h2>
			<p>{t('organizations.queue.empty_hint')}</p>
		</section>
	{/if}
</div>
