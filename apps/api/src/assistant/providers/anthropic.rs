//! Anthropic Messages compatible rig model construction.

use super::{CompletionModelBox, session_transport::SessionTransport};
use crate::assistant::config::AssistantConfig;
use rig::providers::anthropic::AnthropicConfig;

pub(super) fn build(
    config: &AssistantConfig,
    model: &str,
    transport: SessionTransport,
) -> CompletionModelBox {
    AnthropicConfig::new(config.api_key.clone().unwrap_or_default())
        .with_base_url(&config.base_url)
        .connect(transport)
        .completion(model)
        .erase()
}
