<script lang="ts">
	import { resolveOrganizationIcon, isOrganizationIconUrl } from '#lib/utils/organization-icons.js';
	import { contrastColor } from '#lib/utils/color.js';

	let {
		icon,
		bg = '',
		class: className = 'size-4',
	}: { icon: string; bg?: string; class?: string } = $props();

	const isUrl = $derived(isOrganizationIconUrl(icon || ''));
	const Comp = $derived(resolveOrganizationIcon(icon || ''));
	const fg = $derived(bg ? contrastColor(bg) : '');
</script>

<!-- Image icons bring their own background: painting `bg` behind them only
     shows as a colored ring where the image doesn't reach the tile's edge.
     The color applies to glyph icons. -->
{#if isUrl}
	<img src={icon} alt="" class="{className} object-contain" />
{:else if bg}
	<div
		class="flex size-full items-center justify-center"
		style="background-color: {bg}; color: {fg}">
		<Comp class={className} />
	</div>
{:else}
	<Comp class={className} />
{/if}
