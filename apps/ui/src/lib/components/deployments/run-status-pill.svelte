<script lang="ts">
	import BanIcon from '@lucide/svelte/icons/ban';
	import ClockIcon from '@lucide/svelte/icons/clock';
	import CircleCheckIcon from '@lucide/svelte/icons/circle-check';
	import CircleXIcon from '@lucide/svelte/icons/circle-x';
	import LoaderCircleIcon from '@lucide/svelte/icons/loader-circle';
	import { toneClass, type StatusTone } from '#lib/utils/status-tone.js';
	import { t } from '#lib/i18n/index.svelte.js';

	let { status }: { status: string } = $props();

	const tone = $derived<StatusTone>(
		status === 'succeeded'
			? 'ok'
			: status === 'failed'
				? 'danger'
				: status === 'building' || status === 'deploying'
					? 'warn'
					: status === 'queued' || status === 'cancel_requested'
						? 'info'
						: 'neutral',
	);
	const label = $derived.by(() => {
		const key = `projects.deployment_log_viewer.status_${status}`;
		const value = t(key);
		return value === key ? status.replace('_', ' ') : value;
	});
	const StatusIcon = $derived(
		status === 'failed'
			? CircleXIcon
			: status === 'succeeded'
				? CircleCheckIcon
				: status === 'canceled'
					? BanIcon
					: status === 'queued'
						? ClockIcon
						: LoaderCircleIcon,
	);
</script>

<span
	class="inline-flex h-[22px] shrink-0 items-center gap-1.5 rounded-full corner-soft px-2 text-xs font-medium whitespace-nowrap {toneClass(
		tone,
	)}">
	<StatusIcon
		aria-hidden="true"
		class="size-3.5 {StatusIcon === LoaderCircleIcon ? 'motion-safe:animate-spin' : ''}" />
	{label}
</span>
