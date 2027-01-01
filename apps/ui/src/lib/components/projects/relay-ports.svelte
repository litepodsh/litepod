<script lang="ts">
	import { t } from '#lib/i18n/index.svelte.js';
	import { Input } from '#lib/components/ui/input/index.js';

	import type { getTcpRelays } from '#lib/clients/project-client.js';
	let {
		applicationId,
		services,
		relayScope,
	}: { applicationId: string; services: string[]; relayScope?: [string, string, string] } =
		$props();
	let open = $state(false);
	let rows = $state<Awaited<ReturnType<typeof getTcpRelays>>>([]);
	let failed = $state(false);
	$effect(() => {
		const scope = relayScope,
			id = applicationId;
		rows = [];
		failed = false;
		if (!open || !scope || !id) return;
		let stopped = false,
			timer: ReturnType<typeof setTimeout>;
		async function refresh() {
			try {
				const client = await import('#lib/clients/project-client.js');
				const data = await client.getTcpRelays(scope!, id);
				if (!stopped) {
					rows = data;
					failed = false;
				}
			} catch {
				if (!stopped) {
					rows = [];
					failed = true;
				}
			}
			if (!stopped) timer = setTimeout(refresh, 5000);
		}
		void refresh();
		return () => {
			stopped = true;
			clearTimeout(timer);
		};
	});
	let port = $state<number>();
	let target = $state<number>();
	let service = $state('');
	let mode = $state('tcp');
	const validPort = (n?: number): n is number =>
		n !== undefined && Number.isInteger(n) && n > 0 && n <= 65535;
	const validPanel = $derived(
		validPort(port) && port >= 1024 && port !== 6001 && (port < 43000 || port > 43999),
	);
	const safe = (name: string) => /^[a-zA-Z0-9._-]+$/.test(name);
	const snippet = $derived.by(() => {
		if (!validPanel) return '';
		if (mode === 'udp') {
			if (!safe(service) || !services.includes(service) || !validPort(target)) return '';
			return `services:\n  "${service}":\n    ports:\n      - "127.0.0.1:${port}:${target}/udp"`;
		}
		if (mode === 'https')
			return `services:\n  caddy:\n    ports:\n      - "127.0.0.1:${port}:443/tcp"`;
		if (!safe(applicationId) || !safe(service) || !services.includes(service) || !validPort(target))
			return '';
		return `services:\n  app:\n    environment:\n      LITEPOD_TCP_RELAYS: "${port}:${applicationId}:${service}:${target}"\n    ports:\n      - "127.0.0.1:${port}:${port}/tcp"`;
	});
</script>

<details bind:open class="mt-4 border-t pt-3 text-sm">
	<summary class="cursor-pointer font-medium"
		>{t('projects.application_compose.relay_title')}</summary>
	{#if failed}<p>{t('projects.application_compose.relay_failed')}</p>{/if}
	{#each rows as row (`${row.protocol ?? 'tcp'}:${row.port}`)}
		<p>
			{row.protocol === 'udp' ? 'UDP' : 'TCP'} {row.port} → {row.service}:{row.target} · {row.status === 'denied'
				? t('projects.application_compose.relay_denied')
				: row.status === 'listening'
					? t('projects.application_compose.relay_listening')
					: t('projects.application_compose.relay_inactive')}
			{#if row.minimum != null}
				· {t('projects.application_compose.relay_min')} {row.minimum}{/if}
		</p>
	{/each}
	<div class="mt-3 grid gap-3">
		<p class="text-muted-foreground">{t('projects.application_compose.relay_hint')}</p>
		<div class="grid gap-3 sm:grid-cols-2">
			<label class="grid gap-1">
				{t('projects.application_compose.protocol')}
				<select class="rounded-md border bg-background px-2 py-1" bind:value={mode}>
					<option value="tcp">TCP · SSH</option>
					<option value="udp">UDP · WireGuard (beta)</option>
					<option value="https">HTTPS · Caddy</option>
				</select>
			</label>
			<label class="grid gap-1">
				{t('projects.application_compose.relay_port')}
				<Input type="number" min={1024} max={65535} bind:value={port} />
			</label>
			{#if mode !== 'https'}
				<label class="grid gap-1">
					{t('projects.application_compose.service')}
					<select class="rounded-md border bg-background px-2 py-1" bind:value={service}>
						<option value="">—</option>
						{#each services.filter(safe) as name}
							<option value={name}>{name}</option>
						{/each}
					</select>
				</label>
				<label class="grid gap-1">
					{t('projects.application_compose.container_port')}
					<Input type="number" min={1} max={65535} bind:value={target} />
				</label>
			{/if}
		</div>
		<p class="text-muted-foreground">
			{mode === 'udp' ? t('projects.application_compose.relay_udp') : mode === 'tcp'
				? t('projects.application_compose.relay_tcp')
				: t('projects.application_compose.relay_https')}
		</p>
		{#if port != null && !validPanel}
			<p class="text-destructive">{t('projects.application_compose.relay_invalid')}</p>
		{:else if snippet}
			<pre class="overflow-x-auto rounded-md bg-muted p-3 text-xs select-all">{snippet}</pre>
		{/if}
	</div>
</details>
