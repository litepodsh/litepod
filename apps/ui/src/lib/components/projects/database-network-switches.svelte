<script lang="ts">
	import SkeletonRows from '#lib/components/custom/skeleton-rows.svelte';
	import { Label } from '#lib/components/ui/label/index.js';
	import { Switch } from '#lib/components/ui/switch/index.js';
	import type { ResourceNetworkLinkDto } from '#lib/clients/project-client.js';
	import { t } from '#lib/i18n/index.svelte.js';

	let {
		links,
		loading,
		onToggle,
	}: {
		links: ResourceNetworkLinkDto[];
		loading: boolean;
		onToggle: (resourceId: string, linked: boolean) => Promise<void>;
	} = $props();

	const id = $props.id();
	let pending = $state(false);

	async function toggle(link: ResourceNetworkLinkDto) {
		if (pending) return;
		pending = true;
		try {
			await onToggle(link.resource_application_id, !link.linked);
		} finally {
			pending = false;
		}
	}
</script>

{#if loading && !links.length}
	<SkeletonRows
		rows={1}
		height="h-16"
		label={t('projects.application_networks.loading_database_resources')} />
{:else if !links.length}
	<p class="rounded-lg border border-dashed p-4 text-sm text-muted-foreground">
		{t('projects.application_networks.no_database_resources')}
	</p>
{:else}
	<div class="divide-y rounded-lg border">
		{#each links as link (link.resource_application_id)}
			<div class="flex items-center justify-between gap-3 px-3 py-2">
				<div class="min-w-0">
					<Label for={`${id}-${link.resource_application_id}`} class="cursor-pointer">
						{link.name}
					</Label>
					<p class="truncate font-mono text-xs text-muted-foreground">{link.network_name}</p>
				</div>
				<Switch
					id={`${id}-${link.resource_application_id}`}
					disabled={pending}
					bind:checked={() => link.linked, () => void toggle(link)} />
			</div>
		{/each}
	</div>
{/if}
