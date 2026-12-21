<script lang="ts">
	import { formatBytes } from '#lib/utils/bytes.js';
	import { getErrorMessage } from '#lib/utils/error-message.js';
	import RouteIcon from '@lucide/svelte/icons/route';
	import GaugeIcon from '@lucide/svelte/icons/gauge';
	import ChartColumnIcon from '@lucide/svelte/icons/chart-column';
	import LayoutGridIcon from '@lucide/svelte/icons/layout-grid';
	import StatStrip from './stat-strip.svelte';
	import EndpointList from './endpoint-list.svelte';
	import LinePanel from './line-panel.svelte';
	import AnalyticsDashboard from './analytics-dashboard.svelte';
	import EndpointSheet from './endpoint-sheet.svelte';
	import { clientLabel } from './client-label';
	import RecentVisitors from './recent-visitors.svelte';
	import VisitorMap from './visitor-map.svelte';
	import SegmentedSwitch from '#lib/components/custom/segmented-switch.svelte';
	import { Skeleton } from '#lib/components/ui/skeleton/index.js';
	import {
		ANALYTICS_RANGES,
		compactNumber,
		formatLatency,
		type Analytics,
		type AnalyticsApp,
		type AnalyticsRange,
		type PathAnalytics,
	} from '#lib/clients/analytics-client.js';
	import { toneDot, type StatusTone } from '#lib/utils/status-tone.js';
	import { i18n, t } from '#lib/i18n/index.svelte.js';

	let {
		load,
		loadPath,
		apps,
		title,
		description,
		separateRoutes = false,
	}: {
		load: (range: AnalyticsRange) => Promise<Analytics>;
		loadPath: (path: string, range: AnalyticsRange, appId?: string) => Promise<PathAnalytics>;
		/** Organization view: names and links for the "Busiest apps" list. Omit for one app. */
		apps?: AnalyticsApp[];
		/** Page heading; omit inside an app tab. */
		title?: string;
		description: string;
		separateRoutes?: boolean;
	} = $props();

	const VIEW_KEY = 'litepod:analytics-view';
	type View = 'overview' | 'dashboard' | 'routes';
	function storedView(): View {
		try {
			return localStorage.getItem(VIEW_KEY) === 'dashboard' ? 'dashboard' : 'overview';
		} catch {
			return 'overview';
		}
	}
	function saveView(next: View) {
		if (next === 'routes') return;
		try {
			localStorage.setItem(VIEW_KEY, next);
		} catch {
			// A remembered view is a convenience; the toggle still works without it.
		}
	}

	let view = $state<View>(storedView());
	let range = $state<AnalyticsRange>('24h');
	let data = $state<Analytics | null>(null);
	let error = $state('');
	/** Alpha-2 picked on the map; narrows the visitors list. */
	let country = $state<string | null>(null);
	/** Endpoint open in the detail sheet. */
	let endpoint = $state<string | null>(null);
	let endpointApp = $state<string>();
	function inspect(path: string, appId?: string) {
		endpointApp = appId;
		endpoint = path;
	}

	$effect(() => {
		const selected = range;
		let cancelled = false;
		data = null;
		country = null;
		error = '';
		load(selected).then(
			(result) => {
				if (!cancelled) data = result;
			},
			(caught) => {
				if (!cancelled) error = getErrorMessage(caught, t('analytics.panel.load_failed'));
			},
		);
		return () => (cancelled = true);
	});

	type Row = {
		key: string;
		label: string;
		href?: string;
		value: number;
		tone?: StatusTone;
	};

	let totals = $derived(data?.totals);
	let empty = $derived(!!data && data.totals.requests === 0);
	let errorRate = $derived(totals?.requests ? totals.errors_5xx / totals.requests : 0);
	let requests = $derived(data?.series.map((point) => point.requests) ?? []);
	let peak = $derived(Math.max(0, ...requests));
	let appById = $derived(new Map((apps ?? []).map((app) => [app.application.id, app])));

	let lists = $derived.by(() => {
		if (!data) return [];
		const out: { title: string; rows: Row[]; mono?: boolean }[] = [];
		if (apps) {
			out.push({
				title: t('analytics.panel.top_apps'),
				rows: data.applications.slice(0, 6).map((entry) => {
					const app = appById.get(entry.key);
					return {
						key: entry.key,
						label: app?.application.name ?? t('analytics.panel.other_app'),
						href: app?.href,
						value: entry.requests,
					};
				}),
			});
		}
		out.push({
			title: t('analytics.panel.top_domains'),
			mono: true,
			rows: data.hosts
				.slice(0, 6)
				.map((entry) => ({ key: entry.key, label: entry.key, value: entry.requests })),
		});
		out.push({
			title: t('analytics.panel.top_referrers'),
			mono: true,
			rows: data.referrers
				.slice(0, 6)
				.map((entry) => ({ key: entry.key, label: entry.key, value: entry.requests })),
		});
		out.push({
			title: t('analytics.panel.clients'),
			rows: data.clients.slice(0, 6).map((entry) => ({
				key: entry.key,
				label: clientLabel(entry.key),
				value: entry.requests,
				tone: entry.key === 'bot' || entry.key === 'tool' ? 'info' : undefined,
			})),
		});
		if (data.bots.length) {
			out.push({
				title: t('analytics.panel.top_bots'),
				rows: data.bots.slice(0, 6).map((entry) => ({
					key: entry.key,
					label: entry.key,
					value: entry.requests,
					tone: 'info' as const,
				})),
			});
		}
		out.push({
			title: t('analytics.panel.methods'),
			mono: true,
			rows: data.methods
				.slice(0, 6)
				.map((entry) => ({ key: entry.key, label: entry.key, value: entry.requests })),
		});
		out.push({
			title: t('analytics.panel.protocols'),
			mono: true,
			rows: data.protocols
				.slice(0, 6)
				.map((entry) => ({ key: entry.key, label: entry.key, value: entry.requests })),
		});
		out.push({
			title: t('analytics.panel.status_codes'),
			rows: data.statuses.slice(0, 6).map((entry) => ({
				key: String(entry.status),
				label: `${entry.status} ${statusLabel(entry.status)}`,
				value: entry.requests,
				tone: statusTone(entry.status),
			})),
		});
		return out;
	});

	function statusTone(status: number): StatusTone {
		if (status >= 500) return 'danger';
		if (status >= 400) return 'warn';
		if (status >= 300) return 'info';
		return 'ok';
	}

	function statusLabel(status: number): string {
		if (status >= 500) return t('analytics.status.server_error');
		if (status >= 400) return t('analytics.status.client_error');
		if (status >= 300) return t('analytics.status.redirect');
		return t('analytics.status.success');
	}

	// Hover readout for the chart: when, how many, and which apps they went to.
	const TOOLTIP_APPS = 5;
	function bucketTime(index: number): string {
		const point = data?.series[index];
		if (!point || !data) return '';
		const end = point.ts + data.bucket_seconds * 1000;
		const day: Intl.DateTimeFormatOptions = { weekday: 'short', month: 'short', day: 'numeric' };
		const time: Intl.DateTimeFormatOptions = { hour: '2-digit', minute: '2-digit' };
		const at = (ms: number, options: Intl.DateTimeFormatOptions) =>
			new Date(ms).toLocaleString(i18n.locale, options);
		return `${at(point.ts, { ...day, ...time })} – ${at(end, time)}`;
	}
	function bucket(hovered: number) {
		const point = data?.series[hovered];
		if (!point) return null;
		const entries = (point.applications ?? []).map((entry) => ({
			key: entry.key,
			label: appById.get(entry.key)?.application.name ?? t('analytics.panel.other_app'),
			requests: entry.requests,
		}));
		const rest = entries.slice(TOOLTIP_APPS).reduce((sum, entry) => sum + entry.requests, 0);
		return {
			time: bucketTime(hovered),
			requests: point.requests,
			errors: point.errors_5xx,
			apps: entries.slice(0, TOOLTIP_APPS),
			rest,
		};
	}

	const count = (value: number) => compactNumber(value, i18n.locale);
