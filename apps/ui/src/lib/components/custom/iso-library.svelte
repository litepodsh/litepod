<script lang="ts">
	import { onMount } from 'svelte';
	import { api } from '#lib/clients/base-client.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { t } from '#lib/i18n/index.svelte.js';
	let { org, onFiles }: { org: string; onFiles: (files: string[]) => void } = $props();
	type Image = { name: string; size: number };
	type Library = {
		files: Image[];
		job: (Image & { total: number; state: string }) | null;
		error?: string;
	};
	const endpoint = $derived(
		'/api/v1/organizations/' + encodeURIComponent(org) + '/servers/local/iso',
	);
	let library = $state<Library>();
	let job = $derived(library?.job);
	let url = $state(''),
		name = $state(''),
		hash = $state(''),
		busy = $state(false),
		error = $state(false);
	let files = $state<FileList>();
	let generation = 0;
	const size = (n: number) => (n / 1048576).toFixed(1) + ' MiB';
	async function request(body: object, version: number) {
		const result = (await api<Library>(endpoint, { method: 'POST', body: JSON.stringify(body) }))
			.data;
		if (!result || result.error) throw new Error();
		if (version === generation) {
			library = result;
			onFiles(result.files.map((file) => file.name));
		}
	}
	async function run(action: string, file?: File) {
		const version = ++generation;
		busy = true;
		error = false;
		try {
			if (file) {
				const name = file.name;
				await request({ action, name, total: file.size }, version);
				for (let offset = 0; offset < file.size && version === generation; offset += 524288) {
					const blob = file.slice(offset, offset + 524288);
					const data = await new Promise<string>((resolve, reject) => {
						const reader = new FileReader();
						reader.onload = () => resolve(String(reader.result).split(',')[1]);
						reader.onerror = reject;
						reader.readAsDataURL(blob);
					});
					if (version === generation)
						await request({ action: 'chunk', name, offset, data }, version);
				}
			} else if (action === 'download') {
				await request({ action, url, name, sha256: hash }, version);
				url = '';
				name = '';
				hash = '';
			} else await request(action === 'cancel' ? { action, name: job?.name } : { action }, version);
		} catch {
			if (version === generation) error = true;
		} finally {
			if (version === generation) busy = false;
		}
	}
	onMount(() => {
		void run('list');
		const id = setInterval(() => {
			if (job && !busy && !error && job.state !== 'failed') void run('list');
		}, 2500);
		return () => clearInterval(id);
	});
</script>

<section class="space-y-3 rounded-lg border p-4 text-sm">
	<div class="flex items-center justify-between">
		<strong>{t('servers.card.isos')}</strong><Button
			size="sm"
			variant="outline"
			disabled={busy}
			onclick={() => run('list')}>{t('servers.card.refresh_iso')}</Button>
	</div>
	{#if error}<p role="alert">{t('servers.card.iso_error')}</p>{/if}
	{#each library?.files ?? [] as image}<div class="flex justify-between gap-2">
			<span class="break-all">{image.name}</span><span>{size(image.size)}</span>
		</div>{/each}
	{#if job}
		<div aria-live="polite">
			{job.name} · {t('servers.card.iso_' + job.state)} · {size(job.size)}
			{job.total ? '/ ' + size(job.total) : ''}
		</div>
		<progress class="w-full" value={job.total ? job.size : undefined} max={job.total || 1}
		></progress>
		<Button size="sm" variant="outline" onclick={() => run('cancel')}
			>{t('servers.card.cancel_iso')}</Button>
	{:else if library}
		<form
			class="flex flex-wrap items-center gap-2"
			onsubmit={(e) => {
				e.preventDefault();
				void run('upload', files?.[0]);
			}}>
			<input type="file" accept=".iso" required bind:files /><Button
				size="sm"
				type="submit"
				disabled={busy}>{t('servers.card.send_iso')}</Button>
		</form>
		<p class="text-muted-foreground">{t('servers.card.iso_hint')}</p>
		<form
			class="flex flex-wrap gap-2"
			onsubmit={(e) => {
				e.preventDefault();
				void run('download');
			}}>
			<input
				class="min-w-0 grow rounded border p-2"
				required
				type="url"
				pattern="https://.+"
				placeholder="https://…"
				aria-label="URL"
				bind:value={url} />
			<input
				class="min-w-0 rounded border p-2"
				required
				placeholder="linux.iso"
				aria-label="ISO"
				bind:value={name} />
			<input
				class="min-w-0 rounded border p-2"
				required
				pattern="[0-9a-fA-F]{64}"
				placeholder="SHA-256"
				aria-label="SHA-256"
				bind:value={hash} />
			<Button type="submit" disabled={busy}>{t('servers.card.get_iso')}</Button>
		</form>
	{/if}
</section>
