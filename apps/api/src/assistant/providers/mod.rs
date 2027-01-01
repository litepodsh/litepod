//! Per-provider rig client construction.

pub mod anthropic;
pub mod openai;
pub mod opencode;
pub mod session_transport;

use crate::{
    assistant::{
        config::{AssistantConfig, EndpointFamily},
        endpoint,
    },
    dtos::response::AppError,
};

/// Rig's concrete erasure boundary for heterogeneous completion models.
pub type CompletionModelBox = rig::DynModel<rig::operation::Completion>;

/// The HTTP client every provider hands rig. Redirects are off: `build` vets the
/// connection's own host, and a public host answering 302 to an internal address
/// (`http://169.254.169.254/`, the Caddy admin API) would otherwise be followed
/// without that check.
fn http_client_with_session(session: Option<&str>) -> Result<reqwest013::Client, AppError> {
    let mut headers = reqwest013::header::HeaderMap::new();
    if let Some(session) = session {
        headers.insert(
            "x-opencode-session",
            session
                .parse()
                .map_err(|_| AppError::ValidationError("invalid conversation ID".into()))?,
        );
    }
    reqwest013::Client::builder()
        .default_headers(headers)
        .redirect(reqwest013::redirect::Policy::none())
        // Idle limits, not a total one: a streamed answer can run for minutes.
        .connect_timeout(std::time::Duration::from_secs(10))
        .read_timeout(std::time::Duration::from_secs(300))
        .build()
        .map_err(|error| AppError::InternalError(format!("could not build HTTP client: {error}")))
}

/// Construct the rig completion model for one connection.
///
/// Only OpenCode needs the conversation ID for its cache key.
pub async fn build(
    config: &AssistantConfig,
    session: &str,
    model: &str,
) -> Result<CompletionModelBox, AppError> {
    endpoint::allowed(&config.base_url, config.allow_local)
        .await
        .map_err(AppError::ValidationError)?;

    if config.opencode {
        return opencode::build(config, session, model);
    }
    let family = {
        match config.protocol {
            crate::assistant::config::Protocol::OpenAi => EndpointFamily::ChatCompletions,
            crate::assistant::config::Protocol::Anthropic => EndpointFamily::Messages,
        }
    };
    let transport = session_transport::SessionTransport(http_client_with_session(None)?);
    match family {
        EndpointFamily::ChatCompletions => Ok(openai::build(config, model, transport)),
        EndpointFamily::Messages => Ok(anthropic::build(config, model, transport)),
        EndpointFamily::Responses | EndpointFamily::Unsupported => {
            Err(AppError::ValidationError(format!(
                "`{model}` uses the unsupported {} endpoint",
                family.as_str()
            )))
        }
    }
}
