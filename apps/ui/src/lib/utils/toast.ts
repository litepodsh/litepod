import { toast as base } from 'svelte-sonner';
import type { ExternalToast } from 'svelte-sonner';
import { getErrorMessage } from './error-message.js';
import { copyText } from './clipboard.js';

function copyAction(message: string) {
	return {
		label: 'Copy',
		onClick: () => {
			void copyText(message);
		},
	};
}

/** Wrapped toast with copy button on every .error() call. */
export const toast = {
	...base,
	error: (message: string | Error, data?: ExternalToast) => {
		const msg = getErrorMessage(message);
		return base.error(msg, {
			...data,
			action: data?.action ?? copyAction(msg),
		});
	},
} as const;

export function toastError(err: unknown, fallback?: string, data?: ExternalToast) {
	toast.error(getErrorMessage(err, fallback), data);
}
