<script lang="ts">
	import { allowedHere } from '#lib/state/permissions.svelte.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as AlertDialog from '#lib/components/ui/alert-dialog/index.js';
	import DeleteConfirmControl from '#lib/components/custom/delete-confirm-control.svelte';
	import DeploymentList from '#lib/components/deployments/deployment-list.svelte';
	import SkeletonRows from '#lib/components/custom/skeleton-rows.svelte';
	import * as DropdownMenu from '#lib/components/ui/dropdown-menu/index.js';
	import EllipsisIcon from '@lucide/svelte/icons/ellipsis';
	import DeploymentLogViewer, {
		LOG_BUTTON,
	} from '#lib/components/projects/deployment-log-viewer.svelte';
	import { runSteps } from '#lib/utils/deployment-steps.js';
	import DeploymentReplicaLogs from '#lib/components/projects/deployment-replica-logs.svelte';
	import DeleteResourceDialog from '#lib/components/projects/delete-resource-dialog.svelte';
	import OctagonXIcon from '@lucide/svelte/icons/octagon-x';
	import RefreshCwIcon from '@lucide/svelte/icons/refresh-cw';
	import Trash2Icon from '@lucide/svelte/icons/trash-2';
	import RocketIcon from '@lucide/svelte/icons/rocket';
	import Undo2Icon from '@lucide/svelte/icons/undo-2';
	import {
		cancelDeploymentQueueJob,
		type DeploymentRunDetailDto,
		type DeploymentRunDto,
	} from '#lib/clients/project-client.js';
	import { toast } from '#lib/utils/toast.js';
	import { t } from '#lib/i18n/index.svelte.js';
	import {
		deploymentActionLabel,
		isActiveDeployment,
	} from '#lib/utils/deployment-run-presentation.js';

	let {
		runs = [],
		selected = null,
		liveStatus = null,
		liveRunId = null,
		pendingId = null,
		streamState = 'idle',
		applicationName = '',
		onSelect,
		onDeleteRun,
		onDeleteAll,
		onRefresh,
		onRedeploy,
		onRollback,
		refreshing = false,
		livePaused = false,
		onToggleLive,
		onRetryStream,
		onAskAssistant,
		onRetryReplica,
	}: {
		runs: DeploymentRunDto[];
		selected: DeploymentRunDetailDto | null;
		liveStatus?: string | null;
		liveRunId?: string | null;
		pendingId?: string | null;
		streamState?: 'idle' | 'live' | 'reconnecting' | 'error';
		applicationName?: string;
		onSelect: (id: string) => void;
		onDeleteRun: (runId: string) => Promise<void>;
		onDeleteAll: () => Promise<void>;
		onRefresh: () => void | Promise<void>;
		onRedeploy: () => void;
		onRollback: (runId: string) => Promise<void>;
		refreshing?: boolean;
		livePaused?: boolean;
		onToggleLive: () => void | Promise<void>;
		onRetryStream?: () => void | Promise<void>;
		/** Given the rendered log text. Omitted when the assistant is off. */
		onAskAssistant?: (text: string) => void;
		/** Re-deploys one server of a group-targeted application. */
		onRetryReplica?: (serverId: string) => Promise<void>;
	} = $props();

	const rows = $derived(
		runs.map((run) => {
			const detail = selected?.id === run.id ? selected : run;
			return liveRunId === run.id && liveStatus ? { ...detail, status: liveStatus } : detail;
		}),
	);
	const currentRunId = $derived(rows.find((run) => run.status === 'succeeded')?.id);
	const shortSha = (sha: string) => sha.slice(0, 7);
	const headline = (run: DeploymentRunDto) =>
		run.commit_message?.trim() ||
		deploymentActionLabel(run.triggered_by) + ' · ' + run.build_method;
	const displayedStatus = $derived(
		selected?.id === liveRunId && liveStatus ? liveStatus : (selected?.status ?? ''),
	);
	const isDeploying = $derived(isActiveDeployment(displayedStatus));
	let stepBar = $derived(selected ? runSteps(selected, displayedStatus) : null);
	let selectedRun = $derived(runs.find((run) => run.id === selected?.id) ?? null);
	let canceling = $state(false);
	let deleteAllOpen = $state(false);
	let deleteRunDialogOpen = $state(false);
	let deleteRunTarget = $state<DeploymentRunDto | null>(null);
	let rollbackDialogOpen = $state(false);
	let rollbackTarget = $state<DeploymentRunDto | null>(null);
	let rollingBack = $state(false);

	async function handleRollback() {
		if (!rollbackTarget) return;
		rollingBack = true;
		try {
			await onRollback(rollbackTarget.id);
		} catch (error) {
			toast.error(
				error instanceof Error
					? error.message
					: t('projects.application_deployment.rollback_failed_toast'),
			);
		} finally {
			rollingBack = false;
			rollbackDialogOpen = false;
			rollbackTarget = null;
		}
	}

	async function stopRun() {
		if (!selected?.job_id) return;
		canceling = true;
		try {
			await cancelDeploymentQueueJob(selected.job_id);
			toast.success(t('projects.application_deployment.cancel_requested_toast'));
		} catch (error) {
			toast.error(
				error instanceof Error
					? error.message
					: t('projects.application_deployment.cancel_failed_toast'),
			);
		} finally {
			canceling = false;
		}
	}

	async function handleDeleteRun() {
		if (!deleteRunTarget) return;
		await onDeleteRun(deleteRunTarget.id);
		toast.success(t('projects.application_deployment.run_deleted_toast'));
	}

	async function handleDeleteAll() {
		await onDeleteAll();
		toast.success(t('projects.application_deployment.history_cleared_toast'));
	}
