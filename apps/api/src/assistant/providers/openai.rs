//! OpenAI Chat Completions compatible rig model construction.

use super::{CompletionModelBox, session_transport::SessionTransport};
use crate::assistant::config::AssistantConfig;
use rig::providers::openai::OpenAIConfig;

pub(super) fn build(
    config: &AssistantConfig,
    model: &str,
    transport: SessionTransport,
) -> CompletionModelBox {
    OpenAIConfig::new(config.api_key.clone().unwrap_or_default())
        .with_base_url(&config.base_url)
        .connect(transport)
        .chat(model)
        .erase()
}
