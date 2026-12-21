<script lang="ts">
	import { formatDateTime, parseTimestamp } from '#lib/utils/date-time.js';
	import { onMount } from 'svelte';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Skeleton } from '#lib/components/ui/skeleton/index.js';
	import AgentIcon from '#lib/components/icons/agent-icon.svelte';
	import AdminCopyField from './admin-copy-field.svelte';
	import AdminSortHeader from './admin-sort-header.svelte';
	import { createAdminTableSort } from './admin-table-sort.svelte.js';
	import {
		listUserMcpConnections,
		revokeUserMcpConnection,
		type McpConnection,
	} from '#lib/clients/admin-users-client.js';
	import { UseAsyncResource } from '#lib/hooks/use-async-resource.svelte.js';
	import { relativeTime } from '#lib/utils/relative-time.js';
	import { toast, toastError } from '#lib/utils/toast.js';
	import { i18n, t } from '#lib/i18n/index.svelte.js';

	let { userId }: { userId: string } = $props();

	const connections = new UseAsyncResource(
		() => listUserMcpConnections(userId),
		t('operations.users.mcp_load_failed'),
	);
	let revoking = $state<string | null>(null);

	onMount(() => connections.load());

	const sortValues = {
		mcp_agent: (connection) => connection.client_name,
		organization: (connection) => connection.organization_name,
		status: (connection) => Number(!isOpen(connection)),
		mcp_last_used: (connection) => parseTimestamp(connection.last_used_at),
		created: (connection) => parseTimestamp(connection.created_at),
		mcp_until: (connection) => parseTimestamp(connection.closed_at ?? connection.expires_at),
	} satisfies Record<string, (connection: McpConnection) => string | number | null>;
	const sort = createAdminTableSort(sortValues, 'created');
	const sorted = $derived(sort.rows(connections.data ?? []));

	// A grant left to lapse is never marked closed, so its expiry counts too.
	function isOpen(connection: McpConnection) {
		return (
			connection.closed_at === null && (parseTimestamp(connection.expires_at) ?? 0) > Date.now()
		);
	}

	async function revoke(connection: McpConnection) {
		if (!confirm(t('operations.users.mcp_revoke_confirm', { client: connection.client_name })))
			return;
		revoking = connection.id;
		try {
			await revokeUserMcpConnection(userId, connection.id);
			toast.success(t('operations.users.mcp_revoked'));
			await connections.load();
		} catch (error) {
			toastError(error, t('operations.users.mcp_revoke_failed'));
		} finally {
			revoking = null;
		}
	}
</script>

{#if connections.loading && !connections.data}
	<Skeleton class="h-20 w-full" />
{:else if !connections.data?.length}
	<p class="text-muted-foreground text-sm">{t('operations.users.mcp_empty')}</p>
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
									['mcp_agent', 'organization', 'status'].includes(column)
										? 'ascending'
										: 'descending',
								)} />
					{/each}
					<th class="p-3"></th>
				</tr>
			</thead>
			<tbody>
				{#each sorted as connection (connection.id)}
					{@const open = isOpen(connection)}
					{@const lastUsed = parseTimestamp(connection.last_used_at)}
					<tr class="border-b last:border-0">
						<td class="p-3 font-medium">
							<AdminCopyField value={connection.client_name}>
								<AgentIcon agent={connection.agent} class="size-4" />
								{connection.client_name}
							</AdminCopyField>
						</td>
						<td class="text-muted-foreground p-3"
							><AdminCopyField value={connection.organization_name} /></td>
						<td class="p-3">
							<Badge variant={open ? 'secondary' : 'outline'}>
								{open ? t('account.sessions.mcp_open') : t('account.sessions.closed')}
							</Badge>
						</td>
						<td class="text-muted-foreground p-3 whitespace-nowrap">
							{#if lastUsed !== null}
								<time
									datetime={new Date(lastUsed).toISOString()}
									title={formatDateTime(connection.last_used_at)}>
									{relativeTime(lastUsed, Date.now(), i18n.locale)}
								</time>
							{:else}
								—
							{/if}
						</td>
						<td class="text-muted-foreground p-3 whitespace-nowrap">
							{formatDateTime(connection.created_at)}
						</td>
						<td class="text-muted-foreground p-3 whitespace-nowrap">
							{formatDateTime(connection.closed_at ?? connection.expires_at)}
						</td>
						<td class="p-3 text-right">
							{#if open}
								<Button
									size="sm"
									variant="destructive"
									disabled={revoking === connection.id}
									onclick={() => revoke(connection)}>
									{t('operations.users.mcp_revoke')}
								</Button>
							{/if}
						</td>
					</tr>
				{/each}
			</tbody>
		</table>
	</div>
{/if}
