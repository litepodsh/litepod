<script lang="ts">
	import ServerIcon from '@lucide/svelte/icons/server';
	import {
		compactNumber,
		formatLatency,
		getOrganizationAnalytics,
	} from '#lib/clients/analytics-client.js';
	import { getServerMetricsHistory, totalSeries } from '#lib/clients/container-metrics-client.js';
	import { listServers } from '#lib/clients/server-client.js';
	import { getDeploymentActivity } from '#lib/clients/project-client.js';
	import DeploymentActivity from '#lib/components/deployments/deployment-activity.svelte';
	import { i18n, t } from '#lib/i18n/index.svelte.js';
	import { allowed } from '#lib/state/permissions.svelte.js';
	import { pollWhileVisible } from '#lib/utils/poll.js';
	import { serverGroups } from '#lib/utils/server-visibility.js';

	let {
		orgId,
		onNavigate,
		hideLocal,
		revision,
	}: {
		orgId: string;
		onNavigate: () => void;
		hideLocal: boolean;
		revision: number;
	} = $props();

	const key = 'lp-sidebar-widget';
	const labels = {
		'deployment-queue': 'menu.tabs.deployments',
		servers: 'menu.sidebar.widget_server',
		analytics: 'menu.sidebar.widget_traffic',
	} as const;
	type Widget = keyof typeof labels;
	const choices = $derived(
		(Object.keys(labels) as Widget[]).filter((w) => w !== 'servers' || allowed('server.read')),
	);
	function saved(): Widget {
		try {
			const value = localStorage.getItem(key);
			if (value === 'analytics' || value === 'servers') return value;
		} catch {
			/* Storage is optional. */
		}
		return 'deployment-queue';
	}
	let preferred = $state(saved());
	const selected = $derived(choices.includes(preferred) ? preferred : 'deployment-queue');

	function select(widget: Widget) {
		preferred = widget;
		try {
			localStorage.setItem(key, widget);
		} catch {
			/* Keep the selection in memory. */
		}
	}

	function move(event: KeyboardEvent, index: number) {
		if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
		event.preventDefault();
		const next = (index + (event.key === 'ArrowRight' ? 1 : -1) + choices.length) % choices.length;
		select(choices[next]);
		(event.currentTarget as HTMLButtonElement).parentElement
			?.querySelectorAll('button')
			[next].focus();
	}

	function percent(value: number | null | undefined, capacity: number | null | undefined) {
		return value != null && capacity && capacity > 0
			? Math.min(100, Math.round((100 * value) / capacity))
			: null;
	}

	async function load(widget: Widget) {
		if (widget === 'deployment-queue') {
			const hours = await getDeploymentActivity(orgId);
			return hours ? { widget, hours } : null;
		}
		if (widget === 'analytics') {
			const { series, totals } = await getOrganizationAnalytics(orgId, '24h');
			const peak = Math.max(1, ...series.map((p) => p.requests));
			const points = series
				.map(
					(p, i) =>
						`${(i * 200) / Math.max(1, series.length - 1)},${38 - (36 * p.requests) / peak}`,
				)
				.join(' ');
			return { widget, totals, points };
		}
		const localHidden = hideLocal;
		const { local, remote } = serverGroups(await listServers(orgId), localHidden);
		const servers = [...local, ...remote];
		const server =
			servers.find((s) => s.state === 'ready') ??
			servers.find((s) => s.state === 'degraded') ??
			servers[0];
		if (!server) return null;
		const history =
			server.state === 'ready' || server.state === 'degraded'
				? await getServerMetricsHistory(orgId, server.id, '1h').catch(() => null)
				: null;
		const host = history?.host.at(-1);
		const cores = host?.cpu_cores ?? server.facts.capacity.cpu_cores;
		const cpu = history ? totalSeries(history).cpuAvg.at(-1) : null;
		return {
			widget,
			server,
			cpu: percent(cpu, cores && cores * 100),
			ram: percent(host?.mem_used, host?.mem_total),
			disk: percent(host?.disk_used, host?.disk_total),
		};
	}

	let data = $state.raw<Awaited<ReturnType<typeof load>>>();
	$effect(() => {
		void selected;
		data = undefined;
	});
	const base = $derived(`/organizations/${encodeURIComponent(orgId)}`);
	const href = $derived(
		data?.widget === 'servers' && selected === 'servers'
			? `${base}/servers/${encodeURIComponent(data.server.id)}`
			: `${base}/${selected}`,
	);
	const uid = $props.id();

	$effect(() => {
		const widget = selected;
		if (widget === 'deployment-queue') void revision;
		let stale = false;
		let busy = false;
		async function refresh() {
			if (busy) return;
			busy = true;
			const result = await load(widget).catch(() => null);
			if (!stale) data = result;
			busy = false;
		}
		void refresh();
		const stop = pollWhileVisible(refresh, widget === 'deployment-queue' ? 300_000 : 60_000);
		return () => {
			stale = true;
			stop();
		};
	});
