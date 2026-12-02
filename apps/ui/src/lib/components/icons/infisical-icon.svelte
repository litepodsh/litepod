<script lang="ts">
	import infisicalLogo from './infisical.svg';

	let { class: className = 'size-3.5' }: { class?: string } = $props();
</script>

<img src={infisicalLogo} alt="" class={["object-contain", className]} />
