<script lang="ts">
	import { formatBytes } from '#lib/utils/bytes.js';
	import CalendarRangeIcon from '@lucide/svelte/icons/calendar-range';
	import CircleAlertIcon from '@lucide/svelte/icons/circle-alert';
	import UndoIcon from '@lucide/svelte/icons/undo-2';
	import RotateCcwIcon from '@lucide/svelte/icons/rotate-ccw';
	import { getLocalTimeZone, today } from '@internationalized/date';
	import type { DateRange } from 'bits-ui';
	import LinePanel from '#lib/components/analytics/line-panel.svelte';
	import CapsuleTabs from '#lib/components/custom/capsule-tabs.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as NativeSelect from '#lib/components/ui/native-select/index.js';
	import * as Popover from '#lib/components/ui/popover/index.js';
	import { RangeCalendar } from '#lib/components/ui/range-calendar/index.js';
	import { Skeleton } from '#lib/components/ui/skeleton/index.js';
	import {
		HISTORY_RANGES,
		historyGrid,
		type ContainerHistory,
		type MetricsHistory,
		type MetricsRange,
		type MetricsWindow,
	} from '#lib/clients/container-metrics-client.js';
	import { i18n, t } from '#lib/i18n/index.svelte.js';

	// Stored history of a server (CPU, RAM, disk) or an application (CPU, memory).
	// Pick a preset or a date range, then drag across any chart to zoom into it.
	let {
		load,
		host = false,
		replicaServers,
		containerName = '',
		onContainerChange,
		memoryFallback = null,
		initialRange = '24h',
	}: {
		load: (window: MetricsWindow) => Promise<MetricsHistory>;
		/** A server: shows disk and reads RAM against the host's capacity. */
		host?: boolean;
		replicaServers?: { id: string; name: string }[];
		containerName?: string;
		onContainerChange?: (name: string) => void;
		/** RAM capacity to scale against when no host sample says otherwise. */
		memoryFallback?: number | null;
		initialRange?: MetricsRange;
	} = $props();

	const DAY = 24 * 3600_000;

	// svelte-ignore state_referenced_locally
	let range = $state<MetricsRange>(initialRange);
	// Each zoom pushes a window; back pops one, a preset clears them all.
	let zooms = $state<{ from: number; to: number }[]>([]);
	const active = $derived<MetricsWindow>(zooms.at(-1) ?? range);

	let history = $state<MetricsHistory | null>(null);
	let error = $state(false);
	$effect(() => {
		const selected = active;
		let cancelled = false;
		error = false;
		history = null;
		hovered = null;
		load(selected).then(
			(result) => {
				if (!cancelled) history = result;
			},
			() => {
				if (!cancelled) error = true;
			},
		);
		return () => (cancelled = true);
	});

	let selectedName = $derived(containerName);
	const keyFor = (c: ContainerHistory) =>
		replicaServers && c.server_id ? `${c.server_id}/${c.container_name}` : c.container_name;
	const names = $derived(new Set(history?.containers.map(keyFor)));
	function containerLabel(key: string) {
		if (!replicaServers || !key.includes('/')) return key;
		const [serverId, name] = key.split('/');
		const server = replicaServers.find((s) => s.id === serverId);
		return `${name} · ${server?.name ?? serverId}`;
	}
	const grid = $derived.by(() => {
		if (!history) return null;
		if (!selectedName) return historyGrid(history);
		const containers = history.containers.filter((c) => keyFor(c) === selectedName);
		return historyGrid({ ...history, containers });
	});
	let hovered = $state<number | null>(null);
	function zoom(first: number, last: number) {
		if (!grid || !history) return;
		const from = grid.starts[first];
		const to = Math.min(history.to, grid.starts[last] + grid.bucketMs);
		if (from === history.from && to === history.to) return;
		// Below a few minutes a bucket is a single sample; nothing more to see.
		if (to - from < 5 * 60_000) return;
		zooms = [...zooms, { from, to }];
	}

	function pickRange() {
		zooms = [];
		calendar = undefined;
	}

	// Calendar days are local; the window runs from the first day's midnight to the
	// midnight after the last.
	let calendar = $state<DateRange | undefined>();
	let calendarOpen = $state(false);
	const zone = getLocalTimeZone();
	const maxDay = today(zone);
	const minDay = maxDay.subtract({ days: 365 });
	function pickDays(value: DateRange | undefined) {
		if (!value?.start || !value.end) return;
		const from = value.start.toDate(zone).getTime();
		const to = Math.min(Date.now(), value.end.add({ days: 1 }).toDate(zone).getTime());
		zooms = [...zooms, { from, to }];
		calendarOpen = false;
	}

	function stamp(ms: number, withTime: boolean, withDate: boolean): string {
		return new Date(ms).toLocaleString(i18n.locale, {
			...(withDate ? { day: 'numeric', month: 'short' } : {}),
			...(withTime ? { hour: '2-digit', minute: '2-digit' } : {}),
		});
	}
	const span = $derived(history ? history.to - history.from : 0);
	function columnLabel(i: number): string {
		if (!grid) return '';
		const from = grid.starts[i];
		const to = Math.min(history!.to, from + grid.bucketMs);
		if (grid.bucketMs >= DAY) return `${stamp(from, false, true)} – ${stamp(to, false, true)}`;
		const withDate = span > DAY;
		return `${stamp(from, true, withDate)} – ${stamp(to, true, false)}`;
	}
	const windowLabel = $derived(
		history
			? `${stamp(history.from, span <= 7 * DAY, true)} – ${stamp(history.to, span <= 7 * DAY, true)}`
			: '',
	);

	const known = (values: (number | null)[]) => values.filter((v): v is number => v !== null);
	const peak = (values: (number | null)[]) => {
		const list = known(values);
		return list.length ? Math.max(...list) : null;
	};

	const memCaps = $derived(
		grid && host ? (grid.hostMemory ? grid.memCap : grid.starts.map(() => memoryFallback)) : null,
	);
	const hasDisk = $derived(host && !!grid && grid.disk.some((v) => v !== null));
	const cpuText = (v: number) => `${v.toFixed(1)}%`;
	const rangeItems = $derived(
		HISTORY_RANGES.map((value) => ({ value, label: t(`common.metrics_history.range_${value}`) })),
	);
