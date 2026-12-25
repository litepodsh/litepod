<script lang="ts">
	import type { Snippet } from 'svelte';
	import ChartDither from '#lib/components/custom/chart-dither.svelte';
	import { cn } from '#lib/utils.js';
	import { i18n, t } from '#lib/i18n/index.svelte.js';

	type Series = { label: string; color: string; values: (number | null)[]; dashed?: boolean };
	let {
		title,
		ts,
		series,
		format,
		legend = false,
		max,
		class: className,
		summary,
		detail,
		hover = $bindable(null),
		onzoom,
	}: {
		title: string;
		ts: number[];
		series: Series[];
		format: (value: number) => string;
		legend?: boolean;
		max?: number;
		class?: string;
		summary?: Snippet;
		detail?: Snippet<[number]>;
		hover?: number | null;
		onzoom?: (first: number, last: number) => void;
	} = $props();

	const uid = $props.id();
	const W = 1000,
		H = 300;
	function nice(value: number) {
		if (value <= 0) return 1;
		const magnitude = 10 ** Math.floor(Math.log10(value));
		return (
			([1, 1.5, 2, 2.5, 3, 4, 5, 6, 8, 10].find((s) => s * magnitude >= value) ?? 10) * magnitude
		);
	}
	let top = $derived(
		max ?? nice(Math.max(0, ...series.flatMap((s) => s.values.filter((v) => v !== null)))),
	);
	let n = $derived(ts.length);
	const x = (i: number) => (n <= 1 ? W / 2 : (i / (n - 1)) * W);
	const y = (v: number) => H - (Math.min(v, top) / top) * H;

	// Keep gaps between samples. A round line cap makes a lone observation visible.
	function path(values: (number | null)[], area: boolean) {
		let d = '';
		let start = 0;
		values.forEach((v, i) => {
			if (v === null) return;
			const point = `${x(i).toFixed(1)},${y(v).toFixed(1)}`;
			if (values[i - 1] == null) {
				start = i;
				d += 'M' + point;
			} else d += 'L' + point;
			if (values[i + 1] == null) {
				if (area) d += `L${x(i)},${H}L${x(start)},${H}Z`;
				else if (i === start) d += 'h0';
			}
		});
		return d;
	}
	let ticks = $derived(
		[1, 0.75, 0.5, 0.25, 0]
			.map((f) => top * f)
			.filter((v, i, all) => !all.slice(i + 1).some((w) => format(v) === format(w))),
	);
	let xTicks = $derived(
		n < 2
			? []
			: Array.from({ length: Math.min(n, 5) }, (_, i) =>
					Math.round((i * (n - 1)) / Math.min(n - 1, 4)),
				),
	);
	let spanMs = $derived(n > 1 ? ts[n - 1] - ts[0] : 0);
	function timeLabel(ms: number, full = false) {
		return new Date(ms).toLocaleString(i18n.locale, {
			...(full || spanMs > 2 * 86400000 ? { month: 'short', day: 'numeric' } : {}),
			...(full || spanMs <= 2 * 86400000
				? { hour: '2-digit', minute: '2-digit', hourCycle: 'h23' }
				: {}),
		});
	}
	function stats(values: (number | null)[]) {
		const known = values.filter((v) => v !== null);
		return known.length
			? [known.at(-1)!, Math.min(...known), Math.max(...known)]
			: [null, null, null];
	}

	let drag = $state<number | null>(null);
	function track(event: PointerEvent) {
		const box = (event.currentTarget as HTMLElement).getBoundingClientRect();
		const f = Math.min(1, Math.max(0, (event.clientX - box.left) / box.width));
		hover = n ? Math.round(f * (n - 1)) : null;
	}
	function start(event: PointerEvent) {
		if (event.button !== 0 || !event.isPrimary) return;
		track(event);
		if (!onzoom) return;
		drag = hover;
		(event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
	}
	function finish(event: PointerEvent) {
		if (drag === null || !event.isPrimary) return;
		track(event);
		if (hover !== null && hover !== drag) onzoom?.(Math.min(drag, hover), Math.max(drag, hover));
		drag = null;
	}
</script>

<section class={cn('panel flex min-w-0 flex-col rounded-xl border bg-card p-4', className)}>
	<header class="mb-5 flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
		<h3 class="text-sm font-semibold">{title}</h3>
		{@render summary?.()}
	</header>
	<div
		class="grid min-w-0 grid-cols-[auto_minmax(0,1fr)] gap-x-3 text-xs text-muted-foreground tabular-nums">
		<div class="relative text-right" class:w-16={!!onzoom} class:compact={!!onzoom}>
			{#each ticks as tick}
				<span
					class="absolute right-0 -translate-y-1/2 whitespace-nowrap"
					style:top="{(y(tick) / H) * 100}%">{format(tick)}</span>
				<span class="invisible block whitespace-nowrap" aria-hidden="true">{format(tick)}</span>
			{/each}
		</div>
		<!-- svelte-ignore a11y_no_static_element_interactions (zoom also available through date controls) -->
		<div
			class="plot relative h-40 min-w-0 cursor-crosshair touch-pan-y select-none"
			class:compact={!!onzoom}
			onpointermove={track}
			onpointerdown={start}
			onpointerup={finish}
			onpointercancel={() => {
				drag = null;
				hover = null;
			}}
			onpointerleave={() => {
				if (drag === null) hover = null;
			}}>
			<svg
				viewBox="0 0 {W} {H}"
				role="img"
				aria-label={title}
				preserveAspectRatio="none"
				class="absolute inset-0 size-full overflow-visible">
				{#each ticks as tick}
					<line
						x1="0"
						x2={W}
						y1={y(tick)}
						y2={y(tick)}
						class="stroke-border"
						stroke-dasharray={tick ? '3 4' : undefined}
						vector-effect="non-scaling-stroke" />
				{/each}
				{#each series as s, index (s.label)}
					<g class={s.color}>
						{#if index === 0}
							<defs>
								<ChartDither id="{uid}-dots" area />
								<linearGradient id="{uid}-fade" x1="0" y1="0" x2="0" y2="1">
									<stop stop-color="white" />
									<stop offset="1" stop-color="white" stop-opacity=".12" />
								</linearGradient>
								<mask id="{uid}-mask" maskContentUnits="objectBoundingBox">
									<rect width="1" height="1" fill="url(#{uid}-fade)" />
								</mask>
							</defs>
							<path d={path(s.values, true)} fill="url(#{uid}-dots)" mask="url(#{uid}-mask)" />
						{/if}
						<path
							d={path(s.values, false)}
							fill="none"
							stroke="currentColor"
							stroke-width={s.dashed ? 1.2 : 2}
							stroke-dasharray={s.dashed ? '5 4' : undefined}
							stroke-linejoin="round"
							stroke-linecap="round"
							vector-effect="non-scaling-stroke" />
					</g>
				{/each}
				{#if hover !== null}
					{#if drag !== null}
						<rect
							x={x(Math.min(drag, hover))}
							width={Math.abs(x(hover) - x(drag))}
							height={H}
							class="fill-primary/15" />
					{/if}
					<line
						x1={x(hover)}
						x2={x(hover)}
						y1="0"
						y2={H}
						class="stroke-foreground"
						vector-effect="non-scaling-stroke" />
				{/if}
			</svg>
			{#if hover !== null && hover < n && !onzoom}
				<div
					role="tooltip"
					class="pointer-events-none absolute top-1 z-10 w-max max-w-full rounded-lg border bg-popover px-3 py-2 text-popover-foreground shadow-md"
					style:left={hover < n / 2
						? `min(${(x(hover) / W) * 100}% + .5rem, 100% - min(100%, 13rem))`
						: undefined}
					style:right={hover >= n / 2
						? `min(${100 - (x(hover) / W) * 100}% + .5rem, 100% - min(100%, 13rem))`
						: undefined}
					style:width="min(100%,13rem)">
					{#if detail}
						{@render detail(hover)}
					{:else}
						<p class="mb-1 text-muted-foreground">{timeLabel(ts[hover], true)}</p>
						{#each series as s (s.label)}
							{@const v = s.values[hover]}
							<p class="flex items-center gap-2">
								<i class="h-0.5 w-3 rounded-full bg-current {s.color}"></i>
								<span>{s.label}</span><b class="ml-auto font-medium"
									>{v === null ? '—' : format(v)}</b>
							</p>
						{/each}
					{/if}
				</div>
			{/if}
		</div>
		<div class="col-start-2 mt-2 flex justify-between whitespace-nowrap text-[11px]">
			{#each xTicks as index, position}
				<span
					class:narrow-hide={xTicks.length > 3 &&
						position % 2 === 1 &&
						position !== xTicks.length - 1}>{timeLabel(ts[index])}</span>
			{/each}
		</div>
	</div>
	{#if legend}
		<table class="mt-3 w-full text-xs tabular-nums">
			<thead>
				<tr class="text-muted-foreground">
					<th class="pb-1 text-left font-medium">{t('analytics.dashboard.name')}</th>
					<th class="pb-1 text-right font-medium">{t('analytics.dashboard.last')}</th>
					<th class="pb-1 text-right font-medium">{t('analytics.dashboard.min')}</th>
					<th class="pb-1 text-right font-medium">{t('analytics.dashboard.max')}</th>
				</tr>
			</thead>
			<tbody>
				{#each series as s (s.label)}
					<tr class="border-t">
						<td class="py-1.5 pr-2"
							><span class="flex items-center gap-1.5"
								><i class="h-0.5 w-3 bg-current {s.color}"></i>{s.label}</span
							></td>
						{#each stats(s.values) as v}
							<td class="py-1 pl-1 text-right">{v === null ? '—' : format(v)}</td>
						{/each}
					</tr>
				{/each}
			</tbody>
		</table>
	{/if}
</section>

<style>
	.panel {
		container-type: inline-size;
	}
	.traffic .plot {
		height: 13rem;
	}
	.compact {
		height: 7.5rem;
	}
	@container (max-width: 440px) {
		.narrow-hide {
			display: none;
		}
	}
</style>
