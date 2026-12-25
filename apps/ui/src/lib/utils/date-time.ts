// SQLite stores UTC without an offset. Keep any zone supplied by the API.
export function utcIso(value: string): string {
	return value.replace(
		/^(\d{4}-\d{2}-\d{2})[ T](\d{2}:\d{2}:\d{2}(?:\.\d+)?)(Z|[+-]\d{2}:?\d{2})?$/i,
		(_, date, time, zone) => date + 'T' + time + (zone ?? 'Z'),
	);
}

export function parseTimestamp(value: string | null | undefined): number | null {
	if (!value) return null;
	const timestamp = Date.parse(utcIso(value));
	return Number.isNaN(timestamp) ? null : timestamp;
}

export function isExpired(value: string | null | undefined, now = Date.now()): boolean {
	const timestamp = parseTimestamp(value);
	return timestamp !== null && timestamp < now;
}

export function formatSqliteDate(date: Date): string {
	return date.toISOString().slice(0, 19).replace('T', ' ');
}

export function formatDateTime(value: number | string | null | undefined): string {
	if (value == null || value === '') return '—';
	const timestamp = typeof value === 'number' ? value : parseTimestamp(value);
	return timestamp === null ? String(value) : new Date(timestamp).toLocaleString();
}

export function formatDate(value: string | number): string {
	return new Date(typeof value === 'number' ? value : utcIso(value)).toLocaleDateString();
}
