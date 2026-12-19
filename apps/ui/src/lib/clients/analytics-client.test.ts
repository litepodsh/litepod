import { describe, expect, it, vi } from 'vitest';
import { api } from './base-client';
import {
	getOrganizationAnalytics,
	getOrganizationPathAnalytics,
	endpointPath,
	formatLatency,
	sumSparklines,
} from './analytics-client';

vi.mock('./base-client', () => ({ api: vi.fn(async () => ({ data: {} })) }));

it('keeps the selected scope when inspecting a path', async () => {
	await getOrganizationAnalytics('org', '24h');
	expect(api).toHaveBeenLastCalledWith('/api/v1/organizations/org/analytics?range=24h');
	await getOrganizationAnalytics('org', '7d', 'host a');
	expect(api).toHaveBeenLastCalledWith(
		'/api/v1/organizations/org/servers/host%20a/analytics?range=7d',
	);
	await getOrganizationPathAnalytics('org', '/api/items', '7d', 'host a', 'app&b');
	expect(api).toHaveBeenLastCalledWith(
		'/api/v1/organizations/org/servers/host%20a/analytics/path?path=%2Fapi%2Fitems&range=7d&application_id=app%26b',
	);
});

it('sums the sparklines of the given apps only', () => {
	const sparklines = {
		bucket_seconds: 1800,
		since: 0,
		applications: { a: [1, 2, 3], b: [10, 0, 1], c: [100, 100, 100] },
	};
	expect(sumSparklines(sparklines, ['a', 'b', 'missing'])).toEqual([11, 2, 4]);
	expect(sumSparklines(sparklines, ['missing'])).toEqual([]);
	expect(sumSparklines(null, ['a'])).toEqual([]);
});

it('formats latency in ms or seconds', () => {
	expect(formatLatency(null)).toBe('-');
	expect(formatLatency(42.4)).toBe('42 ms');
	expect(formatLatency(2500)).toBe('2.5 s');
	expect(formatLatency(12_000)).toBe('12 s');
});

describe('endpointPath', () => {
	it('turns what was typed or pasted into the stored path', () => {
		expect(endpointPath(' /version.json ')).toBe('/version.json');
		expect(endpointPath('version.json')).toBe('/version.json');
		expect(endpointPath('/api/items?page=2#top')).toBe('/api/items');
		expect(endpointPath('https://litepod.sh/version.json')).toBe('/version.json');
	});

	it('returns null when there is no path', () => {
		expect(endpointPath('   ')).toBeNull();
		expect(endpointPath('http://')).toBeNull();
	});
});
