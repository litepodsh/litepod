<script lang="ts">
	import LinePanel from './line-panel.svelte';
	import {
		compactNumber,
		formatLatency,
		type Analytics,
		type AnalyticsApp,
		type SlowEntry,
		type TopEntry,
	} from '#lib/clients/analytics-client.js';
	import { formatBytes } from '#lib/clients/container-metrics-client.js';
	import { i18n, t } from '#lib/i18n/index.svelte.js';

	/** The dense, Grafana-style view of the same data as the overview. */
	let {
		data,
		apps,
		onpath,
	}: {
		data: Analytics;
		apps?: AnalyticsApp[];
		/** Opens the detail of one endpoint. */
		onpath?: (path: string, appId?: string) => void;
	} = $props();

	const count = (value: number) => compactNumber(value, i18n.locale);
	const percent = (value: number) =>
		(value / 100).toLocaleString(i18n.locale, { style: 'percent', maximumSignificantDigits: 3 });
	let s = $derived(data.series);
	let ts = $derived(s.map((p) => p.ts));
	const share = (part: (p: (typeof s)[number]) => number) =>
		s.map((p) => (p.requests ? (part(p) / p.requests) * 100 : null));
	let appById = $derived(new Map((apps ?? []).map((app) => [app.application.id, app])));

	type Gauge = {
		title: string;
		head: string;
		rows: (TopEntry & { label: string; href?: string })[];
	};
	let gauges = $derived.by(() => {
		const out: Gauge[] = [
			{
				title: t('analytics.dashboard.top_domains'),
				head: t('analytics.dashboard.domain'),
				rows: data.hosts.map((row) => ({ ...row, label: row.key })),
			},
		];
		if (apps)
			out.push({
				title: t('analytics.dashboard.top_apps'),
				head: t('analytics.dashboard.app'),
				rows: data.applications.slice(0, 10).map((row) => {
					const app = appById.get(row.key);
					return {
						...row,
						label: app?.application.name ?? t('analytics.panel.other_app'),
						href: app?.href,
					};
				}),
			});
		out.push({
			title: t('analytics.dashboard.status_codes'),
			head: t('analytics.dashboard.status'),
			rows: data.statuses.map((row) => ({
				key: String(row.status),
				label: String(row.status),
				requests: row.requests,
				errors: row.status >= 500 ? row.requests : 0,
				bytes_out: null,
				avg_ms: null,
			})),
		});
		return out;
	});

	type SlowTable = {
		title: string;
		head: string;
		full?: boolean;
		rows: (SlowEntry & {
			id: string;
			label: string;
			app?: AnalyticsApp;
			href?: string;
			path?: string;
		})[];
	};
	const appName = (id: string) =>
		appById.get(id)?.application.name ?? t('analytics.panel.other_app');
	let slowTables = $derived.by(() => {
		const out: SlowTable[] = [];
		if (onpath)
			out.push({
				title: t('analytics.dashboard.slow_endpoints'),
				head: t('analytics.dashboard.endpoint'),
				full: true,
				rows: data.slow_paths.map((row) => ({
					...row,
					id: `${row.application_id ?? ''} ${row.key}`,
					label: row.key,
					path: row.key,
					app: row.application_id ? appById.get(row.application_id) : undefined,
				})),
			});
		out.push({
			title: t('analytics.dashboard.slow_domains'),
			full: !onpath,
			head: t('analytics.dashboard.domain'),
			rows: data.slow_hosts.map((row) => ({ ...row, id: row.key, label: row.key })),
		});
		if (apps)
			out.push({
				title: t('analytics.dashboard.slow_apps'),
				head: t('analytics.dashboard.app'),
				rows: data.slow_applications.map((row) => ({
					...row,
					id: row.key,
					label: appName(row.key),
					href: appById.get(row.key)?.href,
				})),
			});
		return out;
	});
</script>

