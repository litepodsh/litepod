<script lang="ts">
	import MetricsHistoryExplorer from '#lib/components/metrics/metrics-history-explorer.svelte';
	import { getApplicationMetricsHistory } from '#lib/clients/container-metrics-client.js';

	let {
		organizationId,
		projectId,
		environmentId,
		applicationId,
		replicaServers,
		containerName = '',
		onContainerChange,
	}: {
		organizationId: string;
		projectId: string;
		environmentId: string;
		applicationId: string;
		replicaServers?: { id: string; name: string }[];
		containerName?: string;
		onContainerChange?: (name: string) => void;
	} = $props();
</script>

<section class="flex min-w-0 flex-col gap-4" data-testid="application-metrics-tab">
	<MetricsHistoryExplorer
		{replicaServers}
		{containerName}
		{onContainerChange}
		initialRange="1h"
		load={(window) =>
			getApplicationMetricsHistory(
				organizationId,
				projectId,
				environmentId,
				applicationId,
				window,
			)} />
</section>