</script>

<section class="grid min-w-0 gap-3">
	<header class="flex flex-wrap items-center justify-between gap-2">
		<h2 class="text-base font-semibold tracking-tight">
			{t('projects.application_deployment.title')}
		</h2>
		<div class="flex items-center gap-2">
			<Button size="sm" variant="outline" disabled={refreshing} onclick={() => void onRefresh()}>
				<RefreshCwIcon class={refreshing ? 'motion-safe:animate-spin' : ''} />
				{t('projects.application_general.refresh')}
			</Button>
			{#if runs.length && allowedHere('app.update')}
				<DropdownMenu.Root>
					<DropdownMenu.Trigger>
						{#snippet child({ props })}
							<Button
								{...props}
								variant="ghost"
								size="icon-sm"
								aria-label={t('projects.common.actions_for', {
									name: t('projects.application_deployment.title'),
								})}>
								<EllipsisIcon />
							</Button>
						{/snippet}
					</DropdownMenu.Trigger>
					<DropdownMenu.Content align="end">
						<DropdownMenu.Item variant="destructive" onSelect={() => (deleteAllOpen = true)}>
							<Trash2Icon />{t('projects.application_deployment.clear_history')}
						</DropdownMenu.Item>
					</DropdownMenu.Content>
				</DropdownMenu.Root>
			{/if}
		</div>
	</header>
	{#if streamState === 'error' || streamState === 'reconnecting'}
		<div role="status" class="flex flex-wrap items-center gap-2 text-sm text-warning">
			{#if streamState === 'error'}
				{t('projects.application_deployment.lost_connection')}
				<Button size="sm" variant="outline" onclick={() => void onRetryStream?.()}
					>{t('projects.application_deployment.reconnect')}</Button>
			{:else}
				{t('projects.application_deployment.reconnecting_output')}
			{/if}
		</div>
	{/if}
	{#if !runs.length && refreshing}
		<SkeletonRows rows={4} height="h-16" label={t('organizations.queue.loading')} />
	{:else if !runs.length}
		<div
			class="flex flex-col items-center gap-2 rounded-xl border border-dashed p-8 text-center text-sm text-muted-foreground">
			<RocketIcon class="size-5" aria-hidden="true" />
			<p class="font-medium text-foreground">{t('projects.application_deployment.empty')}</p>
			<p>{t('projects.application_deployment.empty_hint')}</p>
		</div>
	{:else}
		<DeploymentList
			{rows}
			selectedId={pendingId ?? selected?.id ?? null}
			currentId={currentRunId}
			{onSelect}>
			{#if pendingId && selected?.id !== pendingId}
				<SkeletonRows rows={3} height="h-10" label={t('organizations.queue.loading_output')} />
			{:else if selected && selectedRun}
				{#key selected.id}
					{#if selected.replicas.length}
						<div class="flex flex-wrap items-center justify-between gap-2 py-3">
							<span class="truncate font-mono text-xs text-muted-foreground">{selected.id}</span>
							<div class="flex flex-wrap gap-2">{@render runActions(selectedRun)}</div>
						</div>
						<DeploymentReplicaLogs
							replicas={selected.replicas}
							logs={selected.logs}
							onRetry={isDeploying ? undefined : onRetryReplica}
							{onRefresh}
							{livePaused}
							onToggleLive={isDeploying ? onToggleLive : undefined}
							{onAskAssistant} />
					{:else}
						<DeploymentLogViewer
							logs={selected.logs}
							label={t('projects.application_deployment.deployment_output_label')}
							title={headline(selectedRun)}
							subtitle={[selected.id, selected.build_method, selected.branch]
								.filter(Boolean)
								.join(' · ')}
							error={selected.last_error}
							steps={stepBar?.steps}
							stepsPreview={stepBar?.preview}
							showLineNumbers={false}
							{livePaused}
							onToggleLive={isDeploying ? onToggleLive : undefined}
							{onAskAssistant}>
							{#snippet actions()}{@render runActions(selectedRun)}{/snippet}
							{#snippet empty()}
								{displayedStatus === 'queued'
									? t('organizations.queue.waiting_slot')
									: isDeploying
										? t('projects.application_deployment.waiting_output')
										: t('organizations.queue.no_logs')}
							{/snippet}
						</DeploymentLogViewer>
					{/if}
					{#if selected.truncated}
						<p class="mt-2 text-xs text-muted-foreground">
							{t('projects.application_deployment.truncated_note')}
						</p>
					{/if}
				{/key}
			{/if}
		</DeploymentList>
	{/if}
</section>

{#snippet runActions(run: DeploymentRunDto)}
	{#if isDeploying}
		{#if selected?.job_id && allowedHere('app.deploy')}
			<Button
				size="sm"
				variant="ghost"
				class="{LOG_BUTTON} text-destructive hover:text-destructive"
				onclick={stopRun}
				disabled={canceling || displayedStatus === 'cancel_requested'}>
				<OctagonXIcon />{canceling || displayedStatus === 'cancel_requested'
					? t('organizations.queue.canceling')
					: t('organizations.queue.cancel_deploy')}
			</Button>
		{/if}
	{:else}
		{#if allowedHere('app.deploy')}
			{#if run.id === runs[0]?.id}
				<Button size="sm" variant="ghost" class={LOG_BUTTON} onclick={onRedeploy}>
					<RocketIcon />{t('projects.environment.redeploy')}
				</Button>
			{:else}
				<Button
					size="sm"
					variant="ghost"
					class={LOG_BUTTON}
					onclick={() => {
						rollbackTarget = run;
						rollbackDialogOpen = true;
					}}>
					<Undo2Icon />{t('projects.application_deployment.roll_back_to')}
				</Button>
			{/if}
		{/if}
		{#if allowedHere('app.update')}
			<Button
				size="sm"
				variant="ghost"
				class="{LOG_BUTTON} hover:text-destructive"
				onclick={() => {
					deleteRunTarget = run;
					deleteRunDialogOpen = true;
				}}
				title={t('projects.application_deployment.delete_run_aria')}
				aria-label={t('projects.application_deployment.delete_run_aria')}><Trash2Icon /></Button>
		{/if}
	{/if}
{/snippet}

<DeleteResourceDialog
	bind:open={deleteAllOpen}
	resourceName={t('projects.application_deployment.resource_type_history')}
	resourceType={t('projects.application_deployment.resource_type_history')}
	cascadeDescription={t('projects.application_deployment.delete_all_cascade', {
		count: runs.length,
	})}
	ondelete={handleDeleteAll} />
<DeleteResourceDialog
	bind:open={deleteRunDialogOpen}
	resourceName={deleteRunTarget?.id ?? ''}
	resourceType={t('projects.application_deployment.resource_type_run')}
	ondelete={handleDeleteRun} />

<AlertDialog.Root bind:open={rollbackDialogOpen}>
	<AlertDialog.Content>
		<AlertDialog.Header>
			<AlertDialog.Title>{t('projects.application_deployment.rollback_title')}</AlertDialog.Title>
			<AlertDialog.Description>
				{t('projects.application_deployment.rollback_desc_1')}
				<span class="font-mono">{rollbackTarget?.id.slice(0, 8)}</span
				>{#if rollbackTarget?.commit_sha}
					({t('projects.application_deployment.commit')}
					<span class="font-mono">{shortSha(rollbackTarget.commit_sha)}</span>){/if}{t(
					'projects.application_deployment.rollback_desc_2',
					{ name: applicationName },
				)}
			</AlertDialog.Description>
		</AlertDialog.Header>
		<AlertDialog.Footer>
			<AlertDialog.Cancel disabled={rollingBack}
				>{t('projects.projects.cancel')}</AlertDialog.Cancel>
			<DeleteConfirmControl
				label={t('projects.application_deployment.rollback_confirm')}
				pendingLabel={t('projects.application_deployment.rollback_pending')}
				variant="primary"
				icon={Undo2Icon}
				disabled={rollingBack}
				onconfirm={handleRollback} />
		</AlertDialog.Footer>
	</AlertDialog.Content>
</AlertDialog.Root>
