<script lang="ts">
	import type { DeploymentHour } from '#lib/clients/project-client.js';
	import { cellMask } from '#lib/components/custom/chart-dither.svelte';
	import { t } from '#lib/i18n/index.svelte.js';

	let { hours }: { hours: DeploymentHour[] } = $props();

	const succeeded = $derived(hours.reduce((n, h) => n + h.succeeded, 0));
	const failed = $derived(hours.reduce((n, h) => n + h.failed, 0));
	const total = $derived(succeeded + failed);
	const rows = 5;
	const peak = $derived(Math.max(rows, ...hours.map((h) => h.succeeded + h.failed)));

	function cells({ succeeded, failed }: DeploymentHour) {
		// Reserve a cell for each outcome even when a busy hour sets a high scale.
		const filled = Math.ceil(((succeeded + failed) * rows) / peak);
		const errors = Math.ceil((failed * rows) / peak);
		const successes = succeeded ? Math.max(1, filled - errors) : 0;
		return { successes, errors: Math.min(errors, rows - successes) };
	}
</script>

<span class="flex items-baseline gap-1.5 text-muted-foreground">
	<strong class="text-2xl leading-none font-semibold tracking-tight text-foreground">
		{total}
	</strong>
	{total === 1 ? t('common.deployments.single') : t('common.deployments.multiple')}
	<span class="ms-auto">{t('common.metrics_history.range_24h')}</span>
</span>
<span class="flex h-10 gap-0.5" aria-hidden="true">
	{#each hours as hour, i (i)}
		{@const { successes, errors } = cells(hour)}
		<span class="flex flex-1 flex-col-reverse gap-0.5">
			{#each { length: rows } as _, row (row)}
				<span
					style:mask-image={row < successes
						? cellMask(row, successes)
						: cellMask(row - successes, errors)}
					class="flex-1 w-full rounded-[2px] {row < successes
						? 'bg-success'
						: row < successes + errors
							? 'bg-destructive'
							: 'bg-sidebar-foreground/10'}"></span>
			{/each}
		</span>
	{/each}
</span>
<span class="flex flex-wrap justify-between gap-1 text-muted-foreground">
	<span class="flex items-center gap-1.5">
		<span class="size-2 rounded-full bg-success"></span>
		{succeeded === 1
			? t('common.deployments.success_one')
			: t('common.deployments.success_count', { count: succeeded })}
	</span>
	<span class="flex items-center gap-1.5">
		<span class="size-2 rounded-full bg-destructive"></span>
		{failed === 1
			? t('common.deployments.failed_one')
			: t('common.deployments.failed_count', { count: failed })}
	</span>
</span>
