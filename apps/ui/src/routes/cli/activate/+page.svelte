<script lang="ts">
	import { onMount } from 'svelte';
	import { getMe } from '#lib/clients/auth-client.js';
	import { api } from '#lib/clients/base-client.js';
	import AuthPanel from '#lib/components/auth/auth-panel.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import { t } from '#lib/i18n/index.svelte.js';

	let account = $state('');
	let code = $state('');
	let busy = $state(false);
	let error = $state(false);
	let approved = $state<boolean | null>(null);

	onMount(() => {
		getMe()
			.then((user) => (account = `${user.email} · ${window.location.host}`))
			.catch(() => (error = true));
	});

	async function decide(approve: boolean) {
		if (busy || !account || approved !== null) return;
		busy = true;
		error = false;
		try {
			await api('/api/v1/account/cli/authorize', {
				method: 'POST',
				body: JSON.stringify({ user_code: code, approve }),
			});
			approved = approve;
		} catch {
			error = true;
		} finally {
			busy = false;
		}
	}
</script>

<svelte:head><title>Litepod CLI</title></svelte:head>

<AuthPanel heading={t('auth.cli.title')} centered>
	<p class="text-muted-foreground mt-3 text-sm">{account}</p>
	{#if approved !== null}
		<p role="status" class="mt-6">{approved ? t('auth.cli.approved') : t('auth.cli.denied')}</p>
	{:else}
		<div class="mt-6 grid w-full gap-4 text-left text-sm">
			<p>{t('auth.cli.access')}</p>
			<p class="font-medium">{t('auth.cli.warning')}</p>
			<Label for="device-code">{t('auth.cli.code')}</Label>
			<Input id="device-code" autocomplete="off" placeholder="ABCDE-12345"
				class="text-center font-mono uppercase tracking-wider" bind:value={code} />
			{#if error}<p role="alert" class="text-destructive">{t('auth.cli.error')}</p>{/if}
			<div class="flex justify-end gap-2">
				<Button variant="outline" disabled={!account || !code || busy} onclick={() => decide(false)}>
					{t('auth.cli.deny')}
				</Button>
				<Button disabled={!account || !code || busy} onclick={() => decide(true)}>
					{t('auth.cli.approve')}
				</Button>
			</div>
		</div>
	{/if}
</AuthPanel>
