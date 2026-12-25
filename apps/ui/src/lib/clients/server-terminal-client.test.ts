import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { openServerTerminalSocket } from './server-terminal-client';

class MockWebSocket {
	static instances: MockWebSocket[] = [];
	static readonly CONNECTING = 0;
	static readonly OPEN = 1;
	static readonly CLOSED = 3;
	readonly url: string;
	readyState = MockWebSocket.CONNECTING;
	binaryType = '';
	listeners: Record<string, Array<(event: unknown) => void>> = {};

	constructor(url: string) {
		this.url = url;
		MockWebSocket.instances.push(this);
	}

	send = vi.fn();
	close = vi.fn(() => {
		this.readyState = MockWebSocket.CLOSED;
	});
	addEventListener(type: string, callback: (event: unknown) => void) {
		(this.listeners[type] ??= []).push(callback);
	}
	removeEventListener(type: string, callback: (event: unknown) => void) {
		this.listeners[type] = (this.listeners[type] ?? []).filter((listener) => listener !== callback);
	}
}

beforeEach(() => {
	MockWebSocket.instances = [];
	vi.stubGlobal('WebSocket', MockWebSocket as unknown as typeof WebSocket);
});

afterEach(() => vi.unstubAllGlobals());

describe('openServerTerminalSocket', () => {
	it('opens the scoped SSH terminal endpoint with the bare shell name', () => {
		const socket = openServerTerminalSocket('org/a', 'server b', 'bash');
		const native = socket.socket as unknown as MockWebSocket;
		expect(native.url).toContain('/organizations/org%2Fa/servers/server%20b/terminal/ws');
		expect(native.url).toContain('shell=bash');
		// The executable path is never sent — the API resolves the name.
		expect(native.url).not.toContain('%2Fbin%2F');
		expect(native.binaryType).toBe('arraybuffer');
	});

	it('uses bash by default so line history works', () => {
		openServerTerminalSocket('org', 'server');
		expect(MockWebSocket.instances[0].url).toContain('shell=bash');
	});

	it('resumes a kept shell from the bytes it already has', () => {
		const socket = openServerTerminalSocket('org', 'server', 'bash', { id: 'abc', offset: 42 });
		const native = socket.socket as unknown as MockWebSocket;
		expect(native.url).toContain('resume=abc');
		expect(native.url).toContain('offset=42');
		const emit = (data: unknown) => native.listeners.message?.forEach((cb) => cb({ data }));
		const sessions: Array<{ id: string; offset: number }> = [];
		socket.onSession((session) => sessions.push(session));
		emit('{"type":"session","id":"abc","offset":42}');
		emit(new Uint8Array([1, 2, 3]).buffer);
		expect(sessions).toEqual([{ id: 'abc', offset: 42 }]);
		expect(socket.receivedOffset).toBe(45);
	});

	it('reports a shell that ended so the caller stops retrying', () => {
		const socket = openServerTerminalSocket('org', 'server', 'bash', { id: 'gone', offset: 0 });
		const native = socket.socket as unknown as MockWebSocket;
		native.listeners.message?.forEach((cb) =>
			cb({ data: '{"type":"error","code":"session_ended","message":"This shell has ended"}' }),
		);
		expect(socket.errorCode).toBe('session_ended');
	});

	it('asks the API to end the shell only on an explicit close', () => {
		const socket = openServerTerminalSocket('org', 'server');
		const native = socket.socket as unknown as MockWebSocket;
		native.readyState = MockWebSocket.OPEN;
		socket.closeSession();
		expect(native.send).toHaveBeenCalledWith('{"type":"close"}');
		expect(native.close).toHaveBeenCalled();
	});
});
