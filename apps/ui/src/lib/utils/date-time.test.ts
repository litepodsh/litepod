import { expect, it } from 'vitest';
import {
	formatDate,
	formatDateTime,
	formatSqliteDate,
	isExpired,
	parseTimestamp,
	utcIso,
} from './date-time.js';

it('reads SQLite dates as UTC and preserves explicit offsets', () => {
	const date = new Date('2024-03-01T01:02:03.123+02:00');
	expect(formatSqliteDate(date)).toBe('2024-02-29 23:02:03');
	for (const value of [
		'2024-02-29 23:02:03.123',
		'2024-02-29T23:02:03.123Z',
		'2024-03-01T01:02:03.123+02:00',
	]) {
		expect(parseTimestamp(value)).toBe(date.getTime());
		expect(formatDateTime(value)).toBe(date.toLocaleString());
		expect(formatDate(value)).toBe(date.toLocaleDateString());
	}
	expect(utcIso('2024-02-29 23:02:03')).toBe('2024-02-29T23:02:03Z');
});

it('keeps missing and invalid dates distinct from the Unix epoch', () => {
	expect(formatDateTime(null)).toBe('—');
	expect(formatDateTime('invalid')).toBe('invalid');
	expect(formatDateTime(0)).toBe(new Date(0).toLocaleString());
	expect(parseTimestamp('invalid')).toBeNull();
	expect(isExpired(null)).toBe(false);
	expect(isExpired('invalid')).toBe(false);
	expect(isExpired('1970-01-01 00:00:00', 0)).toBe(false);
	expect(isExpired('1970-01-01 01:00:00+01:00', 1)).toBe(true);
});
