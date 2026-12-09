<script lang="ts">
	import { page } from '$app/state';
	import { onMount } from 'svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Skeleton } from '#lib/components/ui/skeleton/index.js';
	import { formatAdminDate } from '#lib/components/admin/admin-table-sort.svelte.js';
	import {
		adminOrganizationHref,
		listAdminOrganizations,
		listAdminOrganizationMembers,
		type AdminOrganization,
	} from '#lib/clients/admin-users-client.js';
	import type { OrganizationMemberDto } from '#lib/clients/organization-client.js';
	import { t } from '#lib/i18n/index.svelte.js';

	let organizations = $state<AdminOrganization[]>([]);
	let members = $state<OrganizationMemberDto[]>([]);
	let query = $state('');
	let loading = $state(true);
	let loadFailed = $state(false);
	let membersLoading = $state(false);
	let membersFailed = $state(false);
	let selectedId = $derived(page.url.searchParams.get('organization'));
	let selected = $derived(organizations.find((organization) => organization.id === selectedId));
	let filtered = $derived(
		organizations.filter((organization) =>
			[organization.name, organization.slug, organization.creator_name].some((value) =>
				value.toLowerCase().includes(query.trim().toLowerCase()),
			),
		),
	);

	async function load() {
		loading = true;
		loadFailed = false;
		try {
			organizations = await listAdminOrganizations();
		} catch {
			loadFailed = true;
		} finally {
			loading = false;
		}
	}

	onMount(() => void load());

	$effect(() => {
		if (!selectedId) return;
		let current = true;
		members = [];
		membersLoading = true;
		membersFailed = false;
		listAdminOrganizationMembers(selectedId)
			.then((rows) => {
				if (current) members = rows;
			})
			.catch(() => {
				if (current) membersFailed = true;
			})
			.finally(() => {
				if (current) membersLoading = false;
			});
		return () => {
			current = false;
		};
	});
</script>

<div class="flex min-w-0 flex-col gap-5 px-4 py-6 sm:px-6">
	<a
		href="/admin"
		class="text-muted-foreground hover:text-foreground w-fit text-sm underline-offset-4 hover:underline">
		{t('operations.admin.title')}
	</a>
	<header>
		<h1 class="text-xl font-semibold tracking-tight">
			{t('operations.admin.organizations_title')}
		</h1>
	</header>

	{#if loading}
		<Skeleton class="h-32 w-full" />
	{:else if loadFailed}
		<div class="flex flex-wrap items-center gap-3">
			<p role="alert" class="text-sm text-destructive">
				{t('operations.admin.organizations_failed')}
			</p>
			<Button variant="outline" size="sm" onclick={load}>{t('operations.users.refresh')}</Button>
		</div>
	{:else if selectedId}
		<a href="/admin/organizations" class="w-fit text-sm underline underline-offset-4"
			>{t('operations.admin.organizations_title')}</a>
		{#if selected}
			<section class="space-y-3">
				<div>
					<h2 class="text-lg font-semibold break-words">{selected.name}</h2>
					<p class="text-sm text-muted-foreground">{selected.slug}</p>
				</div>
				<h3 class="text-sm font-medium">
					{t('operations.admin.organization_members')}
					<span class="text-muted-foreground">· {selected.member_count}</span>
				</h3>
				{#if membersLoading}
					<Skeleton class="h-24 w-full" />
				{:else if membersFailed}
					<p role="alert" class="text-sm text-destructive">
						{t('operations.admin.members_failed')}
					</p>
				{:else if members.length === 0}
					<p class="text-sm text-muted-foreground">{t('operations.admin.no_members')}</p>
				{:else}
					<div class="overflow-x-auto rounded-md border">
						<table class="w-full text-left text-sm">
							<thead class="border-b bg-muted/40 text-muted-foreground">
								<tr>
									<th scope="col" class="p-3 font-medium">{t('operations.users.user')}</th>
									<th scope="col" class="p-3 font-medium">{t('operations.users.role')}</th>
									<th scope="col" class="p-3 font-medium">{t('operations.users.joined')}</th>
								</tr>
							</thead>
							<tbody>
								{#each members as member (member.user_id)}
									<tr class="border-b last:border-0">
										<td class="p-3">
											<a
												href="/admin/users/{encodeURIComponent(member.user_id)}"
												class="font-medium underline-offset-4 hover:underline">{member.name}</a>
											<p class="text-xs text-muted-foreground">{member.email}</p>
										</td>
										<td class="p-3">{member.role_name}</td>
										<td class="whitespace-nowrap p-3 text-muted-foreground"
											>{formatAdminDate(member.joined_at)}</td>
									</tr>
								{/each}
							</tbody>
						</table>
					</div>
				{/if}
			</section>
		{:else}
			<p class="text-sm text-muted-foreground">{t('operations.admin.organization_not_found')}</p>
		{/if}
	{:else}
		<Input
			type="search"
			bind:value={query}
			class="max-w-sm"
			aria-label={t('operations.admin.search_organizations')}
			placeholder={t('operations.admin.search_organizations')} />
		{#if filtered.length === 0}
			<p class="text-sm text-muted-foreground">{t('operations.admin.no_organizations')}</p>
		{:else}
			<div class="overflow-x-auto rounded-md border">
				<table class="w-full text-left text-sm">
					<thead class="border-b bg-muted/40 text-muted-foreground">
						<tr>
							<th scope="col" class="p-3 font-medium">{t('operations.users.organization')}</th>
							<th scope="col" class="p-3 font-medium"
								>{t('operations.admin.organization_creator')}</th>
							<th scope="col" class="p-3 text-right font-medium"
								>{t('operations.admin.organization_members')}</th>
							<th scope="col" class="p-3 font-medium">{t('operations.users.created')}</th>
						</tr>
					</thead>
					<tbody>
						{#each filtered as organization (organization.id)}
							<tr class="border-b last:border-0">
								<td class="p-3">
									<a
										href={adminOrganizationHref(organization.id)}
										class="font-medium underline-offset-4 hover:underline">{organization.name}</a>
									<p class="text-xs text-muted-foreground">{organization.slug}</p>
								</td>
								<td class="p-3">
									<a
										href="/admin/users/{encodeURIComponent(organization.created_by)}"
										class="underline-offset-4 hover:underline">{organization.creator_name}</a>
								</td>
								<td class="p-3 text-right tabular-nums">{organization.member_count}</td>
								<td class="whitespace-nowrap p-3 text-muted-foreground"
									>{formatAdminDate(organization.created_at)}</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		{/if}
	{/if}
</div>
