import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, expect, it, vi } from 'vitest';
import { getSystemVersion } from '#lib/clients/system-client.js';
import { systemVersion } from '#lib/utils/system-version-fixture.js';
import SystemInfoPanel from './system-info-panel.svelte';

vi.mock('#lib/clients/system-client.js', () => ({
	getSystemVersion: vi.fn(),
}));

afterEach(cleanup);

it.each([
	['stable', 'Try Next', '--next'],
	['next', 'Return to Stable', '--stable'],
] as const)('shows the opposite channel command on %s', async (channel, action, flag) => {
	vi.mocked(getSystemVersion).mockResolvedValue(systemVersion({ channel }));
	render(SystemInfoPanel);
	await fireEvent.click(await screen.findByText(action));
	const command = `curl -fsSL https://litepod.sh/install.sh | bash -s -- ${flag}`;
	expect(screen.getByRole('button', { name: `Copy ${command}` })).toBeTruthy();
});

it('hides Linux commands when the installer is unsupported', async () => {
	vi.mocked(getSystemVersion).mockResolvedValue({
		...systemVersion(),
		channel_switch_supported: false,
	});
	render(SystemInfoPanel);
	await screen.findByText('Core update');
	expect(screen.queryByText('Try Next')).toBeNull();
});
