const key = (projectId: string) => `lp-project-view:${projectId}`;

export function readCanvasView(projectId: string) {
	try {
		return localStorage.getItem(key(projectId)) === 'canvas';
	} catch {
		return false;
	}
}

export function saveCanvasView(projectId: string, enabled: boolean) {
	try {
		if (enabled) localStorage.setItem(key(projectId), 'canvas');
		else localStorage.removeItem(key(projectId));
	} catch {
		// Keep the switch usable when browser storage is blocked.
	}
}
