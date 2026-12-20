<script lang="ts">
	import { adoptTerminal, setTerminalActive } from '#lib/state/server-terminals.svelte.js';

	// Shows a shell from the global session store. The shell itself is never
	// remounted here, so moving between the page and the dock keeps it running.
	let { id, active, claim = false }: { id: string; active: boolean; claim?: boolean } = $props();

	$effect(() => setTerminalActive(id, active));
</script>

<div class="absolute inset-0" {@attach adoptTerminal(id, claim)}></div>
