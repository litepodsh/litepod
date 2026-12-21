<script lang="ts">
	import { onMount, tick } from 'svelte';
	import { getMe } from '#lib/clients/auth-client.js';
	import { api } from '#lib/clients/base-client.js';
	import AuthPanel from '#lib/components/auth/auth-panel.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Checkbox } from '#lib/components/ui/checkbox/index.js';
	import TotpInput from '#lib/components/custom/totp-input.svelte';
	import { Label } from '#lib/components/ui/label/index.js';
	import { t } from '#lib/i18n/index.svelte.js';

	let account = $state('');
	let code = $state('');
	let input = $state<HTMLInputElement | null>(null);
	let attempted = false;
	const complete = $derived(/^[A-F0-9]{10}$/i.test(code));
	let allowDeploy = $state(false);
	let allowExec = $state(false);
	let busy = $state(false);
	let error = $state(false);
	let approved = $state<boolean | null>(null);

	onMount(() => {
		getMe()
			.then(async (user) => {
				account = `${user.email} · ${window.location.host}`;
				await tick();
				input?.focus();
			})
			.catch(() => (error = true));
	});

	function paste(event: ClipboardEvent) {
		if (event.target !== input || busy || !account) return;
		const value = event.clipboardData?.getData('text/plain').trim().toUpperCase();
		if (!value || !/^[A-F0-9]{5}[-\s]?[A-F0-9]{5}$/.test(value)) return;
		event.preventDefault();
		event.stopPropagation();
		code = value.replace(/[-\s]/g, '');
		if (!attempted) void decide(true);
	}

	async function decide(approve: boolean) {
		if (busy || !account || !complete || approved !== null) return;
		attempted = true;
		busy = true;
		error = false;
		try {
			await api('/api/v1/account/cli/authorize', {
				method: 'POST',
				body: JSON.stringify({
					user_code: code.toUpperCase(),
					approve,
					allow_deploy: approve && allowDeploy,
					allow_exec: approve && allowExec,
				}),
			});
			approved = approve;
		} catch {
			error = true;
			code = '';
		} finally {
			busy = false;
			await tick();
			input?.focus();
		}
	}
</script>

<svelte:head><title>Litepod CLI</title></svelte:head>

<AuthPanel heading={t('auth.cli.title')} centered>
	<p class="text-muted-foreground mt-3 text-sm">{account}</p>
	{#if approved !== null}
		<p role="status" class="mt-6">{approved ? t('auth.cli.approved') : t('auth.cli.denied')}</p>
	{:else}
		<form
			class="mt-6 grid w-full gap-4 text-left text-sm"
			onpastecapture={paste}
			onsubmit={(event) => {
				event.preventDefault();
				void decide(true);
			}}>
			<p>{t('auth.cli.access')}</p>
			<p class="font-medium">{t('auth.cli.warning')}</p>
			<div class="flex items-start gap-2">
				<Checkbox id="cli-deploy" bind:checked={allowDeploy} disabled={busy} />
				<Label for="cli-deploy" class="leading-5">{t('auth.cli.deploy')}</Label>
			</div>
			<div class="flex items-start gap-2">
				<Checkbox id="cli-exec" bind:checked={allowExec} disabled={busy} />
				<Label for="cli-exec" class="leading-5">{t('auth.cli.shell')}</Label>
			</div>
			<Label for="device-code">{t('auth.cli.code')}</Label>
			<div class="flex justify-center">
				<TotpInput
					deviceCode
					inputId="device-code"
					disabled={!account || busy}
					bind:inputRef={input}
					bind:value={code}
					aria-describedby="device-hint" />
			</div>
			<p id="device-hint" class="text-muted-foreground">
				{error ? t('auth.cli.retry') : t('auth.cli.paste')}
			</p>
			{#if error}<p role="alert" class="text-destructive">{t('auth.cli.error')}</p>{/if}
			<div class="flex justify-end gap-2">
				<Button
					type="button"
					variant="outline"
					disabled={!account || !complete || busy}
					onclick={() => decide(false)}>
					{t('auth.cli.deny')}
				</Button>
				<Button type="submit" disabled={!account || !complete || busy}>
					{t('auth.cli.approve')}
				</Button>
			</div>
		</form>
	{/if}
</AuthPanel>
