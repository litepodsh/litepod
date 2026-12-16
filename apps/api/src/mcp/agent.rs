//! Which known agent is behind an MCP client, for the icon the UI shows.

/// Which agent a client is, for its icon. The redirect hosts go first: they are
/// where the code lands, while the client name is self-declared at registration.
pub fn agent_for(client_name: &str, redirect_uris: &[String]) -> &'static str {
    const KNOWN: &[(&str, &[&str])] = &[
        ("claude", &["claude", "anthropic"]),
        ("codex", &["codex"]),
        ("chatgpt", &["chatgpt", "openai"]),
        ("hermes", &["hermes"]),
        ("openclaw", &["openclaw"]),
    ];
    [redirect_uris.join(" "), client_name.to_owned()]
        .iter()
        .find_map(|text| {
            let text = text.to_lowercase();
            KNOWN
                .iter()
                .find(|(_, words)| words.iter().any(|word| text.contains(word)))
        })
        .map_or("other", |(agent, _)| agent)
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
        assert_eq!(
            agent_for("Some Tool", &["http://127.0.0.1:1234/cb".into()]),
            "other"
        );
    }
}
