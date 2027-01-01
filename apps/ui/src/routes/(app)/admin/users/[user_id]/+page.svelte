<script lang="ts">
	import { formatDateTime, parseTimestamp } from '#lib/utils/date-time.js';
	import { page } from '$app/state';
	import { onMount } from 'svelte';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Skeleton } from '#lib/components/ui/skeleton/index.js';
	import AdminCopyField from '#lib/components/admin/admin-copy-field.svelte';
	import AdminSortHeader from '#lib/components/admin/admin-sort-header.svelte';
	import { createAdminTableSort } from '#lib/components/admin/admin-table-sort.svelte.js';
	import UserDisableDialog from '#lib/components/admin/user-disable-dialog.svelte';
	import ReactivationRequest from '#lib/components/admin/reactivation-request.svelte';
	import SecurityEventsTable from '#lib/components/admin/security-events-table.svelte';
	import UserMcpConnections from '#lib/components/admin/user-mcp-connections.svelte';
	import {
		adminOrganizationHref,
		listAdminOrganizations,
		listAdminUsers,
		startSupportView,
		type AdminOrganization,
		type UserWithOrgs,
	} from '#lib/clients/admin-users-client.js';
	import { nameCurrentCrumb } from '#lib/state/page-header.svelte.js';
	import { toastError } from '#lib/utils/toast.js';
	import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';
	import { t } from '#lib/i18n/index.svelte.js';

	let user = $state<UserWithOrgs | null>(null);
	let loading = $state(true);
	let toggling = $state<UserWithOrgs | null>(null);
	let switching = $state(false);
	let createdOrganizations = $state<AdminOrganization[]>([]);
	let createdOrganizationsFailed = $state(false);
	let loadFailed = $state(false);

	const sortValues = {
		organization: (org) => org.name,
		role: (org) => org.role_name,
		joined: (org) => parseTimestamp(org.joined_at),
	} satisfies Record<
		string,
		(org: UserWithOrgs['organizations'][number]) => string | number | null
	>;
	const sort = createAdminTableSort(sortValues, 'joined');
	const organizations = $derived(sort.rows(user?.organizations ?? []));

	onMount(async () => {
		const path = page.url.pathname;
		const userId = page.params.user_id!;
		try {
			const [users, created] = await Promise.allSettled([
				listAdminUsers(),
				listAdminOrganizations(userId),
			]);
			if (created.status === 'fulfilled') createdOrganizations = created.value;
			else createdOrganizationsFailed = true;
			if (users.status === 'fulfilled') {
				user = users.value.find((candidate) => candidate.id === userId) ?? null;
			} else loadFailed = true;
		} finally {
			loading = false;
			nameCurrentCrumb(user?.name ?? t('operations.users.not_found'), path);
		}
	});

	async function viewAsUser(userId: string) {
		switching = true;
		try {
			await startSupportView(userId);
			window.location.replace('/projects');
		} catch (error) {
			toastError(error, t('operations.users.support_failed'));
			switching = false;
		}
	}

	function applyDisabled(_userId: string, disabled: boolean) {
		if (user)
			user = { ...user, disabled, reactivation_requested_at: null, reactivation_message: null };
	}
</script>

