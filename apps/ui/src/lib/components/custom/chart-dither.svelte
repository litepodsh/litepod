<svelte:options namespace="svg" />

<script module lang="ts">
	// Each threshold in the 4×4 Bayer matrix adds a pixel without moving the others.
	const bayer = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
	const tiles = Array.from({ length: 11 }, (_, level) =>
		bayer
			.map((rank, i) => (rank < level + 3 ? `M${i % 4} ${Math.floor(i / 4)}h1v1h-1z` : ''))
			.join(''),
	);
	const masks = tiles.map((d) => {
		const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><path d="${d}"/></svg>`;
		return `url("data:image/svg+xml,${encodeURIComponent(svg)}")`;
	});

	function level(row: number, height: number) {
		const coverage = height === 2 ? 0.5 : row / (height - 2);
		return Math.round(coverage * (tiles.length - 1));
	}

	export function cellFill(id: string, row: number, height: number) {
		return row >= height - 1 ? 'currentColor' : `url(#${id}-${level(row, height)})`;
	}

	export function cellMask(row: number, height: number) {
		return row >= height - 1 ? undefined : masks[level(row, height)];
	}
</script>

<script lang="ts">
	let {
		id,
		area = false,
		color = 'currentColor',
	}: { id: string; area?: boolean; color?: string } = $props();

	// Cancel the viewBox scale so each dot stays one CSS pixel on both axes.
	function fit(defs: SVGDefsElement) {
		const svg = defs.ownerSVGElement;
		if (!svg || typeof ResizeObserver === 'undefined') return;
		const observer = new ResizeObserver(() => {
			const matrix = svg.getCTM();
			if (!matrix?.a || !matrix.d) return;
			const scale = `scale(${1 / matrix.a} ${1 / matrix.d})`;
			for (const pattern of defs.querySelectorAll('pattern')) {
				pattern.setAttribute('patternTransform', scale);
			}
		});
		observer.observe(svg);
		return { destroy: () => observer.disconnect() };
	}
</script>

<defs use:fit>
	{#each area ? ['M0 0h1v1H0zM2 2h1v1H2z'] : tiles as d, i (i)}
		<pattern id={area ? id : `${id}-${i}`} patternUnits="userSpaceOnUse" width="4" height="4">
			{#if !area}<rect width="4" height="4" fill={color} opacity=".09" />{/if}
			<path {d} fill={color} shape-rendering="crispEdges" />
		</pattern>
	{/each}
</defs>
