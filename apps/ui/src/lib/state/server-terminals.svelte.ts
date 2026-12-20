import { mount, unmount } from 'svelte';
import ServerTerminalTab from '#lib/components/servers/server-terminal-tab.svelte';

// Server shells live here, not in the page that opened them: navigating away
// would otherwise close the WebSocket, and the API hangs up the PTY with it
// (an apt or dnf run dies halfway). Each shell is mounted once into a detached
// element; the server page or the floating dock adopts that element to show it.

export type TerminalStatus = 'connecting' | 'connected' | 'reconnecting' | 'error' | 'disconnected';

export type ServerTerminalSession = {
	id: string;
	organizationId: string;
	serverId: string;
	serverName: string;
	number: number;
	status: TerminalStatus;
	/** OSC 9;4 progress, 0-100, or null when the shell reports none. */
	progress: number | null;
};

type Mounted = {
	element: HTMLDivElement;
	component: ReturnType<typeof mount>;
	props: { active: boolean };
};

export const serverTerminals = $state<{
	sessions: ServerTerminalSession[];
	/** Sessions a page shows inline; the dock shows the rest. */
	claimed: Record<string, true>;
	dockActiveId: string;
	dockMinimized: boolean;
}>({ sessions: [], claimed: {}, dockActiveId: '', dockMinimized: false });

const mounted = new Map<string, Mounted>();
let nextId = 1;

export function sessionsForServer(serverId: string) {
	return serverTerminals.sessions.filter((session) => session.serverId === serverId);
}

export function dockedSessions() {
	return serverTerminals.sessions.filter((session) => !serverTerminals.claimed[session.id]);
}

export function openServerTerminal(input: {
	organizationId: string;
	serverId: string;
	serverName: string;
}): string {
	const id = `server-terminal-${nextId++}`;
	const number =
		Math.max(0, ...sessionsForServer(input.serverId).map((session) => session.number)) + 1;
	serverTerminals.sessions.push({
		id,
		...input,
		number,
		status: 'connecting',
		progress: null,
	});
	const element = document.createElement('div');
	element.className = 'absolute inset-0';
	const props = $state({ active: false });
	const component = mount(ServerTerminalTab, {
		target: element,
		props: {
			get active() {
				return props.active;
			},
			organizationId: input.organizationId,
			serverId: input.serverId,
			onStatusChange: (status: TerminalStatus, progress: number | null) => {
				const session = serverTerminals.sessions.find((item) => item.id === id);
				if (!session) return;
				session.status = status;
				session.progress = progress;
			},
		},
	});
	mounted.set(id, { element, component, props });
	return id;
}

export function closeServerTerminal(id: string) {
	const entry = mounted.get(id);
	mounted.delete(id);
	if (entry) {
		void unmount(entry.component);
		entry.element.remove();
	}
	const index = serverTerminals.sessions.findIndex((session) => session.id === id);
	if (index >= 0) serverTerminals.sessions.splice(index, 1);
	delete serverTerminals.claimed[id];
	if (serverTerminals.dockActiveId === id) serverTerminals.dockActiveId = '';
}

export function closeAllServerTerminals() {
	for (const id of [...mounted.keys()]) closeServerTerminal(id);
}

/**
 * Svelte attachment: moves the session's terminal into `node` while attached.
 * `claim` marks it as shown by a page, so the dock lets go of it.
 */
export function adoptTerminal(id: string, claim: boolean) {
	return (node: HTMLElement) => {
		const entry = mounted.get(id);
		if (!entry) return;
		if (claim) serverTerminals.claimed[id] = true;
		node.appendChild(entry.element);
		return () => {
			if (claim) delete serverTerminals.claimed[id];
			// Another slot may have adopted it already; leave it there.
			if (entry.element.parentElement !== node) return;
			entry.props.active = false;
			entry.element.remove();
		};
	};
}

/** Whether the shell is on screen: only then does it fit itself and take zoom keys. */
export function setTerminalActive(id: string, active: boolean) {
	const entry = mounted.get(id);
	if (entry) entry.props.active = active;
}
