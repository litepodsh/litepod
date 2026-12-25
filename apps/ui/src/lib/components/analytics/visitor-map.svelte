<script lang="ts" module>
	import { geoEqualEarth, geoPath } from 'd3-geo';
	import { feature } from 'topojson-client';
	import type { Feature, FeatureCollection, Geometry } from 'geojson';
	import type { GeometryCollection, Topology } from 'topojson-specification';
	import worldUrl from 'world-atlas/countries-50m.json?url';
	import { atlasAlpha2 } from '#lib/utils/countries.js';

	const WIDTH = 960;
	const HEIGHT = 470;

	type Shape = { code: string | null; d: string };

	// Fetched once per page load and shared by every map.
	let atlas: Promise<Shape[]> | null = null;
	function loadAtlas(): Promise<Shape[]> {
		atlas ??= fetch(worldUrl)
			.then((response) => response.json() as Promise<Topology>)
			.then((topology) => {
				const collection = feature(
					topology,
					topology.objects.countries as GeometryCollection<{ name: string }>,
				) as FeatureCollection<Geometry, { name: string }>;
				// Antarctica only takes room; nobody browses from it.
				const land = collection.features.filter((country) => country.id !== '010');
				const projection = geoEqualEarth().fitExtent(
					[
						[4, 4],
						[WIDTH - 4, HEIGHT - 4],
					],
					{ type: 'FeatureCollection', features: land },
				);
				const path = geoPath(projection);
				return land.map((country: Feature<Geometry, { name: string }>) => ({
					code: atlasAlpha2(country.id, country.properties?.name),
					d: path(country) ?? '',
				}));
			})
			.catch((error) => {
				atlas = null;
				throw error;
			});
		return atlas;
	}
</script>

