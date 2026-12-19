import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, expect, it, vi } from 'vitest';
import { getSystemVersion } from '#lib/clients/system-client.js';
import {
	getS3Config,
	setBackupBeforeUpdate,
	type S3ConfigDto,
} from '#lib/clients/backup-client.js';
import { systemVersion } from '#lib/utils/system-version-fixture.js';
import SystemInfoPanel from './system-info-panel.svelte';

vi.mock('#lib/clients/system-client.js', () => ({
	getSystemVersion: vi.fn(),
}));

vi.mock('#lib/clients/backup-client.js', () => ({
	getS3Config: vi.fn().mockResolvedValue(null),
	setBackupBeforeUpdate: vi.fn(),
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

it('turns the backup before an update off, and back on when saving fails', async () => {
	// jsdom has no matchMedia; reduced motion also skips the switch animation.
	vi.stubGlobal('matchMedia', () => ({ matches: true }));
	vi.mocked(getSystemVersion).mockResolvedValue(systemVersion());
	vi.mocked(getS3Config).mockResolvedValue({ backup_before_update: true } as S3ConfigDto);
	vi.mocked(setBackupBeforeUpdate).mockRejectedValueOnce(new Error('offline'));
	render(SystemInfoPanel);
	const toggle = await screen.findByRole('switch', { name: 'Back up before updating' });
	await waitFor(() => expect(toggle.getAttribute('aria-checked')).toBe('true'));

	await fireEvent.click(toggle);
	expect(setBackupBeforeUpdate).toHaveBeenCalledWith(false);
	await waitFor(() => expect(toggle.getAttribute('aria-checked')).toBe('true'));

	await waitFor(() => expect(toggle.hasAttribute('disabled')).toBe(false));
	await fireEvent.click(toggle);
	await waitFor(() => expect(toggle.getAttribute('aria-checked')).toBe('false'));
});

it('disables the backup switch without S3 storage', async () => {
	vi.mocked(getSystemVersion).mockResolvedValue(systemVersion());
	vi.mocked(getS3Config).mockResolvedValue(null);
	render(SystemInfoPanel);
	await screen.findByText(/Set up S3 storage in Backups/);
	expect(screen.getByRole('switch').hasAttribute('disabled')).toBe(true);
});
