<script lang="ts">
	import type { Snippet } from 'svelte';
	import { tick } from 'svelte';
	import ChevronRightIcon from '@lucide/svelte/icons/chevron-right';
	import GitBranchIcon from '@lucide/svelte/icons/git-branch';
	import SearchIcon from '@lucide/svelte/icons/search';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import * as NativeSelect from '#lib/components/ui/native-select/index.js';
	import DeploymentAuthor from '#lib/components/projects/deployment-author.svelte';
	import RunStatusPill from './run-status-pill.svelte';
	import LiveTimer from '#lib/components/live-timer.svelte';
	import type { DeploymentJobDto, DeploymentRunDto } from '#lib/clients/project-client.js';
	import {
		deploymentActionLabel,
		isActiveDeployment,
	} from '#lib/utils/deployment-run-presentation.js';
	import { formatDuration } from '#lib/utils/format-duration.js';
	import { relativeTime } from '#lib/utils/relative-time.js';
	import { i18n, t } from '#lib/i18n/index.svelte.js';

	type Row = DeploymentJobDto | DeploymentRunDto;
	let {
		rows,
		selectedId,
		currentId,
		onSelect,
		children,
	}: {
		rows: Row[];
		selectedId: string | null;
		currentId?: string;
		onSelect: (id: string) => void | Promise<void>;
		children: Snippet;
	} = $props();

	let query = $state('');
	let filter = $state('all');
	const organization = $derived(!!rows[0] && 'application_id' in rows[0]);
	const searchLabel = $derived(
		organization ? t('organizations.queue.search') : t('organizations.queue.search_run'),
	);
	const matching = $derived.by(() => {
		const needle = query.trim().toLocaleLowerCase();
		if (!needle) return rows;
		return rows.filter((row) =>
			[
				row.id,
				row.branch,
				row.commit_sha,
				row.commit_message,
				row.build_method,
				row.actor?.name,
				row.actor?.email,
				row.commit_author_email,
				row.commit_author_name,
				...('application_id' in row ? [row.application_name, row.project_name, row.run_id] : []),
			].some((value) => value?.toLocaleLowerCase().includes(needle)),
		);
	});
	const group = (row: Row) =>
		row.status !== 'queued' && isActiveDeployment(row.status) ? 'active' : row.status;
	const filters = $derived(
		['all', 'active', 'queued', 'failed', 'succeeded', 'canceled'].map((value) => ({
			value,
			label: t(`organizations.queue.filter_${value}`),
			count:
				value === 'all' ? matching.length : matching.filter((row) => group(row) === value).length,
		})),
	);
	const visible = $derived(
		filter === 'all' ? matching : matching.filter((row) => group(row) === filter),
	);

	async function select(button: HTMLButtonElement, id: string) {
		await onSelect(id);
		await tick();
		// Collapsing a long log above this row can pull it behind the sticky header.
		if (button.isConnected && button.getBoundingClientRect().top < 120)
			button.scrollIntoView?.({ block: 'start' });
	}
</script>

