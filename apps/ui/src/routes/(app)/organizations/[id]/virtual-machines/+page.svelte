<script lang="ts">
	import { page } from '$app/state';
	import { goto } from '$app/navigation';
	import { getMe } from '#lib/clients/auth-client.js';
	import VmManager from '#lib/components/custom/vm-manager.svelte';
	import VmDisplay from '#lib/components/custom/vm-display.svelte';
	import { t } from '#lib/i18n/index.svelte.js';
	import { onMount } from 'svelte';
	const org = $derived(page.params.id!);
	const current = $derived(page.url.searchParams.get('console'));
	let admin = $state<boolean>();
	onMount(() => {
		getMe()
			.then((me) => (admin = me.is_sysadmin))
			.catch(() => (admin = false));
	});
</script>

<svelte:head><title>{current || t('servers.card.vm_title')} · LitePod</title></svelte:head>
<div class="space-y-4 p-4">
	{#if admin}
		{#key org}
			{#if current && /^[a-z][a-z0-9-]{0,30}[a-z0-9]$/.test(current)}
				<VmDisplay
					{org}
					{current}
					close={() => void goto(page.url.pathname, { replaceState: true })} />
			{:else}
				<VmManager {org} />
			{/if}
		{/key}
	{:else if admin === false}<p role="alert">{t('servers.card.vm_unavailable')}</p>{/if}
</div>
