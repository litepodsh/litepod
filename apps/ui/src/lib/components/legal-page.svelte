<script lang="ts">
	import { onMount, type Snippet } from 'svelte';
	import { page } from '$app/state';
	import { getRegistrationStatus } from '#lib/clients/auth-client.js';
	import LitepodMark from '#lib/components/custom/litepod-mark.svelte';
	import { branding, brandName } from '#lib/ee/branding/branding.svelte.js';
	import { i18n, t } from '#lib/i18n/index.svelte.js';

	let {
		heading,
		updated,
		selfHosted,
		children,
	}: {
		heading: string;
		updated: string;
		selfHosted: string;
		children: Snippet;
	} = $props();

	const links = $derived([
		{ href: '/terms', label: t('legal.common.terms_of_service') },
		{ href: '/privacy', label: t('legal.common.privacy_policy') },
		{ href: '/acceptable-use', label: t('legal.common.acceptable_use_policy') },
		{ href: '/refund', label: t('legal.common.refund_policy') },
	]);
	const date = $derived(
		new Date(updated).toLocaleDateString(i18n.locale, { dateStyle: 'long', timeZone: 'UTC' }),
	);
	let isCloud = $state(true);

	onMount(async () => {
		try {
			isCloud = (await getRegistrationStatus()).is_cloud;
		} catch {
			// Keep the cloud document as the safe default.
		}
	});
</script>

<div class="public-grid relative min-h-svh bg-background">
	<div class="relative mx-auto max-w-5xl px-5 sm:px-8">
		<header class="flex items-center justify-between gap-2 border-b py-4 sm:py-6">
			<div
				class="flex min-w-0 items-center gap-1.5 text-lg font-semibold tracking-tight sm:gap-2 sm:text-xl">
				{#if branding.logo_url}
					<img src={branding.logo_url} alt="" class="size-8 shrink-0 sm:size-9 object-contain" />
				{:else}
					<LitepodMark class="size-8 shrink-0 sm:size-9" />
				{/if}
				<span class="truncate">{brandName()}</span>
			</div>
			<a
				href="/login"
				class="inline-flex min-h-11 shrink-0 items-center text-sm font-medium underline-offset-4 hover:underline">
				{t('legal.common.back_to_login')}
			</a>
		</header>
		<div class="grid items-start gap-8 py-6 md:grid-cols-[13rem_1fr] md:gap-12 md:py-16 lg:gap-20">
			<nav class="grid grid-cols-2 gap-1 md:sticky md:top-8 md:grid-cols-1">
				{#each links as link (link.href)}
					<a
						href={link.href}
						aria-current={page.url.pathname === link.href ? 'page' : undefined}
						class="flex min-h-11 items-center rounded-xl px-3 py-2 text-sm font-medium text-muted-foreground hover:bg-muted hover:text-foreground aria-[current=page]:bg-foreground aria-[current=page]:text-background">
						{link.label}
					</a>
				{/each}
			</nav>
			<main class="min-w-0 wrap-anywhere">
				<h1
					class="text-[clamp(2rem,5vw,3.25rem)] leading-[1.05] font-semibold tracking-[-0.04em] text-balance">
					{heading}
				</h1>
				<p class="mt-4 text-sm text-pretty text-muted-foreground">
					{t('legal.common.last_updated', { date })}
				</p>
				<article
					class="mt-10 space-y-10 pb-12 text-base leading-7 text-foreground/85 [&_h2]:mb-3 [&_h2]:text-xl [&_h2]:font-semibold [&_h2]:tracking-tight [&_h2]:text-foreground [&_a]:underline-offset-4 [&_a:hover]:text-foreground">
					{#if isCloud}
						{@render children()}
					{:else}
						<section>
							<h2>{t('legal.self_hosted.title')}</h2>
							<p>{selfHosted}</p>
						</section>
					{/if}
				</article>
			</main>
		</div>
	</div>
</div>