<div class="@container min-w-0">
	<div class="mb-3 flex flex-wrap items-center justify-between gap-3">
		<div
			role="group"
			aria-label={t('organizations.queue.filter_label')}
			class="hidden flex-wrap gap-x-4 @3xl:flex">
			{#each filters as item (item.value)}
				<button
					type="button"
					aria-pressed={filter === item.value}
					class="flex min-h-10 items-center gap-1.5 border-b-2 border-transparent text-[13px] font-medium text-muted-foreground hover:text-foreground aria-pressed:border-primary aria-pressed:text-foreground"
					onclick={() => (filter = item.value)}>
					{item.label}
					<span
						class="text-xs tabular-nums {item.value === 'failed' && item.count
							? 'text-destructive'
							: 'text-muted-foreground'}">{item.count}</span>
				</button>
			{/each}
		</div>
		<NativeSelect.Root
			class="max-w-full @3xl:hidden"
			bind:value={filter}
			aria-label={t('organizations.queue.filter_label')}>
			{#each filters as item (item.value)}
				<option value={item.value}>{item.label} ({item.count})</option>
			{/each}
		</NativeSelect.Root>
		<label class="relative min-w-0 flex-1 basis-64 @3xl:max-w-xs">
			<SearchIcon
				class="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground" />
			<Input
				type="search"
				bind:value={query}
				placeholder={searchLabel}
				aria-label={searchLabel}
				class="pl-9 text-sm" />
		</label>
	</div>

	<div class="overflow-hidden rounded-xl border bg-card" class:organization>
		{#if visible.length}
			<div
				class="line hidden border-b px-4 py-2.5 text-xs text-muted-foreground @2xl:grid"
				aria-hidden="true">
				<span></span>
				{#if organization}<span>{t('organizations.queue.col_app')}</span>{/if}
				<span>{t('organizations.queue.col_source')}</span>
				<span>{t('organizations.queue.col_status')}</span>
				<span>{t('organizations.queue.col_time')}</span>
				<span>{t('organizations.queue.col_when')}</span>
			</div>
			<ol class="divide-y">
				{#each visible as row (row.id)}
					{@const job = 'queued_at' in row ? row : null}
					{@const run = 'queued_at' in row ? null : row}
					{@const status =
						job?.cancel_requested && isActiveDeployment(job.status)
							? 'cancel_requested'
							: row.status}
					{@const queuedAt = 'queued_at' in row ? row.queued_at : row.started_at}
					{@const start = 'queued_at' in row ? row.started_at : row.execution_started_at}
					{@const endWait = start ?? row.finished_at}
					{@const wait = job && endWait != null ? Math.max(0, endWait - queuedAt) : run?.queue_ms}
					{@const expanded = selectedId === row.id}
					{@const headline =
						row.commit_message?.trim() ||
						deploymentActionLabel(row.triggered_by) + ' · ' + row.build_method}
					<li>
						<button
							type="button"
							aria-expanded={expanded}
							onclick={(event) => select(event.currentTarget, row.id)}
							class="line grid w-full min-w-0 scroll-mt-32 items-center px-3 py-3.5 text-left text-sm hover:bg-muted/60 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring aria-expanded:bg-primary/5 @sm:px-4">
							<ChevronRightIcon
								class="chevron size-4 text-muted-foreground motion-safe:transition-transform {expanded
									? 'rotate-90 text-primary'
									: ''}" />
							{#if job}
								<span class="app min-w-0">
									<strong class="block truncate font-semibold" title={job.application_name}
										>{job.application_name}</strong>
									<span class="block truncate text-xs text-muted-foreground"
										>{job.project_name}</span>
								</span>
							{/if}
							<span class="source flex min-w-0 flex-col gap-1">
								<span
									class="line-clamp-2 font-medium break-words @2xl:block @2xl:truncate"
									title={headline}>{headline}</span>
								<span class="flex min-w-0 items-center gap-2 text-xs text-muted-foreground">
									{#if row.branch}<GitBranchIcon class="size-3.5 shrink-0" /><span
											class="truncate"
											title={row.branch}>{row.branch}</span
										>{/if}
									<span class="shrink-0 font-mono"
										>{row.commit_sha?.slice(0, 7) || row.source_type}</span>
								</span>
							</span>
							<span class="status flex min-w-0 flex-col items-start gap-1">
								<RunStatusPill {status} />
								{#if row.id === currentId}
									<span class="shrink-0 text-xs font-medium text-primary"
										>{t('projects.application_deployment.current')}</span>
								{/if}
								{#if job?.waiting_for_memory}
									<span class="text-xs text-warning">{t('organizations.queue.memory_short')}</span>
								{:else if run?.replicas.length}
									<span class="text-xs text-muted-foreground"
										>{t('organizations.queue.servers', {
											count: run.replicas.filter((r) => r.status === 'succeeded').length,
											total: run.replicas.length,
										})}</span>
								{/if}
							</span>
							<span
								class="duration flex flex-wrap gap-x-3 gap-y-0.5 text-xs text-muted-foreground tabular-nums @2xl:flex-col">
								{#if wait != null || row.status === 'queued'}
									<span
										>{t('projects.application_deployment.queue_time')}
										<b class="font-medium text-foreground"
											>{#if wait != null}{formatDuration(wait) ?? '0s'}{:else}<LiveTimer
													startedAt={queuedAt} />{/if}</b
										></span>
								{/if}
								{#if row.status !== 'queued' && (start != null || wait == null)}
									<span
										>{t('projects.application_deployment.execution_time')}
										<b class="font-medium text-foreground">
											{#if row.finished_at != null}{formatDuration(
													Math.max(0, row.finished_at - (start ?? queuedAt)),
												) ?? '0s'}
											{:else if isActiveDeployment(status)}<LiveTimer
													startedAt={start ?? queuedAt} />
											{:else}—{/if}
										</b></span>
								{/if}
							</span>
							<span
								class="who flex min-w-0 flex-wrap items-center gap-x-3 gap-y-0.5 text-xs text-muted-foreground @2xl:flex-col @2xl:items-start">
								<time
									datetime={new Date(queuedAt).toISOString()}
									title={new Date(queuedAt).toLocaleString(i18n.locale)}
									>{relativeTime(queuedAt, Date.now(), i18n.locale)}</time>
								<DeploymentAuthor
									actor={row.actor}
									fromCli={row.from_cli}
									triggeredBy={row.triggered_by}
									commitAuthorName={row.commit_author_name}
									commitAuthorEmail={row.commit_author_email}
									mcpClient={row.mcp_client}
									mcpAgent={row.mcp_agent} />
							</span>
						</button>
						{#if expanded}
							<div class="min-w-0 p-2 pt-0 @sm:p-3 @sm:pt-0">
								{@render children()}
							</div>
						{/if}
					</li>
				{/each}
			</ol>
		{:else}
			<div
				class="flex flex-wrap items-center justify-center gap-3 p-8 text-sm text-muted-foreground">
				{t('organizations.queue.no_matches')}
				<Button
					size="sm"
					variant="outline"
					onclick={() => {
						filter = 'all';
						query = '';
					}}>{t('organizations.queue.reset')}</Button>
			</div>
		{/if}
	</div>
</div>

<style>
	.line {
		grid-template-columns: 1rem minmax(0, 1fr) 8rem 9rem minmax(0, 0.55fr);
		column-gap: 1rem;
	}
	.organization .line {
		grid-template-columns: 1rem minmax(0, 1fr) minmax(0, 1.35fr) 8rem 9rem minmax(0, 1fr);
	}
	@container (42rem <= width < 52rem) {
		.line,
		.organization .line {
			column-gap: 0.625rem;
		}
		.line {
			grid-template-columns: 1rem minmax(0, 1fr) 7rem 7.5rem minmax(0, 0.55fr);
		}
		.organization .line {
			grid-template-columns: 1rem minmax(0, 1fr) minmax(0, 1.35fr) 7rem 7.5rem minmax(0, 1fr);
		}
	}
	@container (width < 42rem) {
		.line,
		.organization .line {
			grid-template-columns: 1rem minmax(0, 1fr) auto;
			gap: 0.5rem;
		}
		.source,
		.app {
			grid-column: 2;
			grid-row: 1;
		}
		.organization .source,
		.duration,
		.who {
			grid-column: 2 / -1;
			grid-row: auto;
		}
		.status {
			grid-column: 3;
			grid-row: 1;
			align-items: flex-end;
		}
	}
</style>