</script>

{#snippet meter(label: string, value: number | null, color: string, hint?: string)}
	<span class="grid grid-cols-[2.5rem_1fr_2.5rem] items-center gap-1" title={hint}>
		<span>{label}</span>
		<span class="segments h-3 bg-sidebar-foreground/10" aria-hidden="true">
			<span class="block h-full {color}" style:width="{value ?? 0}%"></span>
		</span>
		<span class="text-end font-medium text-foreground">{value === null ? '—' : value + '%'}</span>
	</span>
{/snippet}

<div
	class="mx-1 rounded-xl border border-sidebar-border bg-card text-xs tabular-nums text-muted-foreground">
	<a
		{href}
		onclick={onNavigate}
		title={t(labels[selected])}
		class="flex min-h-29 flex-col justify-between gap-2.5 rounded-xl px-3 pt-3 pb-1 transition-colors hover:bg-sidebar-accent focus-visible:outline-2 focus-visible:outline-sidebar-ring">
		{#if !data || data.widget !== selected}
			<strong class="text-sm text-foreground">{t(labels[selected])}</strong>
			<span class="my-auto" role="status"
				>{data === null ? t('common.home.unavailable') : t('common.common.loading')}</span>
		{:else if data.widget === 'deployment-queue'}
			<DeploymentActivity hours={data.hours} />
		{:else if data.widget === 'servers'}
			{@const ready = data.server.state === 'ready'}
			<span class="flex items-center gap-1.5">
				<ServerIcon class="size-4 shrink-0" />
				<strong class="truncate text-sm text-foreground">{data.server.name}</strong>
				<span class="ms-auto flex shrink-0 items-center gap-1">
					<span class="size-2 rounded-full {ready ? 'bg-success' : 'bg-warning'}"></span>
					{ready ? t('common.home.online') : t(`organizations.servers.${data.server.state}`)}
				</span>
			</span>
			{@render meter('CPU', data.cpu, 'bg-success', t('menu.sidebar.widget_cpu'))}
			{@render meter('RAM', data.ram, 'bg-chart-3')}
			{@render meter(t('servers.card.disk'), data.disk, 'bg-warning')}
		{:else}
			{@const totals = data.totals}
			<span class="flex items-baseline gap-1.5">
				<strong class="text-2xl leading-none font-semibold tracking-tight text-foreground"
					>{compactNumber(totals.requests, i18n.locale)}</strong>
				{t('analytics.dashboard.requests')}
				<span class="ms-auto">{t('common.metrics_history.range_24h')}</span>
			</span>
			<svg
				viewBox="0 0 200 40"
				preserveAspectRatio="none"
				aria-hidden="true"
				class="h-10 w-full text-chart-3">
				<defs
					><linearGradient id={uid} x2="0" y2="1">
						<stop stop-color="currentColor" stop-opacity=".32" />
						<stop offset="1" stop-color="currentColor" stop-opacity=".02" />
					</linearGradient></defs>
				<polygon points="0,40 {data.points} 200,40" fill="url(#{uid})" />
				<polyline
					points={data.points}
					fill="none"
					stroke="currentColor"
					stroke-width="2"
					stroke-linejoin="round" />
			</svg>
			<span class="flex justify-between">
				<span>p95 · {formatLatency(totals.p95_ms)}</span>
				<span
					>5xx · {totals.requests
						? (totals.errors_5xx / totals.requests).toLocaleString(i18n.locale, {
								style: 'percent',
								maximumFractionDigits: 2,
							})
						: '—'}</span>
			</span>
		{/if}
	</a>
	<div role="group" aria-label={t('menu.sidebar.widget')} class="flex justify-center pb-1">
		{#each choices as widget, i (widget)}
			<button
				type="button"
				aria-label={t(labels[widget])}
				title={t(labels[widget])}
				aria-pressed={widget === selected}
				onclick={() => select(widget)}
				onkeydown={(event) => move(event, i)}
				class="grid size-7 place-items-center rounded-md hover:bg-sidebar-accent focus-visible:outline-2 focus-visible:outline-sidebar-ring">
				<span
					class="h-1.5 rounded-full motion-safe:transition-all {widget === selected
						? 'w-4 bg-foreground'
						: 'w-1.5 bg-muted-foreground/65'}"></span>
			</button>
		{/each}
	</div>
</div>

<style>
	.segments {
		mask: repeating-linear-gradient(
			to right,
			black 0 calc(4% - 2px),
			transparent calc(4% - 2px) 4%
		);
	}
</style>
