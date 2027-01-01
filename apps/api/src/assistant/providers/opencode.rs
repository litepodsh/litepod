//! OpenCode's two endpoint dialects with its conversation cache header.

use crate::{
    assistant::{
        config::{AssistantConfig, EndpointFamily, endpoint_family_for},
        providers::{CompletionModelBox, session_transport::SessionTransport},
    },
    dtos::response::AppError,
};

pub fn build(
    config: &AssistantConfig,
    session: &str,
    model: &str,
) -> Result<CompletionModelBox, AppError> {
    let transport = SessionTransport(super::http_client_with_session(Some(session))?);
    match endpoint_family_for(true, model) {
        EndpointFamily::ChatCompletions => Ok(super::openai::build(config, model, transport)),
        EndpointFamily::Messages => Ok(super::anthropic::build(config, model, transport)),
        EndpointFamily::Responses | EndpointFamily::Unsupported => Err(AppError::ValidationError(
            format!("`{model}` uses an endpoint unsupported by this build"),
        )),
    }
}
