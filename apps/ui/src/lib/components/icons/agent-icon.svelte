<script lang="ts">
	import type { Component } from 'svelte';
	import Bot from '@lucide/svelte/icons/bot';
	import ClaudeIcon from './claude-icon.svelte';
	import CodexIcon from './codex-icon.svelte';
	import CopilotIcon from './copilot-icon.svelte';
	import CursorIcon from './cursor-icon.svelte';
	import GeminiCliIcon from './gemini-cli-icon.svelte';
	import HermesIcon from './hermes-icon.svelte';
	import OpenaiIcon from './openai-icon.svelte';
	import OpenclawIcon from './openclaw-icon.svelte';
	import OpencodeIcon from './opencode-icon.svelte';
	import WindsurfIcon from './windsurf-icon.svelte';

	let { agent, class: className = 'size-4' }: { agent: string | null; class?: string } = $props();

	// The names `agent_for` gives them in the API (`mcp/agent.rs`).
	const ICONS: Record<string, Component<{ class?: string }>> = {
		claude: ClaudeIcon,
		chatgpt: OpenaiIcon,
		codex: CodexIcon,
		cursor: CursorIcon,
		copilot: CopilotIcon,
		gemini: GeminiCliIcon,
		opencode: OpencodeIcon,
		windsurf: WindsurfIcon,
		hermes: HermesIcon,
		openclaw: OpenclawIcon,
	};

	const Icon = $derived(agent ? ICONS[agent] : undefined);
</script>

{#if Icon}
	<Icon class={className} />
{:else}
	<Bot class="{className} text-muted-foreground" />
{/if}
