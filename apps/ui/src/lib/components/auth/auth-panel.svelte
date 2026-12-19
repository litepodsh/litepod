<script lang="ts">
	import type { Snippet } from 'svelte';
	import type { HTMLAttributes } from 'svelte/elements';
	import LitepodMark from '#lib/components/custom/litepod-mark.svelte';
	import { branding, brandName } from '#lib/ee/branding/branding.svelte.js';
	import { t } from '#lib/i18n/index.svelte.js';
	import { cn } from '#lib/utils.js';

	let {
		heading,
		centered = false,
		children,
		class: className,
		...restProps
	}: HTMLAttributes<HTMLDivElement> & {
		heading: string;
		centered?: boolean;
		children: Snippet;
	} = $props();
</script>

<div
	role="main"
	class={cn(
		'grid min-h-svh bg-background',
		!centered && 'grid-rows-[auto_1fr] lg:grid-cols-2 lg:grid-rows-1',
		className,
	)}
	{...restProps}>
	<div
		class="public-grid @container/auth relative flex min-w-0 flex-col items-center px-4 py-6 text-center sm:px-6 sm:py-10">
		<section
			class="relative my-auto flex w-full max-w-md flex-col items-center wrap-anywhere"
			aria-labelledby="auth-title">
			{#if branding.logo_url}
				<img src={branding.logo_url} alt={brandName()} class="size-10 object-contain" />
			{:else}
				<LitepodMark class="size-10" />
			{/if}
			<h1
				id="auth-title"
				class="mt-4 text-[clamp(1.75rem,9.25cqw,2.5rem)] leading-[1.05] font-semibold tracking-[-0.04em] text-balance @xl/auth:mt-5">
				{heading}
			</h1>
			{@render children()}
		</section>
	</div>

	{#if !centered}
		<aside
			class={cn(
				'relative row-start-1 flex items-center justify-center overflow-hidden p-4 text-center lg:col-start-2 lg:items-end lg:justify-start lg:p-8 lg:text-left',
				branding.logo_url ? 'bg-muted' : 'bg-primary text-primary-foreground',
			)}>
			{#if branding.logo_url}
				<img
					src={branding.logo_url}
					alt=""
					class="absolute top-1/2 left-1/2 hidden size-48 -translate-1/2 object-contain lg:block" />
			{:else}
				<span
					aria-hidden="true"
					class="absolute top-1/2 -right-24 hidden h-75 w-110 -translate-y-[58%] -rotate-24 rounded-full corner-soft bg-current lg:block"
				></span>
			{/if}
			<p
				class="relative text-base leading-tight font-semibold tracking-tight text-balance wrap-anywhere lg:max-w-[15ch] lg:text-4xl">
				{branding.name ?? t('auth.login.tagline')}
			</p>
		</aside>
	{/if}
</div>
