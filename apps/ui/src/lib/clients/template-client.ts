import { api } from './base-client';
import type { ApplicationDto } from './project-client';

export type CatalogPort = {
	container: number;
	description: string;
	primary: boolean;
	service?: string | null;
};
export type CatalogFile = { filename: string; content: string };
export type CatalogSearchInput = { q?: string; category?: string; limit?: number };
export type CatalogTemplate = {
	id: string;
	name: string;
	description: string;
	version: string;
	categories: string[];
	tags: string[];
	/** OCI platforms every image publishes (`linux/amd64`, `linux/arm64`); empty means unknown. */
	platforms: string[];
	ports: CatalogPort[];
	icon_url: string | null;
	ui_url: string | null;
	website: string | null;
	docs: string | null;
	source: string | null;
	license: string | null;
	/** The app does not fully work over plain http; generated sslip.io domains are http. */
	requires_https?: boolean;
	/** The app stores its URL internally on first boot. */
	url_persisted?: boolean;
	manifest?: CatalogFile;
	compose?: CatalogFile;
	env?: CatalogFile | null;
	setup?: CatalogFile | null;
};
export function catalogTemplatesPath(input: CatalogSearchInput = {}): string {
	const params = new URLSearchParams();
	if (input.q?.trim()) params.set('q', input.q.trim());
	if (input.category?.trim()) params.set('category', input.category.trim());
	if (input.limit !== undefined) params.set('limit', String(input.limit));
	const query = params.toString();
	return `/api/v1/catalog-templates${query ? `?${query}` : ''}`;
}
// Mirrors the catalog `ui` path. Used only where the template detail (and its
// resolved `ui_url`) is not loaded, e.g. an application that only stores its
// catalog_template_id.
export function catalogTemplateDocsUrl(templateId: string): string {
	return `https://templates.litepod.sh/api/v1/templates/${encodeURIComponent(templateId)}`;
}
// The catalog changes only on deploys; reopening the dialog or repeating a search is instant.
const LIST_TTL_MS = 5 * 60_000;
const listCache = new Map<string, { at: number; result: Promise<CatalogTemplate[]> }>();
export function listCatalogTemplates(input: CatalogSearchInput = {}): Promise<CatalogTemplate[]> {
	const path = catalogTemplatesPath(input);
	const hit = listCache.get(path);
	if (hit && Date.now() - hit.at < LIST_TTL_MS) return hit.result;
	const result = api<CatalogTemplate[]>(path).then((response) => response.data ?? []);
	result.catch(() => listCache.delete(path));
	listCache.set(path, { at: Date.now(), result });
	return result;
}
/** `linux/amd64` → `x86_64`, `linux/arm64` → `arm64`; other platforms are left out. */
export function catalogArchitectures(platforms: string[]): string[] {
	const archs = new Set(platforms.map((platform) => platform.split('/')[1]));
	return [archs.has('amd64') && 'x86_64', archs.has('arm64') && 'arm64'].filter(
		(arch): arch is string => !!arch,
	);
}
export async function getCatalogTemplate(id: string): Promise<CatalogTemplate> {
	return (await api<CatalogTemplate>(`/api/v1/catalog-templates/${encodeURIComponent(id)}`)).data!;
}
export async function createCatalogTemplateApplication(
	organizationId: string,
	projectId: string,
	environmentId: string,
	templateId: string,
	serverId: string,
): Promise<ApplicationDto> {
	return (
		await api<ApplicationDto>(
			`/api/v1/organizations/${organizationId}/projects/${projectId}/environments/${environmentId}/catalog-templates/${encodeURIComponent(templateId)}`,
			{ method: 'POST', body: JSON.stringify({ server_id: serverId }) },
		)
	).data!;
}
