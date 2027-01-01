<script lang="ts">
	import type { UserWithOrgs } from '#lib/clients/admin-users-client.js';
	import { formatDateTime } from '#lib/utils/date-time.js';
	import { t } from '#lib/i18n/index.svelte.js';

	let { user }: { user: UserWithOrgs } = $props();
</script>

{#if user.reactivation_requested_at}
	<div class="rounded-md border p-3 text-left text-sm">
		<p class="font-medium">
			{t('operations.users.reactivation_requested_on', {
				date: formatDateTime(user.reactivation_requested_at),
			})}
		</p>
		<p class="text-muted-foreground mt-1 wrap-anywhere whitespace-pre-wrap">
			{user.reactivation_message ?? t('operations.users.reactivation_no_message')}
		</p>
	</div>
{/if}