<div class="dash">
	<LinePanel
		class="half"
		title={t('analytics.dashboard.duration')}
		{ts}
		legend
		format={formatLatency}
		series={[
			{ label: 'p95', color: 'text-primary', values: s.map((p) => p.p95_ms) },
			{
				label: t('analytics.dashboard.average'),
				color: 'text-muted-foreground',
				values: s.map((p) => p.avg_ms),
			},
		]} />
	<LinePanel
		class="half"
		title={t('analytics.dashboard.error_rate')}
		{ts}
		legend
		format={percent}
		series={[
			{
				label: t('analytics.dashboard.all'),
				color: 'text-foreground',
				values: share((p) => p.errors_4xx + p.errors_5xx),
			},
			{ label: '4xx', color: 'text-warning', values: share((p) => p.errors_4xx) },
			{ label: '5xx', color: 'text-destructive', values: share((p) => p.errors_5xx) },
		]} />

	<LinePanel
		class="half"
		title={t('analytics.dashboard.bandwidth')}
		{ts}
		format={formatBytes}
		series={[
			{
				label: t('analytics.dashboard.bandwidth'),
				color: 'text-primary',
				values: s.map((p) => p.bytes_out),
			},
		]} />
	<LinePanel
		class="half"
		title={t('analytics.panel.errors_count', {
			count: count(data.totals.errors_4xx + data.totals.errors_5xx),
		})}
		{ts}
		format={count}
		series={[
			{ label: '4xx', color: 'text-warning', values: s.map((p) => p.errors_4xx) },
			{ label: '5xx', color: 'text-destructive', values: s.map((p) => p.errors_5xx) },
		]}>
		{#snippet summary()}
			<div class="flex gap-4 text-xs tabular-nums">
				<span class="flex items-center gap-2"
					><i class="h-0.5 w-3 bg-warning"></i>4xx · {count(data.totals.errors_4xx)}</span>
				<span class="flex items-center gap-2"
					><i class="h-0.5 w-3 bg-destructive"></i>5xx · {count(data.totals.errors_5xx)}</span>
			</div>
		{/snippet}
	</LinePanel>
	{#each slowTables as table (table.title)}
		{@const slowest = Math.max(1, ...table.rows.map((row) => row.avg_ms ?? 0))}
		<section
			class="{table.full
				? 'full'
				: 'half'} flex min-w-0 flex-col gap-2 rounded-xl border bg-card p-4">
			<h3 class="text-sm font-semibold">{table.title}</h3>
			<div class="overflow-x-auto">
				<table class="w-full min-w-[520px] table-fixed text-[13px] tabular-nums">
					<thead>
						<tr class="text-muted-foreground">
							<th class="w-[40%] pb-1.5 text-left font-medium">{table.head}</th>
							<th class="pb-1.5 text-left font-medium" colspan="2"
								>{t('analytics.dashboard.average')}</th>
							<th class="w-16 pb-1.5 text-right font-medium">p95</th>
							<th class="w-16 pb-1.5 text-right font-medium">{t('analytics.dashboard.max')}</th>
							<th class="w-20 pb-1.5 text-right font-medium"
								>{t('analytics.dashboard.requests')}</th>
						</tr>
					</thead>
					<tbody>
						{#each table.rows as row (row.id)}
							<tr class="border-t">
								<td class="truncate py-2 pr-3 font-mono text-[13px]" title={row.label}>
									{#if row.path}<button
											type="button"
											class="hover:underline"
											onclick={() => onpath?.(row.path ?? '', row.application_id)}
											>{row.label}</button
										>{:else if row.href}<a href={row.href} class="hover:underline">{row.label}</a
										>{:else}{row.label}{/if}
									{#if row.application_id}
										<a
											href={row.app?.href}
											class="ml-1.5 font-sans text-[12px] text-muted-foreground hover:underline"
											>{row.app?.application.name ?? t('analytics.panel.other_app')}</a>
									{/if}
								</td>
								<td class="py-2">
									<span class="block h-1.5 overflow-hidden rounded-[3px] bg-muted">
										<i
											class="lp-chart-bar block h-full rounded-[3px] bg-primary"
											style="width: {((row.avg_ms ?? 0) / slowest) * 100}%"></i>
									</span>
								</td>
								<td class="w-16 py-2 pl-3 text-right">{formatLatency(row.avg_ms)}</td>
								<td class="py-2 text-right">{formatLatency(row.p95_ms)}</td>
								<td class="py-2 text-right text-muted-foreground">{formatLatency(row.max_ms)}</td>
								<td class="py-2 text-right">{count(row.requests)}</td>
							</tr>
						{:else}
							<tr class="border-t">
								<td colspan="6" class="py-3 text-muted-foreground"
									>{t('analytics.panel.no_rows')}</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		</section>
	{/each}

	{#each gauges as gauge (gauge.title)}
		{@const top = Math.max(1, ...gauge.rows.map((row) => row.requests))}
		<section class="half flex min-w-0 flex-col gap-2 rounded-xl border bg-card p-4">
			<h3 class="text-sm font-semibold">{gauge.title}</h3>
			<table class="w-full table-fixed text-[13px] tabular-nums">
				<thead>
					<tr class="text-muted-foreground">
						<th class="w-[45%] pb-1.5 text-left font-medium">{gauge.head}</th>
						<th class="pb-1.5 text-right font-medium" colspan="2"
							>{t('analytics.dashboard.requests')}</th>
					</tr>
				</thead>
				<tbody>
					{#each gauge.rows as row (row.key)}
						<tr class="border-t">
							<td class="truncate py-2 pr-3 font-mono text-[13px]">
								{#if row.href}<a href={row.href} class="hover:underline">{row.label}</a
									>{:else}{row.label}{/if}
							</td>
							<td class="py-2">
								<span class="block h-1.5 overflow-hidden rounded-[3px] bg-muted">
									<i
										class="lp-chart-bar block h-full rounded-[3px] bg-primary"
										style="width: {(row.requests / top) * 100}%"></i>
								</span>
							</td>
							<td class="w-16 py-2 pl-3 text-right">{count(row.requests)}</td>
						</tr>
					{:else}
						<tr class="border-t">
							<td colspan="3" class="py-3 text-muted-foreground">{t('analytics.panel.no_rows')}</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</section>
	{/each}
</div>

<style>
	.dash {
		display: grid;
		gap: 16px;
		grid-template-columns: minmax(0, 1fr);
	}
	@container (min-width: 48rem) {
		.dash {
			grid-template-columns: repeat(2, minmax(0, 1fr));
		}
		.dash > .full,
		.dash > .half:last-child:nth-child(odd) {
			grid-column: 1/-1;
		}
	}
</style>
