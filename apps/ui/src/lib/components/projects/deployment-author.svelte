<script lang="ts">
	import type { DeploymentRunActorDto } from '#lib/clients/project-client.js';
	import * as Avatar from '#lib/components/ui/avatar/index.js';
	import { avatarUrl } from '#lib/utils/avatar.js';
	import { deploymentAuthor } from '#lib/utils/deployment-author.js';
	import { t } from '#lib/i18n/index.svelte.js';
	import AgentIcon from '#lib/components/icons/agent-icon.svelte';
	import SparklesIcon from '@lucide/svelte/icons/sparkles';
	import TerminalIcon from '@lucide/svelte/icons/square-terminal';

	let {
		actor = null,
		fromCli = false,
		triggeredBy = null,
		commitAuthorName = null,
		commitAuthorEmail = null,
		mcpClient = null,
		mcpAgent = null,
	}: {
		actor?: DeploymentRunActorDto | null;
		fromCli?: boolean;
		triggeredBy?: string | null;
		commitAuthorName?: string | null;
		commitAuthorEmail?: string | null;
		mcpClient?: string | null;
		mcpAgent?: string | null;
	} = $props();

	let author = $derived(
		deploymentAuthor(actor, triggeredBy, commitAuthorName, commitAuthorEmail, mcpClient),
	);
	const label = $derived.by(() => {
		if (author.kind === 'automatic') return t('organizations.queue.automatic');
		if (author.kind === 'deleted') return t('organizations.queue.deleted_user');
		if (author.kind === 'assistant' && !mcpClient)
			return actor
				? t('organizations.queue.confirmed_by', { name: actor.name })
				: t('organizations.queue.assistant');
		return author.label;
	});
</script>

<span
	class="flex min-w-0 max-w-full items-center gap-1.5 text-xs text-muted-foreground normal-case"
	title={fromCli ? `${label} · Litepod CLI` : label}>
	{#if fromCli}
		<TerminalIcon class="size-3.5 shrink-0" aria-label="Litepod CLI" role="img" />
	{/if}
	{#if author.seed}
		<Avatar.Root size="sm">
			<Avatar.Image src={avatarUrl(author.seed.toLocaleLowerCase())} alt="" />
			<Avatar.Fallback>{author.initials.toLocaleLowerCase()}</Avatar.Fallback>
		</Avatar.Root>
	{:else if mcpClient}
		<AgentIcon agent={mcpAgent} class="size-3.5 shrink-0" />
	{:else if author.kind === 'assistant'}
		<!-- No avatar to show, and "ai assistant" alone reads as a username. -->
		<SparklesIcon class="text-primary size-3.5 shrink-0" aria-hidden="true" />
	{/if}
	<span class="truncate">{label}</span>
</span>
