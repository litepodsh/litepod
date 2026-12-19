<script lang="ts">
	import { cn } from '#lib/utils.js';
	import { LITEPOD_PILL, LITEPOD_TILE } from './litepod-shape';

	// The favicon's geometry (squircle tile, pill at -24deg) in currentColor,
	// with the pill cut out and filled by a halftone that fades to the corner.
	let { class: className }: { class?: string } = $props();
	const uid = $props.id();
	const pill = { d: LITEPOD_PILL, transform: 'rotate(-24 60 60)' };
</script>

<svg
	class={cn('litepod-mark block size-6.5', className)}
	viewBox="0 0 120 120"
	role="img"
	aria-label="Litepod">
	<defs>
		<pattern
			id="{uid}-ht"
			width="7"
			height="7"
			patternUnits="userSpaceOnUse"
			patternTransform="rotate(-24 60 60)">
			<circle cx="3.5" cy="3.5" r="2.1" fill="currentColor" />
		</pattern>
		<linearGradient id="{uid}-fade" x1="0" y1="0" x2="1" y2="1">
			<stop offset="0" stop-color="#fff" />
			<stop offset=".85" stop-color="#fff" stop-opacity=".15" />
		</linearGradient>
		<mask id="{uid}-fade-mask">
			<rect width="120" height="120" fill="url(#{uid}-fade)" />
		</mask>
		<mask id="{uid}-cut" maskUnits="userSpaceOnUse" x="0" y="0" width="120" height="120">
			<path d={LITEPOD_TILE} fill="#fff" />
			<path {...pill} fill="#000" />
		</mask>
		<clipPath id="{uid}-pill"><path {...pill} /></clipPath>
	</defs>
	<path d={LITEPOD_TILE} fill="currentColor" mask="url(#{uid}-cut)" />
	<g class="halftone" clip-path="url(#{uid}-pill)" opacity=".75">
		<g mask="url(#{uid}-fade-mask)"><rect width="120" height="120" fill="url(#{uid}-ht)" /></g>
	</g>
</svg>

<style>
	/* Warm (the default palette) tints the mark with the oxide accent; cool stays ink. */
	:global(:root:not([data-palette='cool'])) .litepod-mark {
		color: var(--primary);
	}
	.halftone {
		transition: opacity 0.4s var(--lp-ease);
	}
	:global(a:hover) > .litepod-mark .halftone,
	.litepod-mark:hover .halftone {
		opacity: 1;
	}
</style>
