import { describe, expect, it } from 'vitest';

import {
	containerSizeBytes,
	hostMemoryUsed,
	resourcePercent,
	sortContainerUsage,
} from './podman-monitoring';

describe('podman monitoring helpers', () => {
	it('counts reclaimable memory as available and falls back to free memory only when needed', () => {
		const host = { memTotal: 8192, memFree: 512 };
		expect(hostMemoryUsed({ ...host, memAvailable: 6144 })).toBe(2048);
		expect(hostMemoryUsed({ ...host, memAvailable: 0 })).toBe(8192);
		expect(hostMemoryUsed(host)).toBe(7680);
		expect(hostMemoryUsed({ memTotal: 8192 })).toBeUndefined();
	});

	it('normalizes resource percentages and keeps invalid capacity unavailable', () => {
		expect(resourcePercent(512, 1024)).toBe(50);
		expect(resourcePercent(1, 0)).toBeNull();
	});

	it('parses Podman container sizes', () => {
		expect(containerSizeBytes('1.5 MiB')).toBe(1.5 * 1024 ** 2);
		expect(containerSizeBytes(42)).toBe(42);
		expect(containerSizeBytes('unknown')).toBeNull();
	});

	it('orders unavailable metrics after measured consumers', () => {
		const result = sortContainerUsage(
			[
				{ id: 'idle', name: 'idle', cpu: null, memory: null, disk: null },
				{ id: 'busy', name: 'busy', cpu: 12, memory: 1, disk: 2 },
			],
			'cpu',
		);
		expect(result.map((item) => item.name)).toEqual(['busy', 'idle']);
	});
});
