<script lang="ts">
	import type { Snippet } from 'svelte';
	import { mode } from 'mode-watcher';
	import { Background, BackgroundVariant, Controls, SvelteFlow, type Node } from '@xyflow/svelte';
	import '@xyflow/svelte/dist/style.css';
	import { buildEnvironmentGraph, type EnvironmentNodeData } from '#lib/utils/environment-graph.js';
	import type {
		ApplicationDto,
		DeploymentDto,
		LinkedApplicationDto,
	} from '#lib/clients/project-client.js';
	import EnvironmentCanvasNode from './environment-canvas-node.svelte';
	import { t } from '#lib/i18n/index.svelte.js';

	let {
		applications,
		deployments,
		consumers,
		applicationHref,
		resource,
	}: {
		applications: ApplicationDto[];
		deployments: Record<string, DeploymentDto>;
		consumers: Record<string, LinkedApplicationDto[]>;
		applicationHref: (id: string) => string;
		resource: Snippet<[string]>;
	} = $props();

	type CanvasNode = Node<
		EnvironmentNodeData & { resource: typeof resource; applicationHref: typeof applicationHref }
	>;
	const nodeTypes = { environment: EnvironmentCanvasNode };
	const fit = { padding: 0.18, maxZoom: 1 };
	const graph = $derived(buildEnvironmentGraph(applications, deployments, consumers));
	let nodes = $state.raw<CanvasNode[]>([]);
	const moved = new Map<string, CanvasNode['position']>();
	$effect(() => {
		nodes = graph.nodes.map((node) => ({
			...node,
			position: moved.get(node.id) ?? node.position,
			data: { ...node.data, resource, applicationHref },
		}));
	});
</script>

<div
	class="environment-canvas relative h-[max(24rem,calc(100dvh-18rem))] overflow-hidden rounded-lg border bg-background sm:h-[max(26rem,calc(100dvh-15rem))]">
	<SvelteFlow
		bind:nodes
		edges={graph.edges}
		{nodeTypes}
		colorMode={mode.current}
		fitView
		fitViewOptions={fit}
		minZoom={0.3}
		maxZoom={1.6}
		nodesConnectable={false}
		elementsSelectable={false}
		nodesFocusable={false}
		edgesFocusable={false}
		onnodedragstop={({ targetNode }) => {
			if (targetNode) moved.set(targetNode.id, targetNode.position);
		}}
		zoomOnScroll={false}
		zoomActivationKey={['Meta', 'Control']}
		proOptions={{ hideAttribution: true }}>
		<Background variant={BackgroundVariant.Dots} gap={22} size={1} patternColor="var(--border)" />
		<Controls
			showLock={false}
			orientation="horizontal"
			position="bottom-left"
			fitViewOptions={fit}
			aria-label={t('projects.environment.canvas_controls')} />
	</SvelteFlow>
</div>

<style>
	.environment-canvas :global(.svelte-flow) {
		--xy-background-color: var(--background);
		--xy-edge-stroke: var(--muted-foreground);
		--xy-edge-stroke-width: 1.5;
		--xy-controls-button-background-color: var(--card);
		--xy-controls-button-background-color-hover: var(--accent);
		--xy-controls-button-color: var(--foreground);
		--xy-controls-button-border-color: var(--border);
	}
	.environment-canvas :global(.environment-handle) {
		visibility: hidden;
	}
	.environment-canvas :global(.environment-private-edge .svelte-flow__edge-path) {
		stroke: var(--primary);
		stroke-dasharray: 5 4;
	}
	.environment-canvas :global(.svelte-flow__controls) {
		overflow: hidden;
		border: 1px solid var(--border);
		border-radius: 0.375rem;
		box-shadow: none;
	}
	.environment-canvas :global(.svelte-flow__controls-button) {
		width: 2.25rem;
		height: 2.25rem;
	}
</style>
