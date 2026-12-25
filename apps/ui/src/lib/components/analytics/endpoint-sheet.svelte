<script lang="ts">
	import { getErrorMessage } from '#lib/utils/error-message.js';
	import LinePanel from './line-panel.svelte';
	import StatStrip from './stat-strip.svelte';
	import RecentVisitors from './recent-visitors.svelte';
	import { clientLabel } from './client-label';
	import * as Sheet from '#lib/components/ui/sheet/index.js';
	import { Skeleton } from '#lib/components/ui/skeleton/index.js';
	import {
		compactNumber,
		formatLatency,
		type AnalyticsRange,
		type PathAnalytics,
	} from '#lib/clients/analytics-client.js';
	import VisitorMap from './visitor-map.svelte';
	import { i18n, t } from '#lib/i18n/index.svelte.js';

	/** One endpoint: how often it is called, by how many IPs, and from where. */
	let {
		path = $bindable(null),
		appName,
		range,
		load,
	}: {
		/** The endpoint shown; null keeps the sheet closed. */
		path?: string | null;
		appName?: string;
		range: AnalyticsRange;
		load: (path: string, range: AnalyticsRange) => Promise<PathAnalytics>;
	} = $props();

	let data = $state<PathAnalytics | null>(null);
	let heading = $state<HTMLElement | null>(null);
	let error = $state('');
	let country = $state<string | null>(null);

	$effect(() => {
		const selected = path;
		const span = range;
		data = null;
		country = null;
		error = '';
		if (!selected) return;
		let cancelled = false;
		load(selected, span).then(
			(result) => {
				if (!cancelled) data = result;
			},
			(caught) => {
				if (!cancelled) error = getErrorMessage(caught, t('analytics.panel.load_failed'));
			},
		);
		return () => (cancelled = true);
	});

	const count = (value: number) => compactNumber(value, i18n.locale);
	let groups = $derived(
		data
			? [
					{
						title: t('analytics.endpoint.regions'),
						rows: data.regions.map((entry) => ({ ...entry, label: entry.key })),
					},
					{
						title: t('analytics.endpoint.cities'),
						rows: data.cities.map((entry) => ({ ...entry, label: entry.key })),
					},
					{
						title: t('analytics.endpoint.clients'),
						rows: data.clients.map((entry) => ({ ...entry, label: clientLabel(entry.key) })),
					},
					{
						title: t('analytics.endpoint.agents'),
						rows: data.agents.map((entry) => ({ ...entry, label: entry.key })),
					},
				].filter((group) => group.rows.length > 0)
			: [],
	);
</script>

<Sheet.Root
	open={path !== null}
	onOpenChange={(open) => {
		if (!open) path = null;
	}}>
	<Sheet.Content
		side="right"
		onOpenAutoFocus={(event) => {
			event.preventDefault();
			heading?.focus();
		}}
		class="overflow-y-auto data-[side=right]:w-full data-[side=right]:sm:max-w-4xl">
		<Sheet.Header>
			<Sheet.Title bind:ref={heading} tabindex={-1} class="outline-none pr-10 font-mono break-all"
				>{path}</Sheet.Title>
			<Sheet.Description
				>{#if appName}{appName} ·
				{/if}{t(`analytics.range.${range}`)} · {t(
					'analytics.endpoint.description',
				)}</Sheet.Description>
		</Sheet.Header>

		<div class="flex min-w-0 flex-col gap-4 px-4 pb-6">
			{#if error}
				<p class="rounded-xl border border-destructive/30 p-4 text-sm text-destructive">{error}</p>
			{:else if !data}
				<div role="status" aria-busy="true" aria-label={t('analytics.panel.loading')}>
					<Skeleton class="h-72 rounded-2xl" />
				</div>
			{:else if data.requests === 0}
				<p class="py-10 text-center text-sm text-muted-foreground">
					{t('analytics.endpoint.no_requests')}
				</p>
			{:else}
				<StatStrip
					items={[
						{ label: t('analytics.panel.requests'), value: count(data.requests) },
						{ label: t('analytics.endpoint.unique_ips'), value: data.ips ? count(data.ips) : '—' },
						{ label: t('analytics.dashboard.server_errors'), value: count(data.errors) },
						{
							label: t('analytics.dashboard.duration') + ' · p95',
							value: formatLatency(data.p95_ms),
							hint: t('analytics.panel.avg_hint', { value: formatLatency(data.avg_ms) }),
						},
					]} />
				<LinePanel
					title={t('analytics.panel.requests_over_time')}
					ts={data.series.map((p) => p.ts)}
					format={count}
					series={[
						{
							label: t('analytics.panel.requests'),
							color: 'text-primary',
							values: data.series.map((p) => p.requests),
						},
						...(data.ips
							? [
									{
										label: t('analytics.endpoint.unique_ips'),
										color: 'text-muted-foreground',
										values: data.series.map((p) => p.ips),
									},
								]
							: []),
					]}
					legend={!!data.ips} />
				{#if data.ips === 0}
					<p class="rounded-xl border p-4 text-sm text-muted-foreground">
						{t('analytics.endpoint.no_ips')}
					</p>
				{:else}
					{#if data.countries.length}
						<VisitorMap countries={data.countries} bind:selected={country} />
					{/if}
					<div class="groups">
						{#each groups as group (group.title)}
							{@const top = Math.max(1, ...group.rows.map((row) => row.requests))}
							<section class="flex min-w-0 flex-col rounded-xl border bg-card">
								<header class="border-b flex items-baseline justify-between gap-3 px-4 py-3">
									<h3 class="text-sm font-semibold tracking-tight">{group.title}</h3>
									<span class="shrink-0 text-xs text-muted-foreground">
										{t('analytics.endpoint.row_legend')}
									</span>
								</header>
								<ol class="flex max-h-72 flex-col gap-3 overflow-y-auto px-4 py-3">
									{#each group.rows as row (row.key)}
										<li class="flex min-w-0 flex-col gap-1.5">
											<span class="flex min-w-0 items-center justify-between gap-3 text-sm">
												<span class="truncate" title={row.label}>{row.label}</span>
												<span class="shrink-0 text-muted-foreground tabular-nums">
													{count(row.requests)} · {count(row.ips)} IP
												</span>
											</span>
											<span class="block h-0.5 overflow-hidden rounded-full bg-muted">
												<i
													class="lp-chart-bar block h-full rounded-full bg-primary"
													style="width: {(row.requests / top) * 100}%"></i>
											</span>
										</li>
									{/each}
								</ol>
							</section>
						{/each}
					</div>

					<RecentVisitors
						bind:country
						visitors={data.visitors}
						title={t('analytics.endpoint.top_ips')}
						subtitle={t('analytics.endpoint.top_ips_sub', {
							shown: data.visitors.length,
							total: data.ips,
						})} />
				{/if}
			{/if}
		</div>
	</Sheet.Content>
</Sheet.Root>

<style>
	.groups {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(min(300px, 100%), 1fr));
		gap: 12px;
		align-items: start;
	}
</style>
