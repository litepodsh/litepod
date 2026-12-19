<script module lang="ts">
	/** Button look for the log header toolbar, so callers' actions match it. */
	export const LOG_BUTTON = 'h-8 gap-1.5 px-2 text-xs shadow-none hover:bg-muted max-sm:h-10';
</script>

<script lang="ts">
	import type { Snippet } from 'svelte';
	import type { DeploymentRunLogDto } from '#lib/clients/project-client.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import PreviewBadge from '#lib/components/custom/preview-badge.svelte';
	import SparklesIcon from '@lucide/svelte/icons/sparkles';
	import CopyIcon from '@lucide/svelte/icons/copy';
	import SearchIcon from '@lucide/svelte/icons/search';
	import { Input } from '#lib/components/ui/input/index.js';
	import ClockIcon from '@lucide/svelte/icons/clock';
	import RefreshCwIcon from '@lucide/svelte/icons/refresh-cw';
	import PauseIcon from '@lucide/svelte/icons/pause';
	import PlayIcon from '@lucide/svelte/icons/play';
	import { deploymentLogTone, type DeploymentLogTone } from '#lib/utils/deployment-log-tone.js';
	import type { DeploymentStep } from '#lib/utils/deployment-steps.js';
	import { formatLogTimestamp } from '#lib/utils/log-timestamp.js';
	import { formatDuration } from '#lib/utils/format-duration.js';
	import { toast } from '#lib/utils/toast.js';
	import { copyText } from '#lib/utils/clipboard.js';
	import { t } from '#lib/i18n/index.svelte.js';
	import { loadNerdFont } from '#lib/utils/lazy-nerd-font.js';

	const TS_STORAGE_KEY = 'litepod-log-timestamp-enabled';
	const MAX_VISIBLE_LINES = 1000;

	let {
		logs,
		label,
		title,
		subtitle,
		steps,
		stepsPreview = false,
		error,
		actions,
		empty,
		showLineNumbers = true,
		onRefresh,
		livePaused,
		onToggleLive,
		onAskAssistant,
	}: {
		logs: DeploymentRunLogDto[];
		label: string;
		/** Header line; falls back to `label`. */
		title?: string;
		subtitle?: string;
		steps?: DeploymentStep[];
		/** True while `steps` is the example fallback rather than recorded steps. */
		stepsPreview?: boolean;
		error?: string | null;
		/** Extra buttons for the header; style them with `LOG_BUTTON`. */
		actions?: Snippet;
		/** Shown in the log body while there are no lines yet. */
		empty?: Snippet;
		showLineNumbers?: boolean;
		onRefresh?: () => void | Promise<void>;
		livePaused?: boolean;
		onToggleLive?: () => void | Promise<void>;
		/** Given the rendered log text. Omitted when the assistant is off. */
		onAskAssistant?: (text: string) => void;
	} = $props();

	let showTimestamps = $state(readTimestampPreference());
	let box = $state<HTMLDivElement | null>(null);
	let stick = true;

	function readTimestampPreference() {
		try {
			return localStorage.getItem(TS_STORAGE_KEY) !== 'false';
		} catch {
			return true;
		}
	}

	function toggleTimestamps() {
		showTimestamps = !showTimestamps;
		try {
			localStorage.setItem(TS_STORAGE_KEY, String(showTimestamps));
		} catch {}
	}

	type Line = { number: number; ts: string; text: string; tone: DeploymentLogTone };

	const lines = $derived<Line[]>(
		logs
			.flatMap((log) =>
				log.message.split(/\r?\n/).map((text, i) => ({
					ts: i === 0 ? formatLogTimestamp(log.created_at) : '',
					text,
					tone: deploymentLogTone(log.level, text),
				})),
			)
			.slice(-MAX_VISIBLE_LINES)
			.map((line, index) => ({ ...line, number: index + 1 })),
	);

	let query = $state('');
	const needle = $derived(query.trim().toLocaleLowerCase());
	const matches = $derived(
		needle ? lines.filter((line) => line.text.toLocaleLowerCase().includes(needle)) : lines,
	);

	const TONE: Record<DeploymentLogTone, string> = {
		error: 'text-destructive',
		warning: 'text-warning',
		success: 'text-success',
		stage: 'text-info',
		neutral: '',
	};

	function stepLabel(name: string) {
		const key = `projects.deployment_log_viewer.step_${name}`;
		const value = t(key);
		return value === key ? name.replace(/_/g, ' ') : value;
	}

	// Follow the tail only while the reader is already at the bottom.
	$effect.pre(() => {
		void matches;
		if (box) stick = box.scrollTop + box.clientHeight >= box.scrollHeight - 24;
	});
	$effect(() => {
		void matches;
		if (box && stick) box.scrollTop = box.scrollHeight;
	});

	$effect(() => void loadNerdFont());

	const text = () =>
		lines
			.map((line) => (showTimestamps && line.ts ? `${line.ts} ${line.text}` : line.text))
			.join('\n');

	function copyLogs() {
		const value = text();
		if (!value) return;
		void copyText(value).then((ok) =>
			ok
				? toast.success(t('projects.dialogs_common.logs_copied'))
				: toast.error(t('projects.dialogs_common.copy_logs_failed')),
		);
	}
