import { parseTimestamp } from './date-time.js';

const UNITS: [label: string, seconds: number][] = [
	['d', 86_400],
	['h', 3_600],
	['m', 60],
	['s', 1],
];

/** "90061" -> "1d 1h", keeping at most the two largest non-zero units. */
export function formatDurationSeconds(totalSeconds: number): string {
	const seconds = Math.max(0, Math.floor(totalSeconds));
	if (seconds === 0) return '0s';

	const parts: string[] = [];
	let rest = seconds;
	for (const [label, size] of UNITS) {
		const value = Math.floor(rest / size);
		rest -= value * size;
		if (value > 0) parts.push(`${value}${label}`);
		if (parts.length === 2) break;
	}
	return parts.join(' ');
}

export function formatDurationMs(ms: number | null): string {
	return ms === null ? '-' : formatDurationSeconds(ms / 1000);
}

/** Live relative label: "never", "12s ago", "3m 20s ago". */
export function formatRelative(iso: string | null, now: number = Date.now()): string {
	if (!iso) return 'never';
	const then = parseTimestamp(iso);
	if (then === null) return 'never';
	const seconds = Math.floor((now - then) / 1_000);
	if (seconds < 1) return 'just now';
	return `${formatDurationSeconds(seconds)} ago`;
}
