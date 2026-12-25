<svelte:options namespace="svg" />

<script lang="ts">
	let { id, area = false }: { id: string; area?: boolean } = $props();

	// Cancel the viewBox scale so each dot stays one CSS pixel on both axes.
	function fit(pattern: SVGPatternElement) {
		const svg = pattern.ownerSVGElement;
		if (!svg || typeof ResizeObserver === 'undefined') return;
		const observer = new ResizeObserver(() => {
			const matrix = svg.getCTM();
			if (!matrix?.a || !matrix.d) return;
			pattern.setAttribute('patternTransform', `scale(${1 / matrix.a} ${1 / matrix.d})`);
		});
		observer.observe(svg);
		return { destroy: () => observer.disconnect() };
	}
</script>

<pattern {id} use:fit patternUnits="userSpaceOnUse" width="4" height="4" fill="currentColor">
	{#if !area}
		<rect width="4" height="4" opacity=".24" />
		<path d="M2 0h1v1H2zM0 2h1v1H0z" />
	{/if}
	<path d="M0 0h1v1H0zM2 2h1v1H2z" />
</pattern>
