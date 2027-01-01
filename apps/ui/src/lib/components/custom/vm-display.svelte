<script lang="ts">
	import type RFB from '@novnc/novnc';
	import { API_URL } from '#lib/clients/base-client.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { t } from '#lib/i18n/index.svelte.js';
	let { org, current, close }: { org: string; current: string; close: () => void } = $props();
	let screen = $state<HTMLDivElement>()!;
	let client = $state.raw<RFB>();
	let status = $state('');
	$effect(() => {
		const vm = current;
		if (!vm) return;
		const url = new URL(
			API_URL +
				'/api/v1/organizations/' +
				encodeURIComponent(org) +
				'/servers/local/display/' +
				encodeURIComponent(vm),
			location.origin,
		);
		url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:';
		let closed = false;
		status = '…';
		import('@novnc/novnc')
			.then(({ default: Rfb }) => {
				if (closed) return;
				const rfb = new Rfb(screen, url.href);
				rfb.scaleViewport = true;
				rfb.addEventListener('connect', () => {
					if (!closed) {
						client = rfb;
						status = '';
					}
				});
				rfb.addEventListener('disconnect', () => {
					if (!closed) {
						client = undefined;
						status = t('servers.card.vm_error');
					}
				});
				disconnect = () => rfb.disconnect();
			})
			.catch(() => {
				if (!closed) status = t('servers.card.vm_error');
			});
		let disconnect = () => {};
		return () => {
			closed = true;
			disconnect();
			client = undefined;
		};
	});
</script>

<section class="rounded-lg border p-4 text-sm">
	<div class="flex items-center flex-wrap gap-2">
		<strong>{t('servers.card.display')}</strong>
		{#if current}
			{current}
			{status}
			<Button
				size="sm"
				variant="outline"
				disabled={!client}
				onclick={() => client?.sendCtrlAltDel()}>Ctrl + Alt + Del</Button>
			<Button size="sm" variant="outline" onclick={() => screen.requestFullscreen()}
				>{t('servers.card.fullscreen')}</Button>
			<Button size="sm" onclick={close}>{t('servers.card.disconnect')}</Button>
		{/if}
	</div>
	{#if current}<div class="mt-3 h-[60vh] overflow-hidden bg-black" bind:this={screen}></div>{/if}
</section>