<div class="flex min-w-0 flex-col gap-5 px-4 py-6 sm:px-6">
	<a
		href="/admin/users"
		class="text-muted-foreground hover:text-foreground inline-flex w-fit items-center gap-1.5 text-sm">
		<ArrowLeftIcon class="size-4" />
		{t('operations.users.title')}
	</a>

	{#if loading}
		<Skeleton class="h-24 w-full" />
		<Skeleton class="h-40 w-full" />
	{:else if loadFailed}
		<p role="alert" class="text-destructive text-sm">{t('operations.users.request_failed')}</p>
	{:else if !user}
		<p class="text-muted-foreground text-sm">{t('operations.users.not_found')}</p>
	{:else}
		<header class="flex flex-wrap items-start justify-between gap-3">
			<div class="min-w-0">
				<h1 class="truncate text-xl font-semibold tracking-tight">{user.name}</h1>
				<p class="text-muted-foreground text-sm">{user.email}</p>
			</div>
			<div class="flex flex-wrap items-center gap-2">
				<Badge variant={user.disabled ? 'destructive' : 'secondary'}>
					{user.disabled
						? t('operations.users.status_disabled')
						: t('operations.users.status_active')}
				</Badge>
				{#if user.is_sysadmin}
					<Badge variant="default">{t('operations.users.sysadmin')}</Badge>
				{:else}
					{#if !user.disabled}
						<Button size="sm" disabled={switching} onclick={() => user && viewAsUser(user.id)}>
							{t('operations.users.support_start')}
						</Button>
					{/if}
					<Button
						size="sm"
						variant={user.disabled ? 'outline' : 'destructive'}
						onclick={() => (toggling = user)}>
						{user.disabled
							? t('organizations.members.enable_action')
							: t('organizations.members.disable_action')}
					</Button>
				{/if}
			</div>
		</header>

		<ReactivationRequest {user} />

		<dl class="grid gap-3 rounded-md border p-4 text-sm sm:grid-cols-2">
			<div>
				<dt class="text-muted-foreground text-xs">{t('operations.users.created')}</dt>
				<dd class="font-medium">{formatDateTime(user.created_at)}</dd>
			</div>
			<div>
				<dt class="text-muted-foreground text-xs">{t('operations.users.organizations')}</dt>
				<dd class="font-medium">{user.organizations.length}</dd>
			</div>
			<div>
				<dt class="text-muted-foreground text-xs">{t('operations.users.last_login')}</dt>
				<dd class="font-medium">{formatDateTime(user.last_login_at)}</dd>
			</div>
			<div>
				<dt class="text-muted-foreground text-xs">{t('operations.users.servers')}</dt>
				<dd class="font-medium">
					{user.remote_servers
						? t('operations.users.servers_usage', {
								ready: user.remote_servers_ready,
								total: user.remote_servers,
							})
						: t('operations.users.no_servers')}
				</dd>
			</div>
			<div class="sm:col-span-2">
				<dt class="text-muted-foreground text-xs">ID</dt>
				<dd class="font-mono text-xs">{user.id}</dd>
			</div>
		</dl>

		<section class="space-y-2">
			<h2 class="text-sm font-medium">{t('operations.users.organizations')}</h2>
			{#if user.organizations.length === 0}
				<p class="text-muted-foreground text-sm">{t('operations.users.no_organizations')}</p>
			{:else}
				<div class="overflow-x-auto rounded-md border">
					<table class="w-full text-left text-sm">
						<thead class="border-b bg-muted/40 text-muted-foreground">
							<tr>
								{#each sort.columns as column (column)}
									<AdminSortHeader
										label={t(`operations.users.${column}`)}
										direction={sort.directionFor(column)}
										onclick={() =>
											sort.toggle(column, column === 'joined' ? 'descending' : 'ascending')} />
								{/each}
							</tr>
						</thead>
						<tbody>
							{#each organizations as org (org.id)}
								<tr class="border-b last:border-0">
									<td class="p-3">
										<AdminCopyField value={org.name}>
											<a
												href={adminOrganizationHref(org.id)}
												class="font-medium underline-offset-4 hover:underline">{org.name}</a>
										</AdminCopyField>
										<span class="text-muted-foreground ml-1 text-xs">{org.slug}</span>
									</td>
									<td class="p-3"><Badge variant="outline">{org.role_name}</Badge></td>
									<td class="text-muted-foreground p-3">{formatDateTime(org.joined_at)}</td>
								</tr>
							{/each}
						</tbody>
					</table>
				</div>
			{/if}
		</section>

		<section class="space-y-2">
			<h2 class="text-sm font-medium">{t('operations.users.created_organizations')}</h2>
			{#if createdOrganizationsFailed}
				<p role="alert" class="text-sm text-destructive">
					{t('operations.admin.organizations_failed')}
				</p>
			{:else if createdOrganizations.length === 0}
				<p class="text-sm text-muted-foreground">
					{t('operations.users.no_created_organizations')}
				</p>
			{:else}
				<ul class="divide-y rounded-md border">
					{#each createdOrganizations as organization (organization.id)}
						<li class="flex flex-wrap items-center justify-between gap-2 p-3 text-sm">
							<a
								href={adminOrganizationHref(organization.id)}
								class="font-medium underline-offset-4 hover:underline">{organization.name}</a>
							<span class="text-muted-foreground"
								>{t('operations.admin.member_count', { count: organization.member_count })}</span>
						</li>
					{/each}
				</ul>
			{/if}
		</section>

		<section class="space-y-2">
			<h2 class="text-sm font-medium">{t('operations.users.mcp_title')}</h2>
			<p class="text-muted-foreground text-sm">{t('operations.users.mcp_description')}</p>
			<UserMcpConnections userId={user.id} />
		</section>

		<section class="space-y-2">
			<h2 class="text-sm font-medium">{t('operations.security.user_activity')}</h2>
			<SecurityEventsTable userId={user.id} />
		</section>
	{/if}
</div>

<UserDisableDialog bind:user={toggling} onChanged={applyDisabled} />
