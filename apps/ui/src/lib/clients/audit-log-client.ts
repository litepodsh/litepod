import { catalogs } from '#lib/i18n/catalogs.js';
import { t } from '#lib/i18n/index.svelte.js';
import { API_URL, api } from './base-client';

export type AuditLogDto = {
	id: string;
	action: string;
	target_type: string | null;
	target_id: string | null;
	target_name: string | null;
	metadata: string | null;
	actor_user_id: string | null;
	actor_email: string | null;
	actor_name: string | null;
	actor_token_id: string | null;
	actor_token_name: string | null;
	/** The MCP client behind the action and which known agent it is; null off MCP. */
	mcp_client: string | null;
	mcp_agent: string | null;
	from_cli?: boolean;
	source_ip: string | null;
	user_agent: string | null;
	request_id: string | null;
	outcome: 'success' | 'failure' | null;
	error_message: string | null;
	created_at: string;
};

export type AuditLogFilters = {
	action?: string;
	target_type?: string;
	target_id?: string;
	actor_user_id?: string;
	outcome?: 'success' | 'failure';
	/** A known agent (`claude`, `codex`, ...) or `other` for any other MCP client. */
	agent?: string;
	from?: string;
	to?: string;
};

const ACTION_PREFIX = 'audit-actions.';

/** Every action with a name in `messages/<locale>/audit-actions.toml`. */
export const AUDIT_ACTIONS = Object.keys(catalogs.en)
	.filter((key) => key.startsWith(ACTION_PREFIX))
	.map((key) => key.slice(ACTION_PREFIX.length));

/** The action in the reader's language, or the raw string for one added
 *  server-side without a name yet. */
export function formatAuditAction(action: string): string {
	const key = ACTION_PREFIX + action;
	const label = t(key);
	return label === key ? action : label;
}

export type ListAuditLogsOptions = {
	limit?: number;
	before?: string;
	filters?: AuditLogFilters;
};

export async function listAuditLogs(
	organizationId: string,
	options: ListAuditLogsOptions = {},
): Promise<AuditLogDto[]> {
	const params = new URLSearchParams();
	if (options.limit) params.set('limit', String(options.limit));
	if (options.before) params.set('before', options.before);
	if (options.filters) {
		for (const [key, value] of Object.entries(options.filters)) {
			if (value) params.set(key, String(value));
		}
	}
	const query = params.toString();
	const response = await api<AuditLogDto[]>(
		`/api/v1/organizations/${organizationId}/audit-logs${query ? `?${query}` : ''}`,
	);
	return response.data ?? [];
}

/** `from`/`to` are `YYYY-MM-DD HH:MM:SS` (SQLite's own `datetime()` format) — see
 *  `formatSqliteDate` in audit-logs-panel.svelte for how the UI builds them. */
export function exportAuditLogsUrl(
	organizationId: string,
	options: { from?: string; to?: string } = {},
): string {
	const params = new URLSearchParams();
	if (options.from) params.set('from', options.from);
	if (options.to) params.set('to', options.to);
	const query = params.toString();
	return `${API_URL}/api/v1/organizations/${organizationId}/audit-logs/export${query ? `?${query}` : ''}`;
}
