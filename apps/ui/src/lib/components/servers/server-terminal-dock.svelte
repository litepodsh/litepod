<script lang="ts">
	import { onDestroy } from 'svelte';
	import ArrowUpRightIcon from '@lucide/svelte/icons/arrow-up-right';
	import Maximize2Icon from '@lucide/svelte/icons/maximize-2';
	import Minimize2Icon from '@lucide/svelte/icons/minimize-2';
	import MinusIcon from '@lucide/svelte/icons/minus';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import TerminalIcon from '@lucide/svelte/icons/terminal';
	import XIcon from '@lucide/svelte/icons/x';
	import { assistantState } from '#lib/state/assistant.svelte.js';
	import {
		closeAllServerTerminals,
		closeServerTerminal,
		dockedSessions,
		openServerTerminal,
		serverTerminals,
		type ServerTerminalSession,
	} from '#lib/state/server-terminals.svelte.js';
	import { confirmCloseTerminal, statusDotClass } from './server-terminal-status.js';
	import ServerTerminalSlot from './server-terminal-slot.svelte';
	import { t } from '#lib/i18n/index.svelte.js';

	// Floating picture-in-picture for server shells no page is showing, so a
	// long command keeps running (and stays visible) while you browse elsewhere.
	const docked = $derived(dockedSessions());
	const current = $derived(
		docked.find((session) => session.id === serverTerminals.dockActiveId) ?? docked.at(-1),
	);
	const progress = $derived(docked.find((session) => session.progress !== null)?.progress ?? null);
	let large = $state(false);
	let offset = $state({ x: 0, y: 0 });
	let panel = $state<HTMLElement | null>(null);
	let drag: { x: number; y: number; ox: number; oy: number } | null = null;

	// Leaving the app (logout) unmounts the layout; the shells must not outlive it.
	onDestroy(closeAllServerTerminals);

	function label(session: ServerTerminalSession) {
		return t('servers.dock.session_label', { name: session.serverName, number: session.number });
	}
	function close(session: ServerTerminalSession) {
		if (confirmCloseTerminal(session)) closeServerTerminal(session.id);
	}
	function newShell() {
		if (!current) return;
		serverTerminals.dockActiveId = openServerTerminal({
			organizationId: current.organizationId,
			serverId: current.serverId,
			serverName: current.serverName,
		});
	}
	function clamp(next: { x: number; y: number }) {
		const width = panel?.offsetWidth ?? 0;
		const height = panel?.offsetHeight ?? 0;
		const margin = 16;
		return {
			x: Math.min(0, Math.max(next.x, -(window.innerWidth - width - margin * 2))),
			y: Math.min(0, Math.max(next.y, -(window.innerHeight - height - margin * 2))),
		};
	}
	function startDrag(event: PointerEvent) {
		if ((event.target as HTMLElement).closest('button, a')) return;
		drag = { x: event.clientX, y: event.clientY, ox: offset.x, oy: offset.y };
		(event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
	}
	function moveDrag(event: PointerEvent) {
		if (!drag) return;
		offset = clamp({
			x: drag.ox + event.clientX - drag.x,
			y: drag.oy + event.clientY - drag.y,
		});
	}
	function endDrag() {
		drag = null;
	}
</script>

<svelte:window onresize={() => (offset = clamp(offset))} />

{#if docked.length && current}
	<div
		bind:this={panel}
		class="fixed bottom-4 z-40"
		style:right={assistantState.mode !== 'nav' ? `${assistantState.assistantWidth + 1}rem` : '1rem'}
		style:transform={`translate(${offset.x}px, ${offset.y}px)`}>
		{#if serverTerminals.dockMinimized}
			<button
				type="button"
				class="lp-lifted flex h-10 items-center gap-2 rounded-full border bg-background px-4 text-sm hover:bg-muted"
				title={t('servers.dock.restore')}
				onclick={() => (serverTerminals.dockMinimized = false)}>
				<TerminalIcon class="size-4" />
				<span class="font-medium">{t('servers.dock.title')}</span>
				<span class="flex items-center gap-1">
					{#each docked as session (session.id)}
						<span class={`size-2 rounded-full ${statusDotClass(session.status)}`}></span>
					{/each}
				</span>
				{#if progress !== null}
					<span class="font-mono text-xs text-muted-foreground tabular-nums">{progress}%</span>
				{/if}
			</button>
		{:else}
			<div
				class="lp-lifted flex flex-col overflow-hidden rounded-2xl border bg-background transition-[width,height] duration-200 {large
					? 'h-[70dvh] w-[min(64rem,calc(100vw-2rem))]'
					: 'h-[24rem] w-[min(40rem,calc(100vw-2rem))]'}">
				<div
					class="flex cursor-grab touch-none items-center gap-1 border-b bg-muted/30 py-1 pr-1 pl-2 select-none active:cursor-grabbing"
					role="toolbar"
					tabindex="-1"
					aria-label={t('servers.dock.title')}
					onpointerdown={startDrag}
					onpointermove={moveDrag}
					onpointerup={endDrag}
					onpointercancel={endDrag}>
					<TerminalIcon class="size-4 shrink-0 text-muted-foreground" />
					<div class="flex min-w-0 flex-1 items-center gap-1 overflow-x-auto">
						{#each docked as session (session.id)}
							<div
								class="group flex shrink-0 items-center rounded-lg text-xs {session.id ===
								current.id
									? 'bg-background shadow-sm'
									: 'text-muted-foreground hover:bg-background/60'}">
								<button
									type="button"
									class="flex h-7 items-center gap-1.5 pl-2.5"
									onclick={() => (serverTerminals.dockActiveId = session.id)}>
									<span class={`size-2 rounded-full ${statusDotClass(session.status)}`}></span>
									<span class="max-w-40 truncate">{label(session)}</span>
									{#if session.progress !== null}
										<span class="font-mono text-muted-foreground tabular-nums"
											>{session.progress}%</span>
									{/if}
								</button>
								<button
									type="button"
									class="grid size-7 place-items-center rounded-md text-muted-foreground hover:text-foreground"
									title={t('servers.dock.close')}
									aria-label={t('servers.dock.close')}
									onclick={() => close(session)}><XIcon class="size-3.5" /></button>
							</div>
						{/each}
					</div>
					<button
						type="button"
						class="grid size-7 shrink-0 place-items-center rounded-md text-muted-foreground hover:bg-background hover:text-foreground"
						title={t('servers.dock.new_shell')}
						aria-label={t('servers.dock.new_shell')}
						onclick={newShell}><PlusIcon class="size-4" /></button>
					<a
						class="grid size-7 shrink-0 place-items-center rounded-md text-muted-foreground hover:bg-background hover:text-foreground"
						href={`/organizations/${encodeURIComponent(current.organizationId)}/servers/${encodeURIComponent(current.serverId)}?tab=terminal`}
						title={t('servers.dock.open_page')}
						aria-label={t('servers.dock.open_page')}><ArrowUpRightIcon class="size-4" /></a>
					<button
						type="button"
						class="grid size-7 shrink-0 place-items-center rounded-md text-muted-foreground hover:bg-background hover:text-foreground"
						title={large ? t('servers.dock.shrink') : t('servers.dock.enlarge')}
						aria-label={large ? t('servers.dock.shrink') : t('servers.dock.enlarge')}
						onclick={() => {
							large = !large;
							requestAnimationFrame(() => (offset = clamp(offset)));
						}}>
						{#if large}<Minimize2Icon class="size-4" />{:else}<Maximize2Icon class="size-4" />{/if}
					</button>
					<button
						type="button"
						class="grid size-7 shrink-0 place-items-center rounded-md text-muted-foreground hover:bg-background hover:text-foreground"
						title={t('servers.dock.minimize')}
						aria-label={t('servers.dock.minimize')}
						onclick={() => (serverTerminals.dockMinimized = true)}
						><MinusIcon class="size-4" /></button>
				</div>
				<div class="relative min-h-0 flex-1">
					{#each docked as session (session.id)}
						<ServerTerminalSlot id={session.id} active={session.id === current.id} />
					{/each}
				</div>
			</div>
		{/if}
	</div>
{/if}
