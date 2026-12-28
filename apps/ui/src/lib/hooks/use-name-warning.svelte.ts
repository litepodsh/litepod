// Delay only the message. Saving must stay blocked while the user types.
export function useNameWarning(conflict: () => string) {
	let visible = $state(false);
	$effect(() => {
		const value = conflict();
		visible = false;
		if (!value) return;
		const timer = setTimeout(() => (visible = true), 300);
		return () => clearTimeout(timer);
	});
	return () => visible;
}
