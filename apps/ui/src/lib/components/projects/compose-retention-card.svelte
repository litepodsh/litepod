<script lang="ts">
	import * as Card from '#lib/components/ui/card/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { setComposeRetention } from '#lib/clients/project-client.js';
	import { toastError } from '#lib/utils/toast.js';
	import { t } from '#lib/i18n/index.svelte.js';
	let {
		organizationId,
		projectId,
		environmentId,
		applicationId,
		canWrite,
		value = $bindable(),
	}: {
		organizationId: string;
		projectId: string;
		environmentId: string;
		applicationId: string;
		canWrite: boolean;
		value: number;
	} = $props();
	let mode = $derived(value > 0 ? 'last' : value === -1 ? 'all' : 'none');
	let count = $derived(value > 0 ? value : 1);
	let keep = $derived(mode === 'last' ? count : mode === 'all' ? -1 : 0);
	let saving = $state(false);
	async function save() {
		saving = true;
		try {
			value = (
				await setComposeRetention(organizationId, projectId, environmentId, applicationId, keep)
			).compose_retention;
		} catch (error) {
			toastError(error, t('projects.compose_retention.error'));
		} finally {
			saving = false;
		}
	}
</script>

<Card.Root class="mt-6">
	<Card.Header
		><Card.Title>{t('projects.compose_retention.title')}</Card.Title><Card.Description
			>{t('projects.compose_retention.description')}</Card.Description
		></Card.Header>
	<Card.Content>
		<form
			class="flex flex-wrap items-center gap-3"
			onsubmit={(event) => {
				event.preventDefault();
				void save();
			}}>
			<select
				class="border-input bg-background h-9 rounded-md border px-3 text-sm"
				aria-label={t('projects.compose_retention.title')}
				bind:value={mode}
				disabled={!canWrite || saving}>
				<option value="none">{t('projects.compose_retention.none')}</option><option value="last"
					>{t('projects.compose_retention.last')}</option
				><option value="all">{t('projects.compose_retention.all')}</option></select>
			{#if mode === 'last'}<Input
					class="w-32"
					type="number"
					required
					min={1}
					max={2147483647}
					step={1}
					aria-label={t('projects.compose_retention.count')}
					bind:value={count}
					disabled={!canWrite || saving} />{/if}
			{#if canWrite}<Button type="submit" size="sm" disabled={saving || keep === value}
					>{t('projects.compose_retention.save')}</Button
				>{/if}
		</form>
	</Card.Content></Card.Root>