<script lang="ts">
	import PlusIcon from '@lucide/svelte/icons/plus';
	import MinusIcon from '@lucide/svelte/icons/minus';
	import RotateCcwIcon from '@lucide/svelte/icons/rotate-ccw';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import GlobeIcon from '@lucide/svelte/icons/globe';
	import XIcon from '@lucide/svelte/icons/x';
	import SegmentedSwitch from '#lib/components/custom/segmented-switch.svelte';
	import { Skeleton } from '#lib/components/ui/skeleton/index.js';
	import {
		compactNumber,
		type CountryEntry,
		type PathGroupEntry,
	} from '#lib/clients/analytics-client.js';
	import { countryName, flag } from '#lib/utils/countries.js';
	import { i18n, t } from '#lib/i18n/index.svelte.js';

	/** Where traffic comes from: a world choropleth beside a ranked country list. */
	let {
		countries,
		selected = $bindable(null),
	}: {
		countries: CountryEntry[] | PathGroupEntry[];
		/** Alpha-2 of the country the visitors list is narrowed to. */
		selected?: string | null;
	} = $props();

	/** Fill strength per step, mixed from the accent into the card color. */
	const STEPS = [24, 42, 60, 78, 100];

	let shapes = $state<Shape[] | null>(null);
	let failed = $state(false);
	$effect(() => {
		loadAtlas().then(
			(next) => (shapes = next),
			() => (failed = true),
		);
	});

	const locations = $derived(
		countries.map((row) =>
			'ips' in row
				? { code: row.key, audience: row.ips, requests: row.requests }
				: { code: row.code, audience: row.visitors, requests: row.requests },
		),
	);
	const audienceLabel = $derived(
		countries.length && 'ips' in countries[0]
			? t('analytics.endpoint.unique_ips')
			: t('analytics.geo.metric_visitors'),
	);
	type Metric = 'audience' | 'requests';
	// Bots and scripts have no visitor id: a site that only gets API calls shows requests.
	let hasVisitors = $derived(locations.some((country) => country.audience > 0));
	let metric = $state<Metric>('audience');
	let shown = $derived<Metric>(hasVisitors ? metric : 'requests');

	let byCode = $derived(new Map(locations.map((country) => [country.code, country])));
	let total = $derived(locations.reduce((sum, country) => sum + country[shown], 0));
	let max = $derived(Math.max(0, ...locations.map((country) => country[shown])));
	let ranked = $derived(
		locations
			.filter((country) => country[shown] > 0)
			.toSorted((a, b) => b[shown] - a[shown] || a.code.localeCompare(b.code)),
	);

	/** Log steps: a country with a tenth of the leader still reads as "a lot". */
	function step(value: number): number {
		if (value <= 0 || max <= 0) return -1;
		const ratio = Math.log1p(value) / Math.log1p(max);
		return Math.min(STEPS.length - 1, Math.floor(ratio * STEPS.length));
	}
	function fill(code: string | null): string {
		const entry = code ? byCode.get(code) : undefined;
		const index = entry ? step(entry[shown]) : -1;
		return index < 0 ? 'var(--empty)' : `var(--step-${index})`;
	}

	const count = (value: number) => compactNumber(value, i18n.locale);
	const share = (value: number) =>
		(total ? value / total : 0).toLocaleString(i18n.locale, {
			style: 'percent',
			maximumFractionDigits: 1,
		});
	const name = (code: string) => countryName(code, i18n.locale);

	let query = $state('');
	const normalize = (value: string) => value.toLowerCase().normalize('NFD').replace(/\p{M}/gu, '');
	const needle = $derived(normalize(query.trim()));
	const filtered = $derived(
		ranked.filter(({ code }) => normalize(`${name(code)} ${code}`).includes(needle)),
	);
	let highlight = $state<string | null>(null);
	let scale = $state(1);
	let cx = $state(WIDTH / 2),
		cy = $state(HEIGHT / 2);
	let drag = $state<{ x: number; y: number; cx: number; cy: number } | null>(null);
	let moved = false;
	const controls = $derived([
		{ icon: MinusIcon, label: t('analytics.geo.zoom_out'), next: scale / 2, disabled: scale === 1 },
		{ icon: PlusIcon, label: t('analytics.geo.zoom_in'), next: scale * 2, disabled: scale === 8 },
		{ icon: RotateCcwIcon, label: t('analytics.geo.reset'), next: 1, disabled: scale === 1 },
	]);
	function center(x: number, y: number) {
		const dx = WIDTH / (2 * scale),
			dy = HEIGHT / (2 * scale);
		cx = Math.max(dx, Math.min(WIDTH - dx, x));
		cy = Math.max(dy, Math.min(HEIGHT - dy, y));
	}
	function zoom(next: number) {
		scale = next;
		center(cx, cy);
		hover = null;
	}
	function pan(event: PointerEvent) {
		if (!drag || !event.isPrimary) return;
		const dx = event.clientX - drag.x,
			dy = event.clientY - drag.y;
		if (!moved && Math.hypot(dx, dy) < 4) return;
		moved = true;
		hover = null;
		const svg = event.currentTarget as SVGSVGElement;
		svg.setPointerCapture(event.pointerId);
		const units = WIDTH / (svg.getBoundingClientRect().width * scale);
		center(drag.cx - dx * units, drag.cy - dy * units);
	}

	// Pointer tooltip, positioned in the map box's own percent space.
	let hover = $state<{ code: string; x: number; y: number } | null>(null);
	let box = $state<HTMLDivElement>();
	function track(event: PointerEvent, code: string | null) {
		if (!code || !box || drag) {
			hover = null;
			return;
		}
		const rect = box.getBoundingClientRect();
		hover = {
			code,
			x: ((event.clientX - rect.left) / rect.width) * 100,
			y: ((event.clientY - rect.top) / rect.height) * 100,
		};
	}
	let hovered = $derived(hover ? byCode.get(hover.code) : undefined);
	/** Drawn last so neighbors never paint over the outline. */
	let outlined = $derived(
		(shapes ?? []).filter(
			(shape) =>
				!!shape.code &&
				(shape.code === selected || shape.code === hover?.code || shape.code === highlight),
		),
	);

	function toggle(code: string | null) {
		if (!code || !byCode.has(code)) return;
		selected = selected === code ? null : code;
	}
</script>

