<script lang="ts">
	import { formatDateTime, parseTimestamp } from '#lib/utils/date-time.js';
	import { getErrorMessage } from '#lib/utils/error-message.js';
	import { onMount } from 'svelte';
	import Fuse from 'fuse.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Skeleton } from '#lib/components/ui/skeleton/index.js';
	import * as Empty from '#lib/components/ui/empty/index.js';
	import AdminCopyField from '#lib/components/admin/admin-copy-field.svelte';
	import AdminSortHeader from '#lib/components/admin/admin-sort-header.svelte';
	import { createAdminTableSort } from '#lib/components/admin/admin-table-sort.svelte.js';
	import { listAdminUsers, type UserWithOrgs } from '#lib/clients/admin-users-client.js';
	import { formatAuditAction } from '#lib/clients/audit-log-client.js';
	import UserDisableDialog from '#lib/components/admin/user-disable-dialog.svelte';
	import { toast } from '#lib/utils/toast.js';
	import { relativeTime } from '#lib/utils/relative-time.js';
	import SearchIcon from '@lucide/svelte/icons/search';
	import UsersIcon from '@lucide/svelte/icons/users';
	import { i18n, t } from '#lib/i18n/index.svelte.js';

	let users = $state<UserWithOrgs[]>([]);
	let loading = $state(true);
	let query = $state('');
	let toggling = $state<UserWithOrgs | null>(null);

	const sortValues = {
		user: (user) => user.name,
		email: (user) => user.email,
		joined: (user) => parseTimestamp(user.created_at),
		organizations: (user) => user.organizations.length,
		activity: (user) => Number(user.online),
		last_login: (user) => parseTimestamp(user.last_login_at),
		usage: (user) => user.remote_servers + user.applications,
		status: (user) => Number(user.disabled) + Number(Boolean(user.reactivation_requested_at)),
	} satisfies Record<string, (user: UserWithOrgs) => string | number | null>;

	const sort = createAdminTableSort(sortValues, 'joined');

	function message(error: unknown) {
		return getErrorMessage(error, t('operations.users.request_failed'));
	}

	async function refresh(silent = false) {
		if (!silent) loading = true;
		try {
			users = await listAdminUsers();
		} catch (error) {
			if (!silent) toast.error(message(error));
		} finally {
			loading = false;
		}
	}

	onMount(() => {
		void refresh();
		const poll = setInterval(() => {
			if (!document.hidden) void refresh(true);
		}, 30_000);
		return () => clearInterval(poll);
	});

	const onlineCount = $derived(users.filter((user) => user.online).length);

	// Running work and server events aren't audit log rows, so that log's labels don't cover them.
	const ACTIVITY_LABELS: Record<string, () => string> = {
		'deployment.building': () => t('operations.users.activity_building'),
		'deployment.deploying': () => t('operations.users.activity_deploying'),
		'scheduled_task.running': () => t('operations.users.activity_task_running'),
		'system.update_applied': () => t('operations.users.activity_instance_update'),
		'server.setup_started': () => t('operations.users.activity_server_setup'),
		'server.repair_started': () => t('operations.users.activity_server_repair'),
		'server.restarted': () => t('operations.users.activity_server_restart'),
		'server.hardened': () => t('operations.users.activity_server_hardened'),
		'server.podman_restarted': () => t('operations.users.activity_podman_restart'),
	};

	const RUNNING_ACTIONS = new Set([
		'deployment.building',
		'deployment.deploying',
		'scheduled_task.running',
	]);
	const hasRunningWork = $derived(
		users.some((user) => user.recent_action && RUNNING_ACTIONS.has(user.recent_action)),
	);

	function activityLabel(action: string) {
		return ACTIVITY_LABELS[action]?.() ?? formatAuditAction(action);
	}

	const fuse = $derived(
		new Fuse(users, {
			keys: [
				'email',
				'name',
				'organizations.name',
				'organizations.slug',
				'organizations.role_name',
			],
			threshold: 0.3,
			ignoreLocation: true,
		}),
	);

	const requestCount = $derived(users.filter((user) => user.reactivation_requested_at).length);
	let onlyRequests = $state(false);
	const matches = $derived(query.trim() ? fuse.search(query).map((r) => r.item) : users);
	// Falls back to everyone once the last request is resolved.
	const filtered = $derived(
		onlyRequests && requestCount > 0
			? matches.filter((user) => user.reactivation_requested_at)
			: matches,
	);
	const sorted = $derived(sort.rows(filtered));

	function roleVariant(roleId: number) {
		if (roleId === 1) return 'default' as const;
		if (roleId === 2) return 'secondary' as const;
		return 'outline' as const;
	}

	function applyDisabled(userId: string, disabled: boolean) {
		users = users.map((user) =>
			user.id === userId
				? { ...user, disabled, reactivation_requested_at: null, reactivation_message: null }
				: user,
		);
	}
