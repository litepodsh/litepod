<script lang="ts">
	import { Handle, Position } from '@xyflow/svelte';
	import GlobeIcon from '@lucide/svelte/icons/globe';
	import type { Snippet } from 'svelte';
	import type { EnvironmentNodeData } from '#lib/utils/environment-graph.js';
	import { t } from '#lib/i18n/index.svelte.js';

	let {
		data,
	}: {
		data: EnvironmentNodeData & {
			resource: Snippet<[string]>;
			applicationHref: (id: string) => string;
		};
	} = $props();
</script>

{#if data.kind === 'domain'}
	<a
		class="nodrag nopan flex h-10 w-48 items-center gap-2.5 rounded-md border bg-card px-3 text-sm hover:border-foreground/40 focus-visible:outline-ring"
		href={`${data.applicationHref(data.applicationId)}?tab=domains`}
		title={data.host}
		aria-label={t('projects.environment.domain_settings', { host: data.host })}>
		<GlobeIcon class="size-4 shrink-0 text-muted-foreground" />
		<span class="truncate">{data.host}</span>
	</a>
{:else}
	{@render data.resource(data.applicationId)}
	<Handle type="target" position={Position.Left} class="environment-handle" />
{/if}
<Handle type="source" position={Position.Right} class="environment-handle" />
