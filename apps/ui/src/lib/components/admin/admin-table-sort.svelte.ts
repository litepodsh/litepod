import { i18n } from '#lib/i18n/index.svelte.js';

type Direction = 'ascending' | 'descending';
type SortValue = string | number | null | undefined;

export function createAdminTableSort<Row, Column extends string>(
	values: Record<Column, (row: Row) => SortValue>,
	initial: NoInfer<Column>,
) {
	let selected = $state(initial);
	let direction = $state<Direction>('descending');
	const collator = $derived(new Intl.Collator(i18n.locale, { sensitivity: 'base' }));

	return {
		columns: Object.keys(values) as Column[],
		directionFor(column: Column) {
			return column === selected ? direction : undefined;
		},
		toggle(column: Column, firstDirection: Direction) {
			if (column === selected) {
				direction = direction === 'ascending' ? 'descending' : 'ascending';
			} else {
				selected = column;
				direction = firstDirection;
			}
		},
		rows(rows: readonly Row[]) {
			const value = values[selected];
			const order = direction === 'descending' ? -1 : 1;
			return rows.toSorted((a, b) => {
				const first = value(a);
				const second = value(b);
				if (first === second) return 0;
				if (first == null) return second == null ? 0 : 1;
				if (second == null) return -1;
				const comparison =
					typeof first === 'string' && typeof second === 'string'
						? collator.compare(first, second)
						: Number(first) - Number(second);
				return order * comparison;
			});
		},
	};
}

export function adminTimestamp(iso: string | null | undefined) {
	if (!iso) return null;
	// SQLite's datetime('now') omits the UTC offset.
	const timestamp = Date.parse(iso.replace(/^(\d{4}-\d{2}-\d{2}) (\d{2}:\d{2}:\d{2})$/, '$1T$2Z'));
	return Number.isNaN(timestamp) ? null : timestamp;
}

export function formatAdminDate(iso: string | null | undefined) {
	if (!iso) return '—';
	const timestamp = adminTimestamp(iso);
	return timestamp === null ? iso : new Date(timestamp).toLocaleString();
}