</script>

<div class="@container min-w-0 overflow-hidden rounded-xl border bg-card text-card-foreground">
	<div class="flex flex-wrap items-center justify-between gap-2 border-b px-3 py-2.5">
		<div class="min-w-0 flex-[1_1_16rem]">
			<p class="text-sm font-medium break-words">{title ?? label}</p>
			{#if subtitle}<small
					title={subtitle}
					class="block truncate font-mono text-xs text-muted-foreground">{subtitle}</small
				>{/if}
		</div>
		{#if actions}<div class="flex flex-wrap items-center gap-1">{@render actions()}</div>{/if}
	</div>
	{#if steps?.length}
		{@render progress()}
	{/if}
	{#if error}
		<p
			class="border-b bg-destructive/5 px-4 py-3 text-sm break-words whitespace-pre-wrap text-destructive">
			{error}
		</p>
	{/if}
	{#if lines.length}
		<div class="flex flex-wrap items-center justify-between gap-2 border-b px-3 py-2">
			<label class="relative min-w-0 flex-1 basis-44 @lg:max-w-72">
				<SearchIcon
					class="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
				<Input
					type="search"
					bind:value={query}
					placeholder={t('organizations.queue.log_search')}
					aria-label={t('organizations.queue.log_search')}
					class="h-8 pl-8 text-sm" />
			</label>
			<div class="flex flex-wrap items-center gap-1">
				<Button
					variant="ghost"
					size="sm"
					class="{LOG_BUTTON} {showTimestamps ? '' : 'opacity-60'}"
					aria-pressed={showTimestamps}
					onclick={toggleTimestamps}
					title={t('projects.dialogs_common.timestamps')}
					aria-label={t('projects.dialogs_common.timestamps')}><ClockIcon class="size-4" /></Button>
				{#if onRefresh}
					<Button variant="ghost" size="sm" class={LOG_BUTTON} onclick={onRefresh}
						><RefreshCwIcon class="size-3.5" />{t('projects.application_general.refresh')}</Button>
				{/if}
				{#if onToggleLive}
					<Button variant="ghost" size="sm" class={LOG_BUTTON} onclick={onToggleLive}>
						{#if livePaused}<PlayIcon class="size-3.5" />{t(
								'projects.deployment_log_viewer.resume_live',
							)}{:else}<PauseIcon class="size-3.5" />{t(
								'projects.deployment_log_viewer.stop_live',
							)}{/if}
					</Button>
				{/if}
				{#if onAskAssistant}
					<Button
						variant="ghost"
						size="sm"
						class={LOG_BUTTON}
						onclick={() => {
							const value = text();
							if (value) onAskAssistant?.(value);
						}}><SparklesIcon class="size-3.5" />{t('projects.dialogs_common.ask_ai')}</Button>
				{/if}
				<Button
					variant="ghost"
					size="sm"
					class={LOG_BUTTON}
					title={t('projects.application_compose.copy')}
					aria-label={t('projects.application_compose.copy')}
					onclick={copyLogs}><CopyIcon class="size-3.5" /></Button>
			</div>
		</div>
	{/if}
	<div
		bind:this={box}
		role="log"
		aria-label={label}
		class="max-h-[min(50dvh,32rem)] empty:hidden overflow-auto bg-muted/40 py-3 text-xs leading-[1.75]"
		style="font-family: 'Commit Mono', 'CommitMono Nerd Font Mono', monospace">
		{#if lines.length === 0 && empty && !error}
			<div class="px-4 text-muted-foreground">{@render empty()}</div>
		{:else if needle && !matches.length}
			<p class="px-4 text-muted-foreground">{t('organizations.queue.no_lines')}</p>
		{/if}
		{#each matches as line}
			<div
				class="grid min-w-0 gap-x-3 px-3 break-all whitespace-pre-wrap {showTimestamps
					? '@sm:grid-cols-[6rem_minmax(0,1fr)]'
					: ''} {showLineNumbers ? 'pl-12' : ''} relative">
				{#if showLineNumbers}<span
						class="absolute left-0 w-9 text-right text-muted-foreground opacity-60 select-none"
						>{line.number}</span
					>{/if}
				{#if showTimestamps}<span class="text-muted-foreground select-none max-sm:text-[10px]"
						>{line.ts}</span
					>{/if}
				<span class={TONE[line.tone]}>{line.text}</span>
			</div>
		{/each}
	</div>
</div>

{#snippet progress()}
	{#if steps?.length}
		<div class="flex flex-wrap items-start gap-3 border-b px-3 py-3">
			<ol
				class="steps grid min-w-0 flex-1 basis-52 gap-x-1.5 gap-y-3"
				aria-label={t('projects.deployment_log_viewer.steps')}>
				{#each steps as step (step.name)}
					<li
						class="flex min-w-0 flex-col gap-1.5 text-[11.5px] {step.state === 'done'
							? 'text-foreground'
							: step.state === 'run'
								? 'text-warning'
								: step.state === 'failed'
									? 'text-destructive'
									: 'text-muted-foreground'}"
						aria-current={step.state === 'run' ? 'step' : undefined}>
						<i
							class="relative block h-[3px] overflow-hidden rounded-sm {step.state === 'done'
								? 'bg-success'
								: step.state === 'failed'
									? 'bg-destructive'
									: 'bg-muted-foreground/20'} {step.state === 'run'
								? 'step-run'
								: ''} {step.state === 'skipped' ? 'opacity-50' : ''}"></i>
						<span class="flex min-w-0 flex-wrap items-baseline gap-x-1.5 px-0.5">
							<span
								title={stepLabel(step.name)}
								class="truncate {step.state === 'skipped' ? 'line-through' : ''}"
								>{stepLabel(step.name)}</span>
							{#if step.durationMs != null}<span
									class="shrink-0 font-mono text-[10.5px] text-muted-foreground"
									>{formatDuration(step.durationMs) ?? '0s'}</span
								>{/if}
							<span class="sr-only">{t(`projects.deployment_log_viewer.state_${step.state}`)}</span>
						</span>
					</li>
				{/each}
			</ol>
			{#if stepsPreview}<span class="shrink-0"><PreviewBadge /></span>{/if}
		</div>
	{/if}
{/snippet}

<style>
	.steps {
		grid-template-columns: repeat(auto-fit, minmax(min(100%, 6rem), 1fr));
	}
	.step-run::after {
		content: '';
		position: absolute;
		inset: 0;
		background: var(--warning);
		transform-origin: left;
		animation: fill 1.6s var(--lp-ease) infinite;
	}
	@keyframes fill {
		from {
			transform: scaleX(0);
		}
		to {
			transform: scaleX(1);
			opacity: 0.4;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.step-run::after {
			animation: none;
			transform: scaleX(0.5);
		}
	}
</style>
