<script lang="ts">
	import { getErrorMessage } from '#lib/utils/error-message.js';
	import { page } from '$app/state';
	import { onMount } from 'svelte';
	import AuthPanel from '#lib/components/auth/auth-panel.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import AgentIcon from '#lib/components/icons/agent-icon.svelte';
	import { t } from '#lib/i18n/index.svelte.js';
	import {
		getConsent,
		submitConsent,
		organizationFromResource,
	} from '#lib/clients/oauth-client.js';

	const params = page.url.searchParams;
	const clientId = params.get('client_id') ?? '';
	const redirectUri = params.get('redirect_uri') ?? '';
	const organizationId = organizationFromResource(params.get('resource') ?? '') ?? '';

	let clientName = $state('');
	let agent = $state<string | null>(null);
	let organizationName = $state('');
	let redirectHost = $state('');
	let remote = $state(false);
	let loading = $state(true);
	let submitting = $state(false);
	let error = $state('');

	onMount(async () => {
		// The page must not invent a decision from a hand-edited URL. A missing
		// piece means the authorize redirect never ran; show it, offer nothing.
		if (!organizationId || !clientId || !redirectUri) {
			error = t('organizations.oauth.error');
			loading = false;
			return;
		}
		try {
			const info = await getConsent(organizationId, clientId, redirectUri);
			clientName = info.client_name;
			agent = info.agent;
			organizationName = info.organization.name;
			redirectHost = info.redirect_host;
			remote = info.remote;
		} catch (err) {
			error = getErrorMessage(err, t('organizations.oauth.error'));
		} finally {
			loading = false;
		}
	});

	async function decide(approve: boolean) {
		if (submitting) return;
		submitting = true;
		error = '';
		try {
			const redirectTo = await submitConsent(
				organizationId,
				{
					response_type: params.get('response_type') ?? '',
					client_id: clientId,
					redirect_uri: redirectUri,
					code_challenge: params.get('code_challenge') ?? '',
					code_challenge_method: params.get('code_challenge_method') ?? '',
					state: params.get('state') ?? '',
				},
				approve,
			);
			// The answer always goes to the client's own redirect_uri.
			window.location.assign(redirectTo);
		} catch (err) {
			error = getErrorMessage(err, t('organizations.oauth.error'));
			submitting = false;
		}
	}
</script>

<svelte:head>
	<title>{t('organizations.oauth.title')} - litepod</title>
</svelte:head>

<AuthPanel heading={t('organizations.oauth.title')}>
	<div class="mt-6 flex w-full max-w-sm flex-col gap-4">
		{#if loading}
			<p class="text-muted-foreground" role="status">{t('common.common.loading')}</p>
		{:else if error}
			<p class="font-medium text-destructive" role="alert">{error}</p>
		{:else}
			{#if agent}
				<div class="mx-auto">
					<!-- Codex signs in as OpenAI here; its own mark names it in the logs. -->
					<AgentIcon agent={agent === 'codex' ? 'chatgpt' : agent} class="size-8" />
				</div>
			{/if}
			<p class="text-lg font-semibold text-balance">
				{t('organizations.oauth.wants_access', {
					client: clientName,
					organization: organizationName,
				})}
			</p>
			<p class="text-pretty text-muted-foreground">{t('organizations.oauth.can_do')}</p>
			<div
				class="flex flex-col gap-3 rounded-xl border bg-card p-4 text-left text-sm leading-relaxed">
				<p role="note">{t('organizations.oauth.unverified')}</p>
				{#if remote}
					<p class="font-medium text-destructive" role="alert">
						{t('organizations.oauth.remote_warning', { host: redirectHost })}
					</p>
				{/if}
				<p class="border-t pt-3 font-medium">
					{t('organizations.oauth.redirect_note', { host: redirectHost })}
				</p>
			</div>
			<div class="grid grid-cols-2 gap-3">
				<Button
					variant="outline"
					class="min-h-12 whitespace-normal"
					disabled={submitting}
					onclick={() => decide(false)}>
					{t('organizations.oauth.deny')}
				</Button>
				<Button
					class="min-h-12 whitespace-normal"
					disabled={submitting}
					onclick={() => decide(true)}>
					{submitting ? t('common.common.loading') : t('organizations.oauth.approve')}
				</Button>
			</div>
		{/if}
	</div>
</AuthPanel>