</script>

<div class="flex min-w-0 flex-col gap-5 px-4 py-6 sm:px-6">
	<header class="flex flex-wrap items-end justify-between gap-3">
		<div>
			<h1 class="text-xl font-semibold tracking-tight">{t('operations.users.title')}</h1>
			<p class="text-sm text-muted-foreground">
				{t('operations.users.description')}
			</p>
			{#if !loading}
				<p class="mt-1 inline-flex items-center gap-1.5 text-sm font-medium">
					<i
						class="size-2 rounded-full {onlineCount > 0 ? 'bg-success' : 'bg-muted-foreground/40'}"
						aria-hidden="true"></i>
					{t('operations.users.online_count', { count: onlineCount })}
				</p>
				{#if hasRunningWork}
					<p class="text-warning mt-1 text-sm">{t('operations.users.running_warning')}</p>
				{/if}
			{/if}
		</div>
		<Button variant="outline" onclick={() => refresh()} disabled={loading}
			>{t('operations.users.refresh')}</Button>
	</header>

	<div class="relative max-w-md">
		<SearchIcon
			class="text-muted-foreground absolute left-3 top-1/2 size-4 -translate-y-1/2"
			aria-hidden="true" />
		<Input
			bind:value={query}
			type="search"
			placeholder={t('operations.users.search')}
			class="pl-9" />
	</div>

	{#if requestCount > 0}
		<div
			class="flex flex-wrap items-center justify-between gap-3 rounded-md border p-3 text-sm"
			role="status">
			<p class="font-medium">
				{t('operations.users.reactivation_count', { count: requestCount })}
			</p>
			<Button
				size="sm"
				variant="outline"
				aria-pressed={onlyRequests}
				onclick={() => (onlyRequests = !onlyRequests)}>
				{onlyRequests
					? t('operations.users.reactivation_show_all')
					: t('operations.users.reactivation_show')}
			</Button>
		</div>
	{/if}

	{#if loading}
		<div class="space-y-2">
			<Skeleton class="h-10 w-full" />
			<Skeleton class="h-10 w-full" />
			<Skeleton class="h-10 w-full" />
			<Skeleton class="h-10 w-full" />
		</div>
	{:else if users.length === 0}
		<Empty.Root>
			<Empty.Header>
				<Empty.Media variant="icon">
					<UsersIcon />
				</Empty.Media>
				<Empty.Title>{t('operations.users.empty')}</Empty.Title>
				<Empty.Description>{t('operations.users.empty_description')}</Empty.Description>
			</Empty.Header>
		</Empty.Root>
	{:else if filtered.length === 0}
		<Empty.Root>
			<Empty.Header>
				<Empty.Title>{t('operations.users.no_matches')}</Empty.Title>
				<Empty.Description
					>{t('operations.users.no_matches_description', { query })}</Empty.Description>
			</Empty.Header>
		</Empty.Root>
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
									sort.toggle(
										column,
										['user', 'email', 'status'].includes(column) ? 'ascending' : 'descending',
									)} />
						{/each}
						<th class="p-3"></th>
					</tr>
				</thead>
				<tbody>
					{#each sorted as user (user.id)}
						<tr class="border-b last:border-0">
							<td class="p-3 font-medium">
								<AdminCopyField value={user.name}>
									<a href="/admin/users/{user.id}" class="hover:underline">{user.name}</a>
								</AdminCopyField>
							</td>
							<td class="text-muted-foreground p-3">
								<AdminCopyField value={user.email} />
							</td>
							<td class="text-muted-foreground p-3">{formatDateTime(user.created_at)}</td>
							<td class="p-3">
								{#if user.organizations.length === 0}
									<span class="text-muted-foreground text-xs">—</span>
								{:else}
									<div class="flex flex-wrap gap-1.5">
										{#each user.organizations as org (org.id)}
											<AdminCopyField value={org.name}>
												<Badge variant={roleVariant(org.role_id)}>
													{org.name}
													<span class="opacity-70">· {org.role_name}</span>
												</Badge>
											</AdminCopyField>
										{/each}
									</div>
								{/if}
							</td>
							<td class="p-3">
								{#if user.online}
									<span class="inline-flex items-center gap-1.5 text-xs font-medium">
										<i class="bg-success size-2 rounded-full" aria-hidden="true"></i>
										{t('operations.users.online')}
									</span>
									{#if user.recent_action}
										{@const action = [activityLabel(user.recent_action), user.recent_action_target]
											.filter(Boolean)
											.join(' · ')}
										<p
											class="text-muted-foreground mt-0.5 max-w-56 truncate text-xs"
											title={action}>
											{action}
										</p>
									{/if}
								{:else if user.mcp_connections === 0}
									<span class="text-muted-foreground text-xs">—</span>
								{/if}
								{#if user.mcp_connections > 0}
									<p class="text-muted-foreground mt-0.5 text-xs whitespace-nowrap">
										{t('operations.users.mcp_connected_count', { count: user.mcp_connections })}
									</p>
								{/if}
							</td>
							<td class="text-muted-foreground p-3 whitespace-nowrap">
								{#if user.last_login_at}
									<time datetime={user.last_login_at} title={formatDateTime(user.last_login_at)}>
										{relativeTime(
											parseTimestamp(user.last_login_at) ?? NaN,
											Date.now(),
											i18n.locale,
										)}
									</time>
								{:else}
									—
								{/if}
							</td>
							<td class="text-muted-foreground p-3 text-xs whitespace-nowrap">
								{#if user.remote_servers === 0 && user.applications === 0}
									—
								{:else}
									<p>
										{t('operations.users.servers_usage', {
											ready: user.remote_servers_ready,
											total: user.remote_servers,
										})}
									</p>
									<p>
										{t('operations.users.apps_usage', {
											running: user.applications_running,
											total: user.applications,
										})}
									</p>
								{/if}
							</td>
							<td class="p-3">
								<Badge variant={user.disabled ? 'destructive' : 'secondary'}>
									{user.disabled
										? t('operations.users.status_disabled')
										: t('operations.users.status_active')}
								</Badge>
								{#if user.reactivation_requested_at}
									<p class="mt-1 text-xs font-medium whitespace-nowrap">
										{t('operations.users.reactivation_requested')}
									</p>
								{/if}
							</td>
							<td class="p-3 text-right">
								{#if !user.is_sysadmin}
									<Button
										size="sm"
										variant={user.disabled ? 'outline' : 'destructive'}
										onclick={() => (toggling = user)}>
										{user.disabled
											? t('organizations.members.enable_action')
											: t('organizations.members.disable_action')}
									</Button>
								{/if}
							</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>
		<p class="text-muted-foreground text-xs">
			{t('operations.users.count', { filtered: filtered.length, total: users.length })}
		</p>
	{/if}
</div>

<UserDisableDialog bind:user={toggling} onChanged={applyDisabled} />
