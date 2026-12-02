<script lang="ts">
	import * as Card from '#lib/components/ui/card/index.js';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import { Switch } from '#lib/components/ui/switch/index.js';
	import { Textarea } from '#lib/components/ui/textarea/index.js';
	import GitPullRequestIcon from '@lucide/svelte/icons/git-pull-request';
	import {
		getPreviews,
		savePreviews,
		type PreviewDto,
	} from '#lib/clients/project-client.js';
	import { toast, toastError } from '#lib/utils/toast.js';
	import { t } from '#lib/i18n/index.svelte.js';

	let {
		organizationId,
		projectId,
		environmentId,
		applicationId,
		canWrite,
		deployType,
	}: {
		organizationId: string;
		projectId: string;
		environmentId: string;
		applicationId: string;
		canWrite: boolean;
		deployType: string;
	} = $props();

	const applies = $derived(deployType === 'git');

	let enabled = $state(false);
	let maxPreviews = $state(3);
	let username = $state('');
	let password = $state('');
	let hasPassword = $state(false);
	let runtimeVariables = $state('');
	let buildVariables = $state('');
	let previews = $state<PreviewDto[]>([]);
	let saving = $state(false);

	function load(settings: Awaited<ReturnType<typeof getPreviews>>) {
		enabled = settings.enabled;
		maxPreviews = settings.max_previews;
		username = settings.auth_username ?? '';
		hasPassword = settings.has_password;
		runtimeVariables = settings.runtime_variables;
		buildVariables = settings.build_variables;
		previews = settings.previews;
		password = '';
	}

	$effect(() => {
		if (!applies) return;
		getPreviews(organizationId, projectId, environmentId, applicationId)
			.then(load)
			.catch((err) => toastError(err, t('projects.previews.save_failed')));
	});

	async function save(event: SubmitEvent) {
		event.preventDefault();
		saving = true;
		try {
			load(
				await savePreviews(organizationId, projectId, environmentId, applicationId, {
					enabled,
					max_previews: maxPreviews,
					auth_username: username.trim(),
					auth_password: password,
					runtime_variables: runtimeVariables,
					build_variables: buildVariables,
				}),
			);
			toast.success(t('projects.previews.saved'));
		} catch (err) {
			toastError(err, t('projects.previews.save_failed'));
		} finally {
			saving = false;
		}
	}
</script>

<Card.Root class="max-w-[820px] overflow-hidden">
	<Card.Header>
		<div class="flex items-center gap-2">
			<GitPullRequestIcon class="size-4 text-muted-foreground" />
			<Card.Title>{t('projects.previews.title')}</Card.Title>
		</div>
		<Card.Description>{t('projects.previews.description')}</Card.Description>
	</Card.Header>
	<Card.Content class="pt-2">
		{#if !applies}
			<p class="text-sm text-muted-foreground">{t('projects.previews.not_applicable')}</p>
		{:else}
			<form class="grid gap-5" onsubmit={save}>
				<div class="grid gap-2">
					<div class="flex items-center gap-3">
						<Switch id="previews-enabled" bind:checked={enabled} disabled={!canWrite || saving} />
						<Label for="previews-enabled">{t('projects.previews.enabled')}</Label>
					</div>
					<p class="text-xs text-muted-foreground">{t('projects.previews.github_hint')}</p>
					<p class="text-xs text-muted-foreground">{t('projects.previews.dns_hint')}</p>
				</div>

				<div class="grid gap-2 sm:max-w-48">
					<Label for="previews-max">{t('projects.previews.max_previews')}</Label>
					<Input
						id="previews-max"
						type="number"
						min={1}
						max={20}
						bind:value={maxPreviews}
						disabled={!canWrite || saving} />
				</div>

				<fieldset class="grid gap-2">
					<legend class="text-sm font-medium">{t('projects.previews.auth')}</legend>
					<p class="text-xs text-muted-foreground">{t('projects.previews.auth_hint')}</p>
					<div class="grid gap-3 sm:grid-cols-2">
						<div class="grid gap-2">
							<Label for="previews-username">{t('projects.previews.username')}</Label>
							<Input
								id="previews-username"
								bind:value={username}
								autocomplete="off"
								spellcheck="false"
								disabled={!canWrite || saving} />
						</div>
						<div class="grid gap-2">
							<Label for="previews-password">{t('projects.previews.password')}</Label>
							<Input
								id="previews-password"
								type="password"
								bind:value={password}
								autocomplete="new-password"
								placeholder={hasPassword ? t('projects.previews.password_keep') : ''}
								disabled={!canWrite || saving} />
						</div>
					</div>
				</fieldset>

				<div class="grid gap-2">
					<Label for="previews-runtime">{t('projects.previews.runtime_variables')}</Label>
					<Textarea
						id="previews-runtime"
						class="font-mono text-xs"
						rows={4}
						bind:value={runtimeVariables}
						placeholder="API_KEY=staging-key"
						spellcheck="false"
						disabled={!canWrite || saving} />
				</div>
				<div class="grid gap-2">
					<Label for="previews-build">{t('projects.previews.build_variables')}</Label>
					<Textarea
						id="previews-build"
						class="font-mono text-xs"
						rows={3}
						bind:value={buildVariables}
						spellcheck="false"
						disabled={!canWrite || saving} />
					<p class="text-xs text-muted-foreground">{t('projects.previews.variables_hint')}</p>
				</div>

				{#if canWrite}
					<div>
						<Button type="submit" size="sm" disabled={saving}>{t('projects.previews.save')}</Button>
					</div>
				{/if}
			</form>

			<div class="mt-6 grid gap-2">
				<h3 class="text-sm font-medium">{t('projects.previews.active')}</h3>
				{#if previews.length === 0}
					<p class="text-sm text-muted-foreground">{t('projects.previews.none')}</p>
				{:else}
					<ul class="divide-y rounded-md border">
						{#each previews as preview (preview.id)}
							<li class="flex flex-wrap items-center gap-3 px-3 py-2 text-sm">
								<a
									class="font-medium hover:underline"
									href={`/projects/${encodeURIComponent(projectId)}/environments/${encodeURIComponent(environmentId)}/applications/${encodeURIComponent(preview.id)}`}
									>{t('projects.previews.pull_request', { number: preview.number })}</a>
								<span class="font-mono text-xs text-muted-foreground">{preview.branch}</span>
								{#if preview.status}
									<Badge variant="outline">{preview.status}</Badge>
								{/if}
								{#if preview.url}
									<a
										class="ml-auto truncate text-xs text-muted-foreground hover:underline"
										href={preview.url}
										target="_blank"
										rel="noopener noreferrer">{preview.url}</a>
								{/if}
							</li>
						{/each}
					</ul>
				{/if}
			</div>
		{/if}
	</Card.Content>
</Card.Root>
