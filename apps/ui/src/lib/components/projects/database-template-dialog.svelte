<script lang="ts">
	import * as Dialog from '#lib/components/ui/dialog/index.js';
	import DialogScrollContent from '#lib/components/custom/dialog-scroll-content.svelte';
	import type { ApplicationDto, ServerSummaryDto } from '#lib/clients/project-client.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import ServerPicker from '#lib/components/servers/server-picker.svelte';
	import PostgresTemplateDialog from '#lib/components/projects/postgres-template-dialog.svelte';
	import MariaDbTemplateDialog from '#lib/components/projects/mariadb-template-dialog.svelte';
	import DragonflyDbTemplateDialog from '#lib/components/projects/dragonflydb-template-dialog.svelte';
	import KeyDbTemplateDialog from '#lib/components/projects/keydb-template-dialog.svelte';
	import SqlServerTemplateDialog from '#lib/components/projects/sqlserver-template-dialog.svelte';
	import MongoDbTemplateDialog from '#lib/components/projects/mongodb-template-dialog.svelte';
	import ClickHouseTemplateDialog from '#lib/components/projects/clickhouse-template-dialog.svelte';
	import PostgresIcon from '#lib/components/icons/postgres-icon.svelte';
	import MariaDbIcon from '#lib/components/icons/mariadb-icon.svelte';
	import DragonflyDbIcon from '#lib/components/icons/dragonflydb-icon.svelte';
	import KeyDbIcon from '#lib/components/icons/keydb-icon.svelte';
	import SqlServerIcon from '#lib/components/icons/sqlserver-icon.svelte';
	import MongoDbIcon from '#lib/components/icons/mongodb-icon.svelte';
	import ClickHouseIcon from '#lib/components/icons/clickhouse-icon.svelte';
	import { t } from '#lib/i18n/index.svelte.js';

	const templates = $derived([
		{
			name: 'PostgreSQL',
			description: t('projects.template_common.relational_database'),
			success: t('projects.environment.created_postgres'),
			Icon: PostgresIcon,
			iconClass: 'size-7 text-primary',
			Form: PostgresTemplateDialog,
		},
		{
			name: 'MariaDB',
			description: t('projects.template_common.relational_database'),
			success: t('projects.environment.created_mariadb'),
			Icon: MariaDbIcon,
			iconClass: 'size-7',
			Form: MariaDbTemplateDialog,
		},
		{
			name: 'DragonflyDB',
			description: t('projects.template_common.redis_compatible_database'),
			success: t('projects.environment.created_dragonfly'),
			Icon: DragonflyDbIcon,
			iconClass: 'size-7',
			Form: DragonflyDbTemplateDialog,
		},
		{
			name: 'KeyDB',
			description: t('projects.template_common.redis_compatible_database'),
			success: t('projects.environment.created_keydb'),
			Icon: KeyDbIcon,
			iconClass: 'size-7',
			Form: KeyDbTemplateDialog,
		},
		{
			name: t('projects.template_catalog.mssql_developer_edition'),
			description: t('projects.template_catalog.microsoft_sql_server'),
			success: t('projects.environment.created_sqlserver'),
			Icon: SqlServerIcon,
			iconClass: 'size-7',
			Form: SqlServerTemplateDialog,
		},
		{
			name: 'MongoDB',
			description: t('projects.template_common.document_database'),
			success: t('projects.environment.created_mongodb'),
			Icon: MongoDbIcon,
			iconClass: 'size-7',
			Form: MongoDbTemplateDialog,
		},
		{
			name: 'ClickHouse',
			description: t('projects.template_common.analytical_database'),
			success: t('projects.environment.created_clickhouse'),
			Icon: ClickHouseIcon,
			iconClass: 'size-7 text-primary',
			Form: ClickHouseTemplateDialog,
		},
	]);

	type Created = { application: ApplicationDto };

	let {
		open = $bindable(false),
		organizationId,
		projectId,
		environmentId,
		applications = [],
		servers = [],
		onCreated,
	}: {
		open?: boolean;
		organizationId: string;
		projectId: string;
		environmentId: string;
		applications?: Pick<ApplicationDto, 'id' | 'name'>[];
		servers?: ServerSummaryDto[];
		onCreated: (created: Created, message: string) => Promise<void>;
	} = $props();

	const takenNames = $derived(new Set(applications.map((app) => app.name)));
	let selected = $state<number | null>(null);
	let serverId = $state('');

	function close() {
		open = false;
	}

	function returnToCatalog() {
		selected = null;
	}

	$effect(() => {
		if (open && !serverId && servers.length > 0) {
			serverId =
				servers.length === 1
					? servers[0].id
					: (servers.find((s) => s.name.toLowerCase().includes('local'))?.id ?? '');
		}
		if (!open) {
			selected = null;
			serverId = '';
		}
	});
</script>

<Dialog.Root bind:open>
	<DialogScrollContent class="sm:max-w-3xl">
		{#if selected === null}
			<Dialog.Header>
				<Dialog.Title>{t('projects.template_catalog.create_database')}</Dialog.Title>
				<Dialog.Description
					>{t('projects.template_catalog.select_template_hint')}</Dialog.Description>
			</Dialog.Header>
			<div class="grid gap-2">
				<Label for="database-template-server">{t('organizations.common.server')}</Label>
				<ServerPicker
					{servers}
					bind:value={serverId}
					placeholder={t('projects.template_common.choose_ready_server')}
					searchPlaceholder={t('organizations.common.search_servers')}
					emptyText={t('organizations.common.no_servers_found')}
					triggerClass="w-full" />
				{#if servers.length === 0}<p class="text-sm text-destructive">
						{t('projects.template_common.no_ready_servers')}
					</p>{/if}
			</div>
			<div class="grid gap-3 sm:grid-cols-2">
				{#each templates as template, index (template.Form)}
					<button
						type="button"
						class="flex items-center gap-3 rounded-xl border p-4 text-left transition-colors hover:border-primary/50 hover:bg-accent"
						onclick={() => (selected = index)}>
						<template.Icon class={template.iconClass} />
						<span>
							<span class="block font-medium">{template.name}</span>
							<span class="text-sm text-muted-foreground">{template.description}</span>
						</span>
					</button>
				{/each}
			</div>
		{:else}
			{@const template = templates[selected]}
			<template.Form
				{takenNames}
				{organizationId}
				{projectId}
				{environmentId}
				{servers}
				{serverId}
				onCreated={(created: Created) => onCreated(created, template.success)}
				onBack={returnToCatalog}
				onCancel={close} />
		{/if}
	</DialogScrollContent>
</Dialog.Root>
