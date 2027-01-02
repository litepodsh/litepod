<script lang="ts">
	import { onMount } from 'svelte';
	import { runnerVm, type VirtualMachine, type VmRequest } from '#lib/clients/server-client.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { t } from '#lib/i18n/index.svelte.js';
	import IsoLibrary from './iso-library.svelte';
	let view = $state('vm');
	let { org }: { org: string } = $props();
	let vms = $state<VirtualMachine[]>();
	let files = $state<string[]>([]);
	let busy = $state(false),
		failed = $state(false);
	let name = $state(''),
		iso = $state(''),
		windows = $state(false);
	let cpu = $state(2),
		memory = $state(4),
		disk = $state(64);
	let duplicate = $derived(vms?.some((vm) => vm.name === name));
	let valid = $derived(
		/^[a-z][a-z0-9-]{0,30}[a-z0-9]$/.test(name) &&
			!['runner', 'iso'].includes(name) &&
			!duplicate &&
			files.includes(iso),
	);
	function onFiles(names: string[]) {
		files = names;
		if (!files.includes(iso)) iso = '';
	}
	async function run(request: VmRequest) {
		if (busy) return;
		if (request.action === 'stop' || request.action === 'eject') {
			const prompt = t(
				request.action === 'stop' ? 'servers.card.vm_confirm' : 'servers.card.vm_confirm_eject',
			);
			if (!window.confirm(`${request.name}: ${prompt}`)) return;
		}
		busy = true;
		failed = false;
		try {
			vms = await runnerVm(org, request);
			if (request.action === 'create') {
				name = '';
				view = 'vm';
			}
		} catch {
			failed = true;
		} finally {
			busy = false;
		}
	}
	onMount(() => {
		void run({ action: 'list' });
	});
</script>

<div class="flex flex-wrap gap-2">
	{#each [['vm', 'vm_title'], ['iso', 'isos'], ['create', 'vm_create']] as [id, key]}
		<Button
			size="sm"
			variant={view === id ? 'default' : 'outline'}
			aria-pressed={view === id}
			onclick={() => (view = id)}>{t('servers.card.' + key)}</Button>
	{/each}
</div>
{#if view === 'vm'}
	<section class="space-y-3 rounded-lg border p-4 text-sm">
		<div class="flex flex-wrap items-center justify-between gap-2">
			<strong>{t('servers.card.vm_title')}</strong>
			<Button size="sm" variant="outline" disabled={busy} onclick={() => run({ action: 'list' })}
				>{t('servers.card.vm_status')}</Button>
		</div>
		<div aria-live="polite">
			{#if busy}…{:else if failed}{t(
					vms ? 'servers.card.vm_error' : 'servers.card.vm_unavailable',
				)}{:else if vms?.length === 0}{t('servers.card.vm_empty')}{/if}
		</div>
		{#each vms ?? [] as vm (vm.name)}
			<div class="flex flex-wrap items-center gap-2 border-t pt-3">
				<div class="min-w-0 grow break-all">
					<strong>{vm.name}</strong> · {['Running', 'Stopped', 'Starting', 'Stopping'].includes(
						vm.status,
					)
						? t('servers.card.vm_' + vm.status.toLowerCase())
						: vm.status}
					<p class="text-muted-foreground">
						CPU: {vm.cpu ?? '—'} · RAM: {vm.memory ?? '—'} GiB · {t('servers.card.disk')}: {vm.disk ??
							'—'} GiB
					</p>
					{#if vm.iso}ISO: {vm.iso}{/if}
				</div>
				{#if vm.status === 'Stopped'}
					<Button
						size="sm"
						disabled={busy || failed}
						onclick={() => run({ action: 'start', name: vm.name })}
						>{t('servers.card.vm_start')}</Button>
				{:else if vm.status === 'Running'}
					<Button
						size="sm"
						href={`?console=${encodeURIComponent(vm.name)}`}
						target="_blank"
						rel="noopener">{t('servers.card.display')}</Button>
					<Button
						size="sm"
						variant="outline"
						disabled={busy || failed}
						onclick={() => run({ action: 'stop', name: vm.name })}
						>{t('servers.card.vm_stop')}</Button>
				{/if}
				{#if vm.iso}<Button
						size="sm"
						variant="outline"
						disabled={busy || failed}
						onclick={() => run({ action: 'eject', name: vm.name })}
						>{t('servers.card.vm_eject')}</Button
					>{/if}
			</div>
		{/each}
	</section>
{/if}
<div hidden={view !== 'iso'}><IsoLibrary {org} {onFiles} /></div>
{#if view === 'create' && !vms}<p>{failed ? t('servers.card.vm_unavailable') : '…'}</p>{/if}
{#if view === 'create' && vms}
	{#if failed}<p role="alert">{t('servers.card.vm_error')}</p>{/if}
	<section class="space-y-3 rounded-lg border p-4 text-sm">
		<strong>{t('servers.card.vm_create')}</strong>
		{#if files.length}
			<form
				class="space-y-3"
				onsubmit={(event) => {
					event.preventDefault();
					if (valid && !failed)
						void run({ action: 'create', name, iso, cpu, memory, disk, windows });
				}}>
				<fieldset disabled={busy} class="grid gap-3 sm:grid-cols-2">
					<label
						>{t('servers.card.vm_name')}<Input required maxlength={32} bind:value={name} /></label>
					<label
						>ISO<select class="block h-9 w-full rounded-lg border px-2" required bind:value={iso}
							><option value="">{t('servers.card.vm_iso')}</option>{#each files as file}<option
									value={file}>{file}</option
								>{/each}</select
						></label>
					<p class="text-muted-foreground sm:col-span-2">
						{t(duplicate ? 'servers.card.vm_duplicate' : 'servers.card.vm_hint')}
					</p>
					<div class="grid grid-cols-3 gap-2 sm:col-span-2">
						<label>CPU<Input type="number" min={1} max={16} required bind:value={cpu} /></label>
						<label
							>RAM (GiB)<Input
								type="number"
								min={1}
								max={32}
								required
								bind:value={memory} /></label>
						<label
							>{t('servers.card.disk')} (GiB)<Input
								type="number"
								min={8}
								max={512}
								required
								bind:value={disk} /></label>
					</div>
					<label><input type="checkbox" bind:checked={windows} /> Windows</label>
				</fieldset>
				<p class="text-muted-foreground">{t('servers.card.vm_help')}</p>
				<Button type="submit" disabled={!valid || busy || failed}
					>{t('servers.card.vm_create')}</Button>
			</form>
		{:else}<p>{t('servers.card.vm_need_iso')}</p>{/if}
	</section>
{/if}
