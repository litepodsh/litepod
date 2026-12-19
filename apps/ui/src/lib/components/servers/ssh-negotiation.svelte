<script lang="ts">
	import type { Server } from '#lib/clients/server-client.js';
	import { t } from '#lib/i18n/index.svelte.js';

	let { server }: { server: Server } = $props();
</script>

<div class="space-y-1 text-xs break-all text-muted-foreground">
	{#if server.ssh_key_algorithm}
		<p>{t('servers.connect.label_key_type')} · <code>{server.ssh_key_algorithm}</code></p>
	{/if}
	{#if server.ssh_kex}
		<p>
			{server.ssh_kex_post_quantum ? t('servers.connect.pq_kex') : t('servers.connect.classic_kex')}
			· <code>{server.ssh_kex}</code>
		</p>
	{/if}
	{#if server.require_pq_kex}
		<p>{t('servers.connect.pq_required')}</p>
	{/if}
</div>
