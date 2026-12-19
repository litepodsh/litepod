<script lang="ts">
	import { onMount } from 'svelte';
	import { isActiveDeployment } from '#lib/utils/deployment-run-presentation.js';
	import RunStatusPill from './run-status-pill.svelte';
	import { applicationHref } from '#lib/utils/organization-apps.js';
	import { fly } from 'svelte/transition';
	import { cubicOut } from 'svelte/easing';
	import LoaderCircleIcon from '@lucide/svelte/icons/loader-circle';
	import XIcon from '@lucide/svelte/icons/x';
	import ArrowRightIcon from '@lucide/svelte/icons/arrow-right';
	import * as Popover from '#lib/components/ui/popover/index.js';
	import LiveTimer from '#lib/components/live-timer.svelte';
	import { listOrganizations } from '#lib/clients/organization-client.js';
	import { resolveSelectedOrganization } from '#lib/utils/selected-organization.js';
	import {
		listDeploymentQueue,
		streamDeploymentQueueEvents,
		type DeploymentJobDto,
	} from '#lib/clients/project-client.js';
	import { invalidateOnboarding } from '#lib/state/onboarding.svelte.js';
	import { t } from '#lib/i18n/index.svelte.js';

	let orgId = $state<string | null>(null);
	let jobs = $state<DeploymentJobDto[]>([]);
	let dismissedIds = $state<Set<string>>(new Set());

	const activeJobs = $derived(jobs.filter((job) => isActiveDeployment(job.status)));
	const visibleJobs = $derived(activeJobs.filter((job) => !dismissedIds.has(job.id)));

	async function refresh() {
		if (!orgId) return;
		try {
			jobs = await listDeploymentQueue(orgId, 50);
		} catch {
			return;
		}
		// Keep the dismiss set from growing without bound.
		const stillActive = new Set(
			jobs.filter((job) => isActiveDeployment(job.status)).map((job) => job.id),
		);
		if ([...dismissedIds].some((id) => !stillActive.has(id))) {
			dismissedIds = new Set([...dismissedIds].filter((id) => stillActive.has(id)));
		}
	}

	function dismiss() {
		dismissedIds = new Set(activeJobs.map((job) => job.id));
	}

	onMount(() => {
		let disposed = false;
		let events: EventSource | null = null;
		const update = () => void refresh();
		const terminal = () => {
			void refresh();
			invalidateOnboarding();
		};

		void (async () => {
			try {
				orgId = resolveSelectedOrganization(await listOrganizations())?.id ?? null;
			} catch {
				orgId = null;
			}
			if (!orgId) return;
			if (disposed) return;
			void refresh();
			events = streamDeploymentQueueEvents();
			events.addEventListener('open', update);
			events.addEventListener('resync', update);
			events.addEventListener('status', update);
			events.addEventListener('terminal', terminal);
		})();

		return () => {
			disposed = true;
			events?.close();
		};
	});
</script>

{#if visibleJobs.length > 0}
	<div class="px-1 group-data-[collapsible=icon]:hidden">
		<div class="group relative" transition:fly={{ y: 8, duration: 250, easing: cubicOut }}>
			<Popover.Root>
				<Popover.Trigger
					class="border-border bg-background hover:bg-accent focus-visible:ring-ring inline-flex items-center gap-2 rounded-full border px-3 py-1.5 text-sm shadow-sm outline-none transition-colors focus-visible:ring-2">
					<LoaderCircleIcon class="text-muted-foreground size-4 motion-safe:animate-spin" />
					<span class="font-medium tabular-nums">{visibleJobs.length}</span>
					<span class="text-muted-foreground">{t('common.deployments.deploying')}</span>
				</Popover.Trigger>
				<Popover.Content
					side="top"
					align="start"
					class="w-80 max-w-[calc(100vw-2rem)] overflow-hidden p-0">
					<div class="flex items-center justify-between px-3 py-2">
						<span class="text-sm font-medium">{t('common.deployments.in_progress')}</span>
						<span class="text-muted-foreground text-xs tabular-nums">{visibleJobs.length}</span>
					</div>
					<div class="max-h-[55dvh] divide-y overflow-y-auto border-t">
						{#each visibleJobs as job (job.id)}
							<a
								href={applicationHref(job.project_id, job.environment_id, job.application_id) +
									'?tab=deployment&run=' +
									encodeURIComponent(job.run_id)}
								class="hover:bg-accent flex items-center gap-2 px-3 py-2 text-sm">
								<span class="min-w-0 flex-1">
									<span class="block truncate font-medium">{job.application_name}</span>
									<span class="text-muted-foreground block truncate text-xs"
										>{job.project_name}</span>
								</span>
								<span
									class="flex shrink-0 flex-col items-end gap-1 text-xs tabular-nums text-muted-foreground">
									<RunStatusPill status={job.cancel_requested ? 'cancel_requested' : job.status} />
									<LiveTimer startedAt={job.started_at ?? job.queued_at} />
								</span>
							</a>
						{/each}
					</div>
					{#if orgId}
						<a
							href={`/organizations/${encodeURIComponent(orgId)}/deployment-queue`}
							class="hover:bg-accent text-muted-foreground flex items-center justify-between border-t px-3 py-2 text-xs">
							{t('common.deployments.view_queue')}
							<ArrowRightIcon class="size-3.5" />
						</a>
					{/if}
				</Popover.Content>
			</Popover.Root>
			<button
				type="button"
				onclick={dismiss}
				aria-label={t('common.assistant.dismiss')}
				class="border-border bg-background text-muted-foreground hover:text-foreground absolute -top-2 -right-2 grid size-5 place-items-center rounded-full border opacity-0 shadow-sm transition-opacity group-hover:opacity-100 focus-visible:opacity-100">
				<XIcon class="size-3" />
			</button>
		</div>
	</div>
{/if}
