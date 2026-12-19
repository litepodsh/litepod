// The teapot of the 418 page, drawn on the cell board of `routes/+error.svelte`.
// `#` body, `o` highlight, `=` lid, `-` the gap under the lid.
const POT = [
	'.................##...............',
	'................####..............',
	'.................==...............',
	'.............==========...........',
	'...........==============.........',
	'..........----------------........',
	'###......##################.###...',
	'####....####ooo#################..',
	'.####..####oo################..##.',
	'..########oo##################..##',
	'...#######oo##################..##',
	'....######o###################..##',
	'.....#########################.##.',
	'......##########################..',
	'........#####################.#...',
	'.........##################.......',
	'...........##############.........',
	'..........################........',
];
const WIDTH = POT[0].length;
const LID_ROWS = 5;
// Room above the pot for the steam.
const STEAM = 8;

export const TEAPOT_ROWS = STEAM + POT.length + 2;

export type Paint = (
	x: number,
	y: number,
	color: 'ink' | 'accent' | 'shine',
	alpha: number,
) => void;

/** Fills up from the base, then steams; every few seconds the lid rattles. */
export function teapot(cols: number) {
	const x0 = Math.floor((cols - WIDTH) / 2);
	const y0 = STEAM;
	const cells = POT.flatMap((row, y) =>
		[...row].flatMap((kind, x) => (kind === '.' ? [] : [{ x, y, kind }])),
	);

	// One puff leaves every `every` ms, drifts up and fades. Position depends only
	// on time, so there is nothing to keep between frames.
	function steam(t: number, paint: Paint, x: number, y: number, every: number, life: number) {
		for (let n = Math.floor(t / every); n >= 0 && t - n * every < life; n--) {
			const age = (t - n * every) / life;
			const drift = Math.sin(age * 5 + n * 0.9) * (0.6 + age * 1.8);
			paint(Math.round(x + drift), Math.round(y - age * STEAM), 'ink', 0.3 * (1 - age) ** 1.2);
		}
	}

	return (t: number, paint: Paint) => {
		const beat = t % 5200;
		const lift = beat > 4400 && Math.floor(beat / 130) % 2 ? 1 : 0;
		for (const { x, y, kind } of cells) {
			const filled = Math.min(1, Math.max(0, (t - (POT.length - y) * 45 - x * 6) / 420));
			// A slow sheen crosses the glaze.
			const sheen = 0.5 + 0.5 * Math.sin((x + y) * 0.22 - t / 900);
			const base = kind === '-' ? 0.35 : kind === '=' ? 0.72 : 0.82;
			const cy = y0 + y - (y < LID_ROWS ? lift : 0);
			paint(x0 + x, cy, 'accent', filled * (base + 0.18 * sheen));
			if (kind === 'o') paint(x0 + x, cy, 'shine', filled * (0.25 + 0.2 * sheen));
		}
		const since = t - 1200;
		if (since < 0) return;
		steam(since, paint, x0 + 1, y0 + 5, 210, 2600);
		steam(since, paint, x0 + 2, y0 + 5, 340, 3400);
		if (lift) {
			paint(x0 + 10, y0 + 4, 'ink', 0.35);
			paint(x0 + 25, y0 + 4, 'ink', 0.35);
		}
	};
}
