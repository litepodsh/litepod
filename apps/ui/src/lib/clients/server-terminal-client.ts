import { API_URL } from './base-client';
import { TerminalSocket } from './terminal-client';

export type ServerTerminalShell = 'sh' | 'bash' | 'zsh' | 'nu' | 'fish' | 'pwsh';

export const SERVER_TERMINAL_SHELLS: readonly ServerTerminalShell[] = [
	'bash',
	'sh',
	'zsh',
	'nu',
	'fish',
	'pwsh',
];

export function openServerTerminalSocket(
	organizationId: string,
	serverId: string,
	// Bare name only — the API resolves it to an absolute path from a fixed
	// allowlist, so no executable path is ever sent over the wire.
	shell: ServerTerminalShell = 'bash',
	// Reattach to a shell the API kept alive after a dropped socket.
	resume?: { id: string; offset: number },
): TerminalSocket {
	const base = API_URL.replace(/^http/, 'ws');
	const params = new URLSearchParams({ shell });
	if (resume) {
		params.set('resume', resume.id);
		params.set('offset', String(resume.offset));
	}
	const url = `${base}/api/v1/organizations/${encodeURIComponent(organizationId)}/servers/${encodeURIComponent(serverId)}/terminal/ws?${params}`;
	return new TerminalSocket(new WebSocket(url));
}