</script>

{#snippet chart(
	title: string,
	values: (number | null)[],
	format: (v: number) => string,
	caps: (number | null)[] | null = null,
)}
	{@const index = hovered ?? values.findLastIndex((v) => v !== null)}
	{@const value = values[index]}
	{@const cap = caps?.[index]}
	{@const high = peak(values)}
	{@const capacity = caps && peak(caps)}
	{@const warning = cap && value != null && value / cap >= 0.85}
	<LinePanel
		{title}
		ts={grid?.starts ?? []}
		{format}
		max={capacity ? Math.max(capacity, high ?? 0) : undefined}
		series={[
			{ label: title, values, color: warning ? 'text-warning' : 'text-primary' },
			...(capacity && caps
				? [
						{
							label: t('analytics.dashboard.capacity'),
							values: caps,
							color: 'text-muted-foreground',
							dashed: true,
						},
					]
				: []),
		]}
		bind:hover={hovered}
		onzoom={zoom}>
		{#snippet summary()}
			<div
				class="flex flex-wrap items-baseline gap-x-4 gap-y-1 text-xs text-muted-foreground tabular-nums">
				<span
					>{hovered === null
						? t('analytics.dashboard.last')
						: stamp(grid!.starts[index], true, false)}
					<strong class="ml-1 text-lg font-semibold tracking-tight text-foreground"
						>{value == null ? '—' : format(value)}</strong>
				</span>
				{#if cap}
					<span
						><i class="mr-1 inline-block w-4 align-middle border-t border-dashed border-current"></i
						>{t('analytics.dashboard.capacity')}
						{format(cap)}{value != null ? ` · ${Math.round((value / cap) * 100)}%` : ''}</span>
				{/if}
				{#if high !== null}<span>{t('common.metrics_history.peak', { value: format(high) })}</span
					>{/if}
			</div>
		{/snippet}
	</LinePanel>
{/snippet}

<div class="flex min-w-0 flex-col gap-3" data-testid="metrics-history-explorer">
	{#if !host}
		<header class="flex flex-wrap items-center justify-between gap-3">
			<h2 class="text-base font-semibold">{t('projects.application_metrics.history')}</h2>
			<NativeSelect.Root
				class="max-w-full sm:max-w-sm"
				aria-label={t('projects.dialogs_common.select_container')}
				bind:value={selectedName}
				onchange={(event) => onContainerChange?.(event.currentTarget.value)}>
				<option value="">{t('projects.application_metrics.all_containers')}</option>
				{#if selectedName && !names.has(selectedName)}
					<option value={selectedName}>{containerLabel(selectedName)}</option>
				{/if}
				{#each names as name (name)}
					<option value={name}>{containerLabel(name)}</option>
				{/each}
			</NativeSelect.Root>
		</header>
	{/if}
	<div class="flex min-w-0 flex-wrap items-center gap-2">
		<CapsuleTabs
			class="max-sm:[&_button]:h-10! max-sm:[&_button]:px-1.5!"
			items={rangeItems}
			bind:value={range}
			onchange={pickRange}
			label={t('common.metrics_history.range')} />
		<Popover.Root bind:open={calendarOpen}>
			<Popover.Trigger>
				{#snippet child({ props })}
					<Button {...props} variant="outline" size="sm">
						<CalendarRangeIcon class="size-4" />
						{t('common.metrics_history.pick_dates')}
					</Button>
				{/snippet}
			</Popover.Trigger>
			<Popover.Content class="w-auto p-0" align="start">
				<RangeCalendar
					bind:value={calendar}
					onValueChange={pickDays}
					minValue={minDay}
					maxValue={maxDay}
					locale={i18n.locale}
					numberOfMonths={1} />
			</Popover.Content>
		</Popover.Root>
		{#if zooms.length}
			<Button variant="ghost" size="sm" onclick={() => (zooms = zooms.slice(0, -1))}>
				<UndoIcon class="size-4" />
				{t('common.metrics_history.back')}
			</Button>
			<Button variant="ghost" size="sm" onclick={pickRange}>
				<RotateCcwIcon class="size-4" />
				{t('common.metrics_history.reset')}
			</Button>
		{/if}
	</div>

	<div class="flex flex-wrap items-baseline justify-between gap-2 text-xs text-muted-foreground">
		<span class="font-mono tabular-nums">
			{hovered !== null && grid ? columnLabel(hovered) : windowLabel}
		</span>
		<span>{t('common.metrics_history.drag_hint')}</span>
	</div>

	{#if error}
		<p
			role="alert"
			class="flex items-center gap-2 rounded-xl border border-destructive/30 bg-destructive/10 px-3 py-2 text-xs text-destructive">
			<CircleAlertIcon class="size-3.5 flex-none" />
			{t('common.metrics_history.error')}
		</p>
	{:else if !grid}
		<div class="grid min-w-0 gap-4 {host ? '' : 'lg:grid-cols-2'}">
			<Skeleton class="h-56 rounded-xl" />
			<Skeleton class="h-56 rounded-xl" />
		</div>
	{:else if !grid.cpu.some((v) => v !== null) && !grid.mem.some((v) => v !== null) && !hasDisk}
		<p class="rounded-xl border border-dashed p-4 text-center text-sm text-muted-foreground">
			{t('common.metrics_history.empty')}
		</p>
	{:else}
		<div class="grid min-w-0 gap-4 {host ? '' : 'lg:grid-cols-2'}">
			{@render chart(t('common.metrics_history.cpu'), grid.cpu, cpuText)}
			{@render chart(
				t(host && grid.hostMemory ? 'common.metrics_history.ram' : 'common.metrics_history.memory'),
				grid.mem,
				formatBytes,
				memCaps,
			)}
		</div>
		{#if hasDisk}
			{@render chart(t('common.metrics_history.disk'), grid.disk, formatBytes, grid.diskCap)}
		{/if}
	{/if}
</div>
