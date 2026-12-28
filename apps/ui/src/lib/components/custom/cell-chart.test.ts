import { render } from '@testing-library/svelte';
import { afterEach, expect, it, vi } from 'vitest';
import CellChart from './cell-chart.svelte';

afterEach(() => vi.unstubAllGlobals());

it('keeps the dither pixels one CSS pixel wide and the top cell solid on resize', () => {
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
	const patterns = [...svg.querySelectorAll('pattern')];
	const cells = svg.querySelectorAll('g:first-of-type .cell');
	expect(patterns.some((p) => cells[0].getAttribute('fill') === `url(#${p.id})`)).toBe(true);
	expect(cells[1].getAttribute('fill')).toBe('currentColor');
	Object.assign(svg, { getCTM: () => ({ a: 2, d: 0.5 }) });
	resize!();
	for (const pattern of patterns) {
		expect(pattern.getAttribute('patternTransform')).toBe('scale(0.5 2)');
	}
});

it('increases pixel coverage toward each solid peak, including the last column', () => {
	const { container } = render(CellChart, {
		values: [1, 5, 10],
		cols: 3,
		rows: 10,
		max: 10,
		ariaLabel: 'disk',
	});
	for (const column of container.querySelectorAll('g')) {
		const cells = [...column.querySelectorAll('.cell.on')];
		expect(cells.pop()!.getAttribute('fill')).toBe('currentColor');
		let previous = 0;
		for (const cell of cells) {
			const id = cell.getAttribute('fill')!.slice(5, -1);
			const path = container.querySelector(`pattern[id="${id}"] path`)!;
			const pixels = path.getAttribute('d')!.match(/M/g)!.length;
			expect(pixels).toBeGreaterThan(previous);
			expect(pixels).toBeLessThan(16);
			previous = pixels;
		}
	}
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
