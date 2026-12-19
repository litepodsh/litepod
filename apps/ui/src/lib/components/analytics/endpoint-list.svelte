<script lang="ts">
	import ChevronRightIcon from '@lucide/svelte/icons/chevron-right';
	import SearchIcon from '@lucide/svelte/icons/search';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import {
		compactNumber,
		endpointPath,
		formatLatency,
		type Analytics,
		type AnalyticsApp,
	} from '#lib/clients/analytics-client.js';
	import { i18n, t } from '#lib/i18n/index.svelte.js';

	let {
		data,
		appById,
		onpath,
		expanded = false,
	}: {
		data: Pick<Analytics, 'paths' | 'slow_paths'>;
		appById: Map<string, AnalyticsApp>;
		expanded?: boolean;
		onpath: (path: string, appId?: string) => void;
	} = $props();
	let slow = $state(false);
	let query = $state('');
	const path = $derived(endpointPath(query));
	const needle = $derived(
		(query.includes('://') ? (path ?? query) : query.split(/[?#]/)[0]).trim().toLowerCase(),
	);
	const rows = $derived(
		(slow ? data.slow_paths : data.paths).filter((row) => row.key.toLowerCase().includes(needle)),
	);
	const count = (v: number) => compactNumber(v, i18n.locale);
</script>

<section class="@container flex min-w-0 flex-col rounded-xl border bg-card">
	<header class="flex flex-wrap items-center justify-between gap-x-4 px-4 pt-2">
		<h3 class="text-sm font-semibold">{t('analytics.endpoint.endpoint')}</h3>
		<div class="flex gap-4 text-xs font-medium text-muted-foreground">
			{#each [false, true] as mode}
				<button
					type="button"
					aria-pressed={slow === mode}
					class="min-h-10 border-b border-transparent hover:text-foreground aria-pressed:border-primary aria-pressed:text-foreground"
					onclick={() => (slow = mode)}>
					{mode ? t('analytics.endpoint.slow') : t('analytics.endpoint.busy')}
				</button>
			{/each}
		</div>
	</header>
	<form
		class="flex items-center gap-2 px-4 py-2"
		onsubmit={(event) => {
			event.preventDefault();
			if (path) onpath(path);
		}}>
		<label class="relative min-w-0 flex-1">
			<SearchIcon
				class="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
			<Input
				type="search"
				bind:value={query}
				aria-label={t('analytics.endpoint.search')}
				placeholder={t('analytics.endpoint.search')}
				class="h-8 pl-8 text-sm" />
		</label>
		<Button type="submit" size="sm" variant="outline" disabled={!path}
			>{t('analytics.endpoint.inspect')}</Button>
	</form>
	<div class="overflow-auto overscroll-contain {expanded ? 'max-h-[60vh]' : 'max-h-52'}">
		<div
			class="sticky top-0 z-10 grid grid-cols-[1fr_5rem_4rem_3.5rem_1rem] gap-2 bg-card px-4 py-1 text-right text-xs text-muted-foreground @max-md:hidden">
			<span class="text-left">{t('analytics.dashboard.endpoint')}</span>
			<span>{t('analytics.dashboard.requests')}</span>
			<span>{t('analytics.dashboard.average')}</span>
			<span>{slow ? 'p95' : '5xx'}</span>
		</div>
		{#each rows as row}
			{@const app =
				'application_id' in row && row.application_id ? appById.get(row.application_id) : null}
			<button
				type="button"
				onclick={() => onpath(row.key, 'application_id' in row ? row.application_id : undefined)}
				title={row.key}
				class="grid min-h-11 w-full grid-cols-[minmax(0,1fr)_auto_1rem] items-center gap-x-2 border-t px-4 py-2 text-right text-[13px] tabular-nums hover:bg-muted/60 focus-visible:bg-muted @md:grid-cols-[minmax(0,1fr)_5rem_4rem_3.5rem_1rem]">
				<span class="min-w-0 break-all text-left">
					<span class="block font-mono @md:truncate">{row.key}</span>
					{#if app}<span class="block truncate text-xs text-muted-foreground"
							>{app.application.name}</span
						>{/if}
				</span>
				<span
					>{count(row.requests)}<span class="ml-1 @md:hidden"
						>{t('analytics.dashboard.requests').toLowerCase()}</span
					></span>
				<span
					class="text-muted-foreground @max-md:col-start-1 @max-md:row-start-2 @max-md:text-left @max-md:text-xs"
					><span class="mr-1 @md:hidden">{t('analytics.dashboard.average')}</span>{formatLatency(
						row.avg_ms,
					)}</span>
				<span class="text-muted-foreground @max-md:col-start-2 @max-md:row-start-2 @max-md:text-xs">
					{#if 'p95_ms' in row}<span class="mr-1 @md:hidden">p95</span>{formatLatency(row.p95_ms)}
					{:else}<span class:text-destructive={row.errors > 0}
							>{count(row.errors)}<span class="ml-1 @md:hidden">5xx</span></span
						>{/if}
				</span>
				<ChevronRightIcon
					class="size-4 text-muted-foreground @max-md:row-span-2 @max-md:row-start-1 @max-md:col-start-3" />
			</button>
		{:else}
			<p class="px-4 py-6 text-center text-sm text-muted-foreground">
				{path ? t('analytics.endpoint.no_match') : t('analytics.panel.no_rows')}
			</p>
		{/each}
	</div>
</section>
