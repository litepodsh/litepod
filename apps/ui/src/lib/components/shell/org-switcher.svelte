<script lang="ts">
	import SearchableMenu from '#lib/components/custom/searchable-menu.svelte';
	import { sidebarSide } from '#lib/state/sidebar-side.svelte.js';
	import { goto } from '$app/navigation';
	import * as ContextMenu from '#lib/components/ui/context-menu/index.js';
	import * as Command from '#lib/components/ui/command/index.js';
	import * as Popover from '#lib/components/ui/popover/index.js';
	import * as Sidebar from '#lib/components/ui/sidebar/index.js';
	import { Skeleton } from '#lib/components/ui/skeleton/index.js';
	import { useSidebar } from '#lib/components/ui/sidebar/index.js';
	import ChevronsUpDownIcon from '@lucide/svelte/icons/chevrons-up-down';
	import PencilIcon from '@lucide/svelte/icons/pencil';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import UsersIcon from '@lucide/svelte/icons/users';
	import type { OrganizationDto } from '#lib/clients/organization-client.js';
	import {
		organizationPathFor,
		setSelectedOrganizationId,
	} from '#lib/utils/selected-organization.js';
	import OrganizationIcon from '#lib/components/organization-icon.svelte';
	import { isOrganizationIconUrl } from '#lib/utils/organization-icons.js';
	import OrganizationEditDialog from '#lib/components/organizations/organization-edit-dialog.svelte';
	import { t } from '#lib/i18n/index.svelte.js';

	let {
		organizations = $bindable<OrganizationDto[]>([]),
		active,
		loading = false,
	}: {
		organizations?: OrganizationDto[];
		active: OrganizationDto | null;
		loading?: boolean;
	} = $props();

	const sidebar = useSidebar();

	let open = $state(false);
	let query = $state('');
	let editDialogOpen = $state(false);
	let editingOrganization = $state<OrganizationDto | null>(null);

	// Keep the current organization first, then sort the rest alphabetically.
	const ordered = $derived(
		[...organizations].sort(
			(a, b) =>
				Number(b.id === active?.id) - Number(a.id === active?.id) || a.name.localeCompare(b.name),
		),
	);
	// The list filters as you type; Enter picks the highlighted (first) match.
	const matches = $derived.by(() => {
		const needle = query.trim().toLowerCase();
		return needle
			? ordered.filter((organization) => organization.name.toLowerCase().includes(needle))
			: ordered;
	});

	function selectOrganization(organization: OrganizationDto) {
		open = false;
		setSelectedOrganizationId(organization.id);
		// Keep the section (`?tab=`); other params (a server id) belong to the old org.
		const tab = new URLSearchParams(window.location.search).get('tab');
		const path = organizationPathFor(window.location.pathname, organization.id);
		window.location.assign(tab ? `${path}?tab=${encodeURIComponent(tab)}` : path);
	}

	function applyUpdate(updated: OrganizationDto) {
		organizations = organizations.map((organization) =>
			organization.id === updated.id ? updated : organization,
		);
	}
</script>

{#snippet identity(organization: OrganizationDto)}
	<span
		class="lp-raised flex size-8 shrink-0 items-center justify-center overflow-hidden rounded-[9px] {organization.icon_bg
			? ''
			: 'bg-primary text-primary-foreground'}">
		<OrganizationIcon
			icon={organization.icon}
			bg={organization.icon_bg}
			class={isOrganizationIconUrl(organization.icon) ? 'size-full' : 'size-5'} />
	</span>
	<span class="grid min-w-0 flex-1 text-start leading-tight">
		<span class="truncate font-medium">{organization.name}</span>
		<span class="truncate text-xs text-muted-foreground">{organization.plan}</span>
	</span>
{/snippet}

<Popover.Root bind:open>
	<Popover.Trigger>
		{#snippet child({ props })}
			<Sidebar.MenuButton
				{...props}
				size="lg"
				class="lp-raised gap-2.5 rounded-[14px] bg-card data-[state=open]:lp-well data-[state=open]:bg-sidebar-accent focus-visible:outline-2 focus-visible:outline-ring">
				{#if active}
					{@render identity(active)}
				{:else if loading}
					<Skeleton class="size-8 shrink-0 rounded-md" />
					<Skeleton class="h-4 flex-1" />
					<span class="sr-only">{t('common.common.loading')}</span>
				{:else}
					<span class="flex-1 truncate text-muted-foreground"
						>{t('organizations.switcher.none')}</span>
				{/if}
				<ChevronsUpDownIcon
					class="ms-auto size-4 {open ? 'text-foreground' : 'text-muted-foreground'}" />
			</Sidebar.MenuButton>
		{/snippet}
	</Popover.Trigger>
	<SearchableMenu
		onSearch={(value) => {
			query = value;
			return matches[0]?.id ?? '';
		}}
		placeholder={t('organizations.switcher.search')}
		side={sidebar.isMobile ? 'bottom' : sidebarSide.current === 'left' ? 'right' : 'left'}>
		{#if matches.length === 0}
			<p role="status" class="py-6 text-center text-sm text-muted-foreground">
				{t('organizations.switcher.no_match')}
			</p>
		{:else}
			<Command.Group aria-label={t('organizations.list.title')}>
				{#each matches as organization (organization.id)}
					<ContextMenu.Root>
						<ContextMenu.Trigger class="w-full">
							<Command.Item
								value={organization.id}
								onSelect={() => selectOrganization(organization)}
								data-checked={organization.id === active?.id}
								aria-current={organization.id === active?.id}
								class="gap-2.5 p-2">
								{@render identity(organization)}
							</Command.Item>
						</ContextMenu.Trigger>
						<ContextMenu.Content>
							<ContextMenu.Item
								onclick={() => {
									open = false;
									editingOrganization = organization;
									editDialogOpen = true;
								}}>
								<PencilIcon class="mr-2 size-4" />
								{t('organizations.edit.title')}
							</ContextMenu.Item>
						</ContextMenu.Content>
					</ContextMenu.Root>
				{/each}
			</Command.Group>
		{/if}
		<Command.Separator class="my-1" />
		<Command.Group>
			<Command.Item
				value="__all"
				class="gap-2.5 px-4"
				onSelect={() => {
					open = false;
					void goto('/organizations');
				}}>
				<UsersIcon class="size-4" />
				<span class="text-muted-foreground">{t('organizations.switcher.all')}</span>
			</Command.Item>
			<Command.Item
				value="__add"
				class="gap-2.5 px-4"
				onSelect={() => {
					open = false;
					void goto('/organizations/add');
				}}>
				<PlusIcon class="size-4" />
				<span class="text-muted-foreground">{t('organizations.list.add')}</span>
			</Command.Item>
		</Command.Group>
	</SearchableMenu>
</Popover.Root>

<OrganizationEditDialog
	bind:open={editDialogOpen}
	organization={editingOrganization}
	onSaved={applyUpdate} />