</script>

<section class="@container flex min-w-0 flex-col gap-4">
	<div class="flex flex-wrap items-center justify-between gap-3">
		<div class="min-w-0">
			{#if title}
				<h1 class="text-2xl leading-tight font-semibold tracking-[-.035em] sm:text-[30px]">
					{title}
				</h1>
			{/if}
			<p class="text-sm text-muted-foreground">{description}</p>
		</div>
		<div class="flex w-full flex-wrap items-center gap-2 sm:w-auto">
			<SegmentedSwitch
				items={[
					{ value: 'overview', label: t('analytics.panel.view_overview'), icon: LayoutGridIcon },
					...(separateRoutes
						? [
								{
									value: 'routes' as const,
									label: t('analytics.panel.view_routes'),
									icon: RouteIcon,
								},
							]
						: []),
					{ value: 'dashboard', label: t('analytics.panel.view_dashboard'), icon: GaugeIcon },
				]}
				bind:value={view}
				onchange={saveView}
				label={t('analytics.panel.view')}
				class={separateRoutes ? 'w-full sm:w-80' : 'w-full sm:w-64'} />
			<SegmentedSwitch
				items={ANALYTICS_RANGES.map((value) => ({ value, label: t(`analytics.range.${value}`) }))}
				bind:value={range}
				label={t('analytics.panel.range')}
				class="w-full sm:w-80" />
		</div>
	</div>

	{#if error}
		<div class="rounded-2xl border border-destructive/30 bg-card p-6 text-sm text-destructive">
			{error}
		</div>
	{:else if !data}
		<div
			class="flex flex-col gap-6"
			role="status"
			aria-busy="true"
			aria-label={t('analytics.panel.loading')}>
			<Skeleton class="h-24 rounded-xl" />
			<Skeleton class="h-80 rounded-xl" />
		</div>
	{:else if empty}
		<div
			class="flex flex-col items-center gap-3 rounded-2xl border border-dashed border-foreground/15 bg-card px-6 py-14 text-center">
			<span
				class="lp-inset grid size-11 place-items-center rounded-xl bg-muted text-muted-foreground">
				<ChartColumnIcon class="size-5" />
			</span>
			<h2 class="font-medium">{t('analytics.panel.empty_title')}</h2>
			<p class="max-w-md text-sm text-muted-foreground">{t('analytics.panel.empty_body')}</p>
		</div>
	{:else if view === 'routes'}
		<EndpointList {data} {appById} onpath={inspect} expanded />
	{:else if totals}
		<StatStrip
			items={[
				{
					label: t('analytics.panel.requests'),
					value: count(totals.requests),
					hint: t('analytics.panel.requests_sub'),
				},
				{
					label: t('analytics.panel.visitors'),
					value: count(totals.visitors),
					hint: t('analytics.panel.visitors_sub'),
				},
				{
					label: t('analytics.panel.error_rate') + ' · 5xx',
					value: errorRate.toLocaleString(i18n.locale, {
						style: 'percent',
						maximumSignificantDigits: 3,
					}),
					hint: t('analytics.panel.errors_count', { count: count(totals.errors_5xx) }),
				},
				{
					label: t('analytics.panel.latency') + ' · p95',
					value: formatLatency(totals.p95_ms),
					hint: t('analytics.panel.avg_hint', { value: formatLatency(totals.avg_ms) }),
				},
				{
					label: t('analytics.panel.bandwidth'),
					value: formatBytes(totals.bytes_out),
					hint: t('analytics.panel.bandwidth_sub'),
				},
			]} />
		<div
			class="grid min-w-0 gap-4 {separateRoutes
				? ''
				: '@4xl:grid-cols-[minmax(0,1.1fr)_minmax(0,1fr)]'}">
			<LinePanel
				class="traffic"
				title={t('analytics.panel.requests_over_time')}
				ts={data.series.map((point) => point.ts)}
				format={count}
				series={[
					{ label: t('analytics.panel.requests'), color: 'text-primary', values: requests },
				]}>
				{#snippet summary()}<span class="text-xs text-muted-foreground tabular-nums"
						>{t('analytics.panel.peak', { value: count(peak) })}</span
					>{/snippet}
				{#snippet detail(index)}
					{@const tooltip = bucket(index)}
					{#if tooltip}
						<p class="text-muted-foreground tabular-nums">{tooltip.time}</p>
						<p class="mt-0.5 text-sm font-semibold tabular-nums">
							{t('analytics.panel.requests_count', { count: count(tooltip.requests) })}
						</p>
						{#if tooltip.errors}
							<p class="text-destructive tabular-nums">
								{t('analytics.panel.errors_count', { count: count(tooltip.errors) })}
							</p>
						{/if}
						{#if tooltip.apps.length}
							<ul class="mt-1.5 flex flex-col gap-1 border-t pt-1.5">
								{#each tooltip.apps as app (app.key)}
									<li class="flex items-center justify-between gap-4">
										<span class="truncate">{app.label}</span>
										<span class="text-muted-foreground tabular-nums">{count(app.requests)}</span>
									</li>
								{/each}
								{#if tooltip.rest}
									<li class="flex justify-between gap-4 text-muted-foreground">
										<span>{t('analytics.panel.tooltip_more')}</span>
										<span class="tabular-nums">{count(tooltip.rest)}</span>
									</li>
								{/if}
							</ul>
						{/if}
					{/if}
				{/snippet}
			</LinePanel>
			{#if !separateRoutes}
				<EndpointList {data} {appById} onpath={inspect} />
			{/if}
		</div>
		{#if view === 'dashboard'}
			<AnalyticsDashboard {data} {apps} onpath={separateRoutes ? undefined : inspect} />
		{:else}
			<VisitorMap countries={data.countries} bind:selected={country} />
			<RecentVisitors visitors={data.recent_visitors} {apps} bind:country />

			<div class="lists" class:even={lists.length % 2 === 0}>
				{#each lists as list (list.title)}
					{@const top = Math.max(1, ...list.rows.map((row) => row.value))}
					<div class="flex min-w-0 flex-col rounded-xl border bg-card">
						<h2 class="border-b px-4 py-3 text-sm font-semibold tracking-tight">
							{list.title}
						</h2>
						{#if list.rows.length === 0}
							<p class="px-5 py-6 text-sm text-muted-foreground">{t('analytics.panel.no_rows')}</p>
						{:else}
							<ol class="flex flex-col gap-3 px-4 py-3">
								{#each list.rows as row (row.key)}
									<li class="flex min-w-0 flex-col gap-1.5">
										<span class="flex min-w-0 items-center justify-between gap-3 text-sm">
											<span class="flex min-w-0 items-center gap-2">
												{#if row.tone}
													<i class="size-2 shrink-0 rounded-full {toneDot(row.tone)}"></i>
												{/if}
												{#if row.href}
													<a
														href={row.href}
														class="truncate underline-offset-4 hover:underline {list.mono
															? 'font-mono text-[13px]'
															: ''}">{row.label}</a>
												{:else}
													<span class="truncate {list.mono ? 'font-mono text-[13px]' : ''}"
														>{row.label}</span>
												{/if}
											</span>
											<span class="shrink-0 text-muted-foreground tabular-nums"
												>{count(row.value)}</span>
										</span>
										<span class="block h-0.5 overflow-hidden rounded-full bg-muted">
											<i
												class="lp-chart-bar block h-full rounded-full {row.tone
													? toneDot(row.tone)
													: 'bg-primary'}"
												style="width: {(row.value / top) * 100}%"></i>
										</span>
									</li>
								{/each}
							</ol>
						{/if}
					</div>
				{/each}
			</div>
		{/if}
	{/if}
</section>

<EndpointSheet
	bind:path={endpoint}
	{range}
	appName={endpointApp ? appById.get(endpointApp)?.application.name : undefined}
	load={(path, range) => loadPath(path, range, endpointApp)} />

<style>
	.lists {
		display: grid;
		grid-template-columns: minmax(0, 1fr);
		gap: 16px;
		align-items: start;
	}
	@container (min-width: 768px) {
		.lists {
			grid-template-columns: repeat(2, minmax(0, 1fr));
		}
	}
	@container (min-width: 1100px) {
		.lists:not(.even) {
			grid-template-columns: repeat(3, minmax(0, 1fr));
		}
	}
</style>
