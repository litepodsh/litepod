//! Which known agent is behind an MCP client, for the icon the UI shows.

/// Each agent and the words that give it away, first match wins. A new one also
/// needs its icon in the UI (`agent-icon.svelte`) and its name in the audit
/// log's filter (`audit-logs-panel.svelte`).
const KNOWN: &[(&str, &[&str])] = &[
    ("claude", &["claude", "anthropic"]),
    ("codex", &["codex"]),
    ("chatgpt", &["chatgpt", "openai"]),
    ("cursor", &["cursor"]),
    ("copilot", &["copilot", "visual studio code", "vscode"]),
    ("gemini", &["gemini"]),
    ("opencode", &["opencode"]),
    ("windsurf", &["windsurf"]),
    ("hermes", &["hermes"]),
    ("openclaw", &["openclaw"]),
];

const OTHER: &str = "other";

/// Which agent a client is, for its icon. The redirect hosts go first: they are
/// where the code lands, while the client name is self-declared at registration.
pub fn agent_for(client_name: &str, redirect_uris: &[String]) -> &'static str {
    [redirect_uris.join(" "), client_name.to_owned()]
        .iter()
        .find_map(|text| {
            let text = text.to_lowercase();
            KNOWN
                .iter()
                .find(|(_, words)| words.iter().any(|word| text.contains(word)))
        })
        .map_or(OTHER, |(agent, _)| agent)
}

/// `agent_for` turned around, for a query over client names: a name is this
/// agent's when it has one of the first words (any name, if there are none) and
/// none of the second. `None` for an agent nobody knows.
pub fn name_words(agent: &str) -> Option<(Vec<&'static str>, Vec<&'static str>)> {
    let words_of = |agents: &[(&str, &'static [&'static str])]| {
        agents
            .iter()
            .flat_map(|(_, words)| words.iter().copied())
            .collect()
    };
    if agent == OTHER {
        return Some((Vec::new(), words_of(KNOWN)));
    }
    let at = KNOWN.iter().position(|(known, _)| *known == agent)?;
    Some((KNOWN[at].1.to_vec(), words_of(&KNOWN[..at])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_detection_covers_the_known_hosts() {
        assert_eq!(agent_for("Claude Code", &[]), "claude");
        assert_eq!(
            agent_for(
                "whatever",
                &["https://claude.ai/api/mcp/auth_callback".into()]
            ),
            "claude"
        );
        assert_eq!(agent_for("ChatGPT", &[]), "chatgpt");
        assert_eq!(agent_for("Codex", &[]), "codex");
        assert_eq!(
            agent_for(
                "whatever",
                &["https://chatgpt.com/connector/oauth/a".into()]
            ),
            "chatgpt"
        );
        // A name cannot borrow another agent's icon over a known callback.
        assert_eq!(
            agent_for("Claude", &["https://chatgpt.com/connector/oauth/a".into()]),
            "chatgpt"
        );
        assert_eq!(agent_for("Hermes", &[]), "hermes");
        assert_eq!(agent_for("OpenClaw MCP", &[]), "openclaw");
        assert_eq!(agent_for("Visual Studio Code", &[]), "copilot");
        assert_eq!(agent_for("Gemini CLI MCP Client", &[]), "gemini");
        assert_eq!(agent_for("OpenCode", &[]), "opencode");
        assert_eq!(agent_for("Windsurf", &[]), "windsurf");
        assert_eq!(
            agent_for("", &["cursor://anysphere.cursor-mcp/oauth/callback".into()]),
            "cursor"
        );
        assert_eq!(
            agent_for("Some Tool", &["http://127.0.0.1:1234/cb".into()]),
            "other"
        );
    }
}
