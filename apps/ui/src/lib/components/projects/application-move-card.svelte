<script lang="ts">
	import * as Card from '#lib/components/ui/card/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import SearchableDropdown from '#lib/components/custom/searchable-dropdown.svelte';
	import SoftCheckbox from '#lib/components/custom/soft-checkbox.svelte';
	import ArrowRightLeftIcon from '@lucide/svelte/icons/arrow-right-left';
	import {
		getApplicationMove,
		moveApplication,
		type ApplicationMoveDto,
	} from '#lib/clients/project-client.js';
	import { listServers, type Server } from '#lib/clients/server-client.js';
	import { toast, toastError } from '#lib/utils/toast.js';
	import { t } from '#lib/i18n/index.svelte.js';

	let {
		organizationId,
		projectId,
		environmentId,
		applicationId,
		serverId,
		canWrite,
		onMoved,
	}: {
		organizationId: string;
		projectId: string;
		environmentId: string;
		applicationId: string;
		/** The server the application runs on now. */
		serverId: string;
		canWrite: boolean;
		/** Called once a move finishes, to reload the application. */
		onMoved: () => void;
	} = $props();

	let servers = $state<Server[]>([]);
	let targetId = $state<string | null>('');
	let copyVolumes = $state(false);
	let starting = $state(false);
	let move = $state<ApplicationMoveDto | null>(null);

	const running = $derived(move !== null && move.finished_at === null);
	const targets = $derived(
		servers.filter(
			(server) => server.id !== serverId && server.state === 'ready' && server.role !== 'build',
		),
	);
	const items = $derived(
		targets.map((server) => ({
			value: server.id,
			label: server.name,
			description: server.ssh_host ?? undefined,
		})),
	);
	const target = $derived(targets.find((server) => server.id === targetId));
	const current = $derived(servers.find((server) => server.id === serverId));
	// A public-edge server is reached by DNS, so its domains must point at the new address.
	const dnsChange = $derived(
		current?.ingress_mode === 'public_edge' || target?.ingress_mode === 'public_edge',
	);

	$effect(() => {
		Promise.all([
			listServers(organizationId),
			getApplicationMove(organizationId, projectId, environmentId, applicationId),
		])
			.then(([list, latest]) => {
				servers = list;
				move = latest;
			})
			.catch((err) => toastError(err, t('projects.move.failed')));
	});

	// Polls while a move runs; reloads the application when it ends.
	$effect(() => {
		if (!running) return;
		const timer = setInterval(async () => {
			try {
				const latest = await getApplicationMove(
					organizationId,
					projectId,
					environmentId,
					applicationId,
				);
				move = latest;
				if (latest?.finished_at) {
					if (latest.status === 'succeeded') toast.success(t('projects.move.succeeded'));
					else toast.error(latest.error ?? t('projects.move.failed'));
					onMoved();
				}
			} catch {
				// The next tick tries again.
			}
		}, 2000);
		return () => clearInterval(timer);
	});

	async function start(event: SubmitEvent) {
		event.preventDefault();
		if (!targetId) return;
		starting = true;
		try {
			move = await moveApplication(organizationId, projectId, environmentId, applicationId, {
				server_id: targetId,
				copy_volumes: copyVolumes,
			});
			targetId = '';
		} catch (err) {
			toastError(err, t('projects.move.failed'));
		} finally {
			starting = false;
		}
	}
</script>

<Card.Root class="max-w-[820px] overflow-hidden">
	<Card.Header>
		<div class="flex items-center gap-2">
			<ArrowRightLeftIcon class="size-4 text-muted-foreground" />
			<Card.Title>{t('projects.move.title')}</Card.Title>
		</div>
		<Card.Description>{t('projects.move.description')}</Card.Description>
	</Card.Header>
	<Card.Content class="grid gap-4 pt-2">
		{#if move}
			<div
				class="grid gap-1 rounded-[10px] border border-foreground/9 px-3 py-2.5 text-sm"
				role="status">
				<span class="font-medium">
					{t(`projects.move.status_${move.status}`, {
						from: move.source_server_name ?? move.source_server_id,
						to: move.target_server_name ?? move.target_server_id,
					})}
				</span>
				{#if move.error}
					<span class="text-xs text-destructive">{move.error}</span>
				{/if}
			</div>
		{/if}
		{#if canWrite && !running}
			<form class="grid gap-4" onsubmit={start}>
				<div class="grid gap-2">
					<Label>{t('projects.move.server')}</Label>
					<SearchableDropdown
						{items}
						bind:selectedValue={targetId}
						label={t('projects.move.choose')}
						disabled={starting} />
					{#if targets.length === 0}
						<p class="text-xs text-muted-foreground">{t('projects.move.no_servers')}</p>
					{/if}
				</div>
				<label class="flex cursor-pointer items-start gap-3">
					<SoftCheckbox
						checked={copyVolumes}
						disabled={starting}
						onCheckedChange={(next) => (copyVolumes = next === true)}
						class="mt-0.5" />
					<span class="grid gap-0.5">
						<span class="text-[13px] font-medium">{t('projects.move.copy_volumes')}</span>
						<span class="text-xs text-muted-foreground">
							{t(
								copyVolumes ? 'projects.move.copy_volumes_hint' : 'projects.move.config_only_hint',
							)}
						</span>
					</span>
				</label>
				{#if dnsChange}
					<p class="text-xs text-muted-foreground">{t('projects.move.dns_hint')}</p>
				{/if}
				<div>
					<Button type="submit" size="sm" disabled={!target || starting}>
						{target
							? t('projects.move.submit_to', { server: target.name })
							: t('projects.move.submit')}
					</Button>
				</div>
			</form>
		{/if}
	</Card.Content>
</Card.Root>
