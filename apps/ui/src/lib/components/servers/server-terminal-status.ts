import { t } from '#lib/i18n/index.svelte.js';
import type { ServerTerminalSession, TerminalStatus } from '#lib/state/server-terminals.svelte.js';

export function statusDotClass(status: TerminalStatus): string {
	if (status === 'connected') return 'bg-success';
	if (status === 'connecting' || status === 'reconnecting') return 'bg-warning';
	if (status === 'error') return 'bg-destructive';
	return 'bg-muted-foreground';
}

/** Closing a live shell hangs up whatever runs in it, so ask first. */
export function confirmCloseTerminal(session: ServerTerminalSession): boolean {
	// A reconnecting shell is still alive on the server.
	if (session.status !== 'connected' && session.status !== 'reconnecting') return true;
	return window.confirm(t('servers.dock.close_confirm'));
}
