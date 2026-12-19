<script lang="ts">
	import { Spinner } from '#lib/components/ui/spinner/index.js';
	import { t } from '#lib/i18n/index.svelte.js';
	import { goto } from '$app/navigation';
	import { onMount } from 'svelte';
	import { checkSetup, getMe } from '#lib/clients/auth-client.js';

	onMount(async () => {
		try {
			await getMe();
			goto('/home');
			return;
		} catch {
			// no valid session, fall through to setup/login check
		}

		try {
			const setup = await checkSetup();
			if (setup.setup_required) {
				goto('/register');
			} else {
				goto('/login');
			}
		} catch {
			goto('/login');
		}
	});
</script>

<main class="public-grid relative grid min-h-svh place-items-center bg-background">
	<Spinner class="size-6 text-primary" aria-label={t('common.common.loading')} />
</main>
