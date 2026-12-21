const FILE_UNITS = ['B', 'KB', 'MB', 'GB', 'TB'];
const METRIC_UNITS = ['B', 'KiB', 'MiB', 'GiB', 'TiB'];

function scaleBytes(value: number) {
	let unit = 0;
	while (value >= 1024 && unit < FILE_UNITS.length - 1) {
		value /= 1024;
		unit++;
	}
	return { value, unit };
}

export function formatFileSize(bytes: number | null | undefined): string {
	if (bytes == null || !Number.isFinite(bytes)) return '—';
	const { value, unit } = scaleBytes(bytes);
	return `${value.toFixed(unit === 0 ? 0 : 1)} ${FILE_UNITS[unit]}`;
}

export function formatBytes(bytes: number): string {
	const { value, unit } = scaleBytes(bytes);
	const decimals = value >= 10 || Number.isInteger(value) ? 0 : 1;
	return `${value.toFixed(decimals)} ${METRIC_UNITS[unit]}`;
}
