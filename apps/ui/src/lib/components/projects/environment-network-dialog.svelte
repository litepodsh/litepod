<script lang="ts">
	import * as Dialog from '#lib/components/ui/dialog/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import {
		attachResourceNetwork,
		detachResourceNetwork,
		listResourceNetworks,
		type ResourceNetworkLinkDto,
	} from '#lib/clients/project-client.js';
	import { t } from '#lib/i18n/index.svelte.js';
	import { toast, toastError } from '#lib/utils/toast.js';
	import DatabaseNetworkSwitches from './database-network-switches.svelte';

	let {
		organizationId,
		projectId,
		environmentId,
		applicationId,
		name,
		href,
		onClose,
		onChange,
	}: {
		organizationId: string;
		projectId: string;
		environmentId: string;
		applicationId: string;
		name: string;
		href: string;
		onClose: () => void;
		onChange: () => void;
	} = $props();

	const scope = () => [organizationId, projectId, environmentId, applicationId] as const;
	let links = $state<ResourceNetworkLinkDto[]>([]);
	let loading = $state(true);
	let failed = $state(false);

	async function load() {
		loading = true;
		failed = false;
		try {
			links = (await listResourceNetworks(...scope())).linkable;
		} catch {
			failed = true;
		} finally {
			loading = false;
		}
	}

	$effect(() => {
		void load();
	});

	async function toggle(id: string, linked: boolean) {
		try {
			const change = linked ? attachResourceNetwork : detachResourceNetwork;
			links = (await change(...scope(), id)).linkable;
			onChange();
			toast.success(t('projects.environment.network_saved'));
		} catch (error) {
			toastError(error, t('projects.environment.network_save_failed'));
		}
	}
</script>

<Dialog.Root
	open
	onOpenChange={(open) => {
		if (!open) onClose();
	}}>
	<Dialog.Content>
		<Dialog.Header>
			<Dialog.Title>{t('projects.environment.networks_for', { name })}</Dialog.Title>
			<Dialog.Description
				>{t('projects.application_networks.database_networks_hint')}</Dialog.Description>
		</Dialog.Header>
		{#if failed}
			<div role="alert" class="flex flex-wrap items-center justify-between gap-2">
				<span>{t('projects.environment.network_load_failed')}</span>
				<Button size="sm" variant="outline" onclick={() => void load()}
					>{t('common.home.retry')}</Button>
			</div>
		{:else}
			<DatabaseNetworkSwitches {links} {loading} onToggle={toggle} />
		{/if}
		<Dialog.Footer>
			<Button href={`${href}?tab=environment`} variant="outline" size="sm">
				{t('projects.application.environment')}
			</Button>
		</Dialog.Footer>
	</Dialog.Content>
</Dialog.Root>
