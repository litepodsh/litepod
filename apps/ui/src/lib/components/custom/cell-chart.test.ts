import { render } from '@testing-library/svelte';
import { afterEach, expect, it, vi } from 'vitest';
import CellChart from './cell-chart.svelte';

afterEach(() => vi.unstubAllGlobals());

it('keeps the dots one pixel wide and the top cell solid on resize', () => {
	let resize: () => void;
	vi.stubGlobal(
		'ResizeObserver',
		class {
			constructor(callback: () => void) {
				resize = callback;
			}
			observe() {}
			disconnect() {}
		},
	);
	const { container } = render(CellChart, {
		values: [2, 1],
		cols: 2,
		rows: 2,
		max: 2,
		ariaLabel: 'cpu',
	});
	const svg = container.querySelector('svg')!;
	const pattern = svg.querySelector('pattern')!;
	const cells = svg.querySelectorAll('g:first-of-type .cell');
	expect(cells[0].getAttribute('fill')).toBe(`url(#${pattern.id})`);
	expect(cells[1].getAttribute('fill')).toBe('currentColor');
	Object.assign(svg, { getCTM: () => ({ a: 2, d: 0.5 }) });
	resize!();
	expect(pattern.getAttribute('patternTransform')).toBe('scale(0.5 2)');
});

it('draws cols x rows cells and fills by value', () => {
	const { container } = render(CellChart, {
		values: [0, 5, 10],
		cols: 3,
		rows: 4,
		max: 10,
		ariaLabel: 'cpu',
	});
	expect(container.querySelectorAll('rect.cell')).toHaveLength(12);
	const filled = [...container.querySelectorAll('g')].map(
		(g) => g.querySelectorAll('rect.cell.on').length,
	);
	expect(filled).toEqual([0, 2, 4]);
});

it('resamples to the requested column count', () => {
	const { container } = render(CellChart, {
		values: [1, 2],
		cols: 6,
		rows: 2,
		ariaLabel: 'traffic',
	});
	expect(container.querySelectorAll('g')).toHaveLength(6);
});
