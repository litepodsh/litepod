/**
 * Detects Compose service names that would shadow one of litepod's own containers.
 *
 * Every deployed app joins the shared proxy network, and Compose registers each
 * service name as a DNS alias there. A service named `libsql` therefore answers to
 * the same name the control plane used to dial its own database, and a service
 * named `app` shadows the dashboard's upstream. The API refuses these names on
 * save, validate, and deploy; this mirrors the rule in the editor so the problem
 * is visible while typing.
 *
 * Deliberately a text scan rather than a YAML parse, matching the other compose
 * utilities: it has to keep working while the user is halfway through typing.
 */

export type ServiceLocation = {
	name: string;
	line: number;
	column: number;
	length: number;
};

/** Keep in sync with `RESERVED_SERVICE_NAMES` in `api/src/deployment/compose/validation.rs`. */
export const RESERVED_SERVICE_NAMES = [
	'api',
	'app',
	'buildkit',
	'caddy',
	'dragonfly',
	'libsql',
] as const;

export function isReservedServiceName(value: string): boolean {
	const name = value.trim().toLowerCase();
	return RESERVED_SERVICE_NAMES.some((reserved) => reserved === name);
}

// Match reject_reserved_name in api/src/cqrs/commands/project.rs.
export function isReservedApplicationName(value: string): boolean {
	const slug = value
		.toLowerCase()
		.replace(/[^\p{Alphabetic}\p{Number}]/gu, '-')
		.replace(/^-+|-+$/g, '');
	return isReservedServiceName(slug) || slug === 'litepod' || slug.startsWith('litepod-');
}

const SERVICE_RE = /^(\s+)(['"]?)([\w.-]+)\2\s*:/;

/** Every service declared under `services:`, once each, in file order. */
export function findServices(content: string): ServiceLocation[] {
	const lines = (content || '').split('\n');
	const found: ServiceLocation[] = [];
	const seen = new Set<string>();
	let inServices = false;
	let indent: number | undefined;

	for (let index = 0; index < lines.length; index++) {
		const line = lines[index];
		const trimmed = line.trim();

		if (trimmed.startsWith('#')) continue;
		if (/^services\s*:/.test(line)) {
			indent = undefined;
			inServices = true;
			continue;
		}
		if (!inServices) continue;
		// A non-indented key ends the services block.
		if (trimmed !== '' && !line.startsWith(' ')) {
			inServices = false;
			continue;
		}

		const match = SERVICE_RE.exec(line);
		if (!match) continue;
		indent ??= match[1].length;
		if (match[1].length !== indent || seen.has(match[3])) continue;

		seen.add(match[3]);
		found.push({
			name: match[3],
			line: index + 1,
			column: indent + match[2].length + 1,
			length: match[3].length,
		});
	}

	return found;
}

export function findReservedServices(content: string): ServiceLocation[] {
	const seen = new Set<string>();
	return findServices(content).filter(({ name }) => {
		const key = name.toLowerCase();
		if (!isReservedServiceName(key) || seen.has(key)) return false;
		seen.add(key);
		return true;
	});
}