<section
	class="map @container flex min-w-0 flex-col rounded-xl border bg-card"
	style:--empty="color-mix(in oklch, var(--muted-foreground) 22%, var(--card))"
	style:--step-0="color-mix(in oklch, var(--primary) {STEPS[0]}%, var(--card))"
	style:--step-1="color-mix(in oklch, var(--primary) {STEPS[1]}%, var(--card))"
	style:--step-2="color-mix(in oklch, var(--primary) {STEPS[2]}%, var(--card))"
	style:--step-3="color-mix(in oklch, var(--primary) {STEPS[3]}%, var(--card))"
	style:--step-4="color-mix(in oklch, var(--primary) {STEPS[4]}%, var(--card))">
	<header class="flex flex-wrap items-center justify-between gap-3 border-b px-4 py-3">
		<div class="flex min-w-0 flex-wrap items-center gap-2.5">
			<h2 class="text-sm font-semibold tracking-tight">{t('analytics.geo.title')}</h2>
			{#if selected}
				<button
					type="button"
					class="flex items-center gap-1.5 rounded-full corner-soft border bg-muted px-2.5 py-0.5 text-xs hover:border-foreground/25"
					onclick={() => (selected = null)}
					aria-label={t('analytics.geo.clear_filter')}>
					<span aria-hidden="true">{flag(selected)}</span>
					{name(selected)}
					<XIcon class="size-3 text-muted-foreground" />
				</button>
			{/if}
		</div>
		{#if hasVisitors}
			<SegmentedSwitch
				items={[
					{ value: 'audience', label: audienceLabel },
					{ value: 'requests', label: t('analytics.geo.metric_requests') },
				]}
				bind:value={metric}
				label={t('analytics.geo.metric')}
				class="w-full @2xl:w-64" />
		{/if}
	</header>

	<div class="grid min-w-0 @3xl:grid-cols-[minmax(0,1fr)_20rem]">
		<div
			class="relative flex min-w-0 flex-col justify-center gap-2 bg-muted/20 p-3 @2xl:p-4"
			bind:this={box}>
			{#if failed}
				<div class="grid aspect-[960/470] place-items-center text-sm text-muted-foreground">
					{t('analytics.geo.map_failed')}
				</div>
			{:else if !shapes}
				<Skeleton class="aspect-[960/470] w-full rounded-xl" />
			{:else}
				<div
					class="flex items-center justify-end gap-1 @2xl:absolute @2xl:top-2 @2xl:right-3 @2xl:z-10">
					{#each controls as control}
						<Button
							size="icon-sm"
							variant="outline"
							class="size-10 bg-card @2xl:size-8"
							aria-label={control.label}
							title={control.label}
							disabled={control.disabled}
							onclick={() => zoom(control.next)}><control.icon class="size-4" /></Button>
					{/each}
				</div>
				<svg
					viewBox="{cx - WIDTH / scale / 2} {cy - HEIGHT / scale / 2} {WIDTH / scale} {HEIGHT /
						scale}"
					class="block aspect-[960/470] w-full overflow-hidden select-none"
					class:zoomed={scale > 1}
					onpointerdown={(event) => {
						moved = false;
						if (scale > 1 && event.button === 0 && event.isPrimary)
							drag = { x: event.clientX, y: event.clientY, cx, cy };
					}}
					onpointermove={pan}
					onpointerup={() => (drag = null)}
					onpointercancel={() => (drag = null)}
					role="group"
					aria-label={t('analytics.geo.map_aria')}
					onpointerleave={() => {
						hover = null;
						if (!moved) drag = null;
					}}>
					{#each shapes as shape, index (index)}
						{@const entry = shape.code ? byCode.get(shape.code) : undefined}
						{#if shape.code && entry}
							{@const code = shape.code}
							<path
								d={shape.d}
								fill={fill(code)}
								class="country active"
								class:dimmed={!!selected && code !== selected}
								role="button"
								tabindex="0"
								aria-pressed={code === selected}
								aria-label="{name(code)}: {count(entry[shown])}"
								onpointermove={(event) => track(event, code)}
								onpointerleave={() => (hover = null)}
								onclick={() => {
									if (!moved) toggle(code);
								}}
								onkeydown={(event) => {
									if (event.key === 'Enter' || event.key === ' ') {
										event.preventDefault();
										toggle(code);
									}
								}} />
						{:else}
							<path
								d={shape.d}
								fill="var(--empty)"
								class="country"
								class:dimmed={!!selected}
								aria-hidden="true"
								onpointermove={(event) => track(event, null)} />
						{/if}
					{/each}
					{#each outlined as shape, index (index)}
						<path
							d={shape.d}
							class="boundary"
							class:selected={shape.code === selected}
							aria-hidden="true" />
					{/each}
				</svg>
				{#if countries.length === 0}
					<div class="pointer-events-none absolute inset-0 grid place-items-center p-6">
						<div
							class="flex max-w-xs flex-col items-center gap-2 rounded-xl border bg-card px-4 py-3 text-center">
							<GlobeIcon class="size-4 text-muted-foreground" />
							<p class="text-sm font-medium">{t('analytics.geo.empty_title')}</p>
							<p class="text-xs text-muted-foreground">{t('analytics.geo.empty_body')}</p>
						</div>
					</div>
				{/if}
			{/if}

			{#if hover && hovered}
				<div
					role="tooltip"
					class="pointer-events-none absolute z-10 w-max min-w-40 max-w-48 -translate-x-1/2 -translate-y-[calc(100%+12px)] rounded-xl border bg-popover px-3 py-2 text-xs text-popover-foreground shadow-md"
					style="left: clamp(6rem, {hover.x}%, calc(100% - 6rem)); top: {hover.y}%">
					<p class="flex items-center gap-1.5 text-sm font-semibold">
						<span aria-hidden="true">{flag(hovered.code)}</span>{name(hovered.code)}
					</p>
					<dl class="mt-1 grid grid-cols-[auto_auto] gap-x-4 gap-y-0.5 tabular-nums">
						<dt class="text-muted-foreground">{audienceLabel}</dt>
						<dd class="text-right">{count(hovered.audience)}</dd>
						<dt class="text-muted-foreground">{t('analytics.geo.metric_requests')}</dt>
						<dd class="text-right">{count(hovered.requests)}</dd>
						<dt class="text-muted-foreground">{t('analytics.geo.share')}</dt>
						<dd class="text-right">{share(hovered[shown])}</dd>
					</dl>
				</div>
			{/if}

			<div
				class="mt-2 flex flex-wrap items-center justify-between gap-x-4 gap-y-2 text-[11px] text-muted-foreground">
				<div class="flex items-center gap-2" aria-hidden="true">
					<span>{t('analytics.geo.legend_less')}</span>
					<span class="flex gap-0.5">
						{#each STEPS as _, index (index)}
							<i class="block h-2 w-5 rounded-[3px]" style="background: var(--step-{index})"></i>
						{/each}
					</span>
					<span>{t('analytics.geo.legend_more')}</span>
					<i class="ml-2 block h-2 w-5 rounded-[3px]" style="background: var(--empty)"></i>
					<span>{t('analytics.geo.legend_none')}</span>
				</div>
				<a
					href="https://db-ip.com"
					target="_blank"
					rel="noopener noreferrer"
					class="underline-offset-4 hover:text-foreground hover:underline">
					{t('analytics.geo.attribution')}
				</a>
			</div>
		</div>

		<div class="flex min-w-0 flex-col border-t @3xl:border-t-0 @3xl:border-l @3xl:[contain:size]">
			{#if ranked.length > 0}
				<div class="px-4 pt-4">
					<Input
						type="search"
						class="h-8 text-sm"
						bind:value={query}
						aria-label={t('analytics.geo.find')}
						placeholder={t('analytics.geo.find')} />
				</div>
			{/if}
			<p class="flex items-baseline justify-between px-4 pt-3 pb-2 text-xs text-muted-foreground">
				<span>{t('analytics.geo.countries_count', { count: filtered.length })}</span>
				<span class="tabular-nums">
					{shown === 'audience' ? audienceLabel : t('analytics.geo.metric_requests')}
				</span>
			</p>
			{#if filtered.length === 0}
				<p class="px-5 pb-5 text-sm text-muted-foreground">{t('analytics.panel.no_rows')}</p>
			{:else}
				<ol
					class="flex max-h-72 flex-col overflow-auto overscroll-contain px-2 pb-2 @3xl:min-h-0 @3xl:max-h-none @3xl:flex-1">
					{#each filtered as country (country.code)}
						<li>
							<button
								type="button"
								class="group flex min-h-11 w-full min-w-0 flex-col justify-center gap-1 rounded-lg px-2 py-1 text-left transition-colors hover:bg-muted/60 {selected ===
									country.code || hover?.code === country.code
									? 'bg-muted'
									: ''}"
								aria-pressed={selected === country.code}
								onpointerenter={() => (highlight = country.code)}
								onpointerleave={() => (highlight = null)}
								onfocus={() => (highlight = country.code)}
								onblur={() => (highlight = null)}
								onclick={() => toggle(country.code)}>
								<span class="flex min-w-0 items-center justify-between gap-3 text-sm">
									<span class="flex min-w-0 items-center gap-2">
										<span class="text-base leading-none" aria-hidden="true"
											>{flag(country.code)}</span>
										<span class="truncate">{name(country.code)}</span>
									</span>
									<span class="flex shrink-0 items-baseline gap-2 tabular-nums">
										<span class="text-xs text-muted-foreground">{share(country[shown])}</span>
										<span class="min-w-10 text-right">{count(country[shown])}</span>
									</span>
								</span>
								<span class="block h-0.5 overflow-hidden rounded-full bg-muted">
									<i
										class="lp-chart-bar block h-full rounded-full bg-primary"
										style="width: {(country[shown] / Math.max(1, max)) * 100}%"></i>
								</span>
							</button>
						</li>
					{/each}
				</ol>
			{/if}
		</div>
	</div>
</section>

<style>
	.zoomed {
		touch-action: none;
		cursor: grab;
	}
	.zoomed:active {
		cursor: grabbing;
	}
	.country,
	.boundary {
		vector-effect: non-scaling-stroke;
	}
	.country {
		stroke: var(--card);
		stroke-width: 0.6;
		stroke-linejoin: round;
		transition:
			fill 160ms var(--lp-ease),
			opacity 160ms var(--lp-ease);
	}
	.country.active {
		cursor: pointer;
	}
	.country.active:focus-visible {
		stroke: var(--foreground);
		stroke-width: 1.4;
		outline: none;
	}
	.boundary {
		fill: none;
		stroke: var(--foreground);
		stroke-width: 1;
		stroke-linejoin: round;
		pointer-events: none;
	}
	.boundary.selected {
		stroke-width: 1.6;
	}
	.country.dimmed {
		opacity: 0.45;
	}
	@media (prefers-reduced-motion: reduce) {
		.country {
			transition: none;
		}
	}
</style>
