use std::time::Duration;

use reqwest::{Client, StatusCode, Url};
use serde::{Deserialize, Serialize};

use super::{ProviderError, SecretSession};
use crate::utils::security::{decrypt_data, get_encryption_key};

#[derive(Deserialize, Serialize)]
pub(crate) struct Config {
    pub base_url: String,
    pub client_id: String,
    pub encrypted_client_secret: String,
    pub project_id: String,
    pub environment_slug: String,
    pub base_path: Option<String>,
}

pub(super) struct Session {
    client: Client,
    base_url: Url,
    token: String,
    project_id: String,
    environment_slug: String,
    base_path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LoginResponse {
    access_token: String,
}

#[derive(Deserialize)]
struct SecretResponse {
    secret: Secret,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Secret {
    secret_value: String,
}

impl Config {
    pub(super) async fn connect(&self) -> Result<Session, ProviderError> {
        let base_url =
            Url::parse(&self.base_url).map_err(|_| ProviderError::InvalidConfiguration)?;
        if base_url.scheme() != "https"
            || !base_url.username().is_empty()
            || base_url.password().is_some()
            || base_url.path() != "/"
            || base_url.query().is_some()
            || base_url.fragment().is_some()
        {
            return Err(ProviderError::InvalidConfiguration);
        }
        let origin = base_url.origin().ascii_serialization();
        let cloud = matches!(
            origin.as_str(),
            "https://app.infisical.com" | "https://us.infisical.com" | "https://eu.infisical.com"
        );
        let allowlist = std::env::var("LITEPOD_INFISICAL_ALLOWED_ORIGINS").unwrap_or_default();
        if !cloud && !allowlist.split(',').any(|allowed| allowed.trim() == origin) {
            return Err(ProviderError::InvalidConfiguration);
        }
        let base_path = self.base_path.as_deref().unwrap_or("/");
        if !base_path.starts_with('/')
            || (base_path != "/" && !base_path[1..].split('/').all(valid_segment))
        {
            return Err(ProviderError::InvalidConfiguration);
        }

        let secret = decrypt_data(&self.encrypted_client_secret, &get_encryption_key())
            .map_err(|_| ProviderError::InvalidConfiguration)?;
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(10))
            .build()
            .map_err(|_| ProviderError::Unavailable)?;
        let login_url = base_url
            .join("/api/v1/auth/universal-auth/login")
            .map_err(|_| ProviderError::InvalidConfiguration)?;
        let response = client
            .post(login_url)
            .json(&serde_json::json!({ "clientId": self.client_id, "clientSecret": secret }))
            .send()
            .await
            .map_err(|_| ProviderError::Unavailable)?;
        if response.status().is_client_error() {
            return Err(ProviderError::Authentication);
        }
        let login: LoginResponse = decode(response).await?;
        Ok(Session {
            client,
            base_url,
            token: login.access_token,
            project_id: self.project_id.clone(),
            environment_slug: self.environment_slug.clone(),
            base_path: base_path.to_owned(),
        })
    }
}

#[async_trait::async_trait]
impl SecretSession for Session {
    async fn read(&self, selector: &str) -> Result<String, ProviderError> {
        if !selector.split('/').all(valid_segment) {
            return Err(ProviderError::InvalidSelector);
        }
        let (folder, name) = selector.rsplit_once('/').unwrap_or(("", selector));
        let path = if folder.is_empty() {
            self.base_path.clone()
        } else {
            format!("{}/{folder}", self.base_path.trim_end_matches('/'))
        };
        let mut url = self.base_url.clone();
        url.path_segments_mut()
            .map_err(|_| ProviderError::InvalidConfiguration)?
            .clear()
            .extend(["api", "v4", "secrets", name]);
        let response = self
            .client
            .get(url)
            .bearer_auth(&self.token)
            .query(&[
                ("projectId", self.project_id.as_str()),
                ("environment", self.environment_slug.as_str()),
                ("secretPath", path.as_str()),
            ])
            .send()
            .await
            .map_err(|_| ProviderError::Unavailable)?;
        match response.status() {
            StatusCode::NOT_FOUND => Err(ProviderError::MissingSecret),
            StatusCode::FORBIDDEN => Err(ProviderError::AccessDenied),
            StatusCode::UNAUTHORIZED => Err(ProviderError::Authentication),
            _ => Ok(decode::<SecretResponse>(response)
                .await?
                .secret
                .secret_value),
        }
    }
}

async fn decode<T: serde::de::DeserializeOwned>(
    response: reqwest::Response,
) -> Result<T, ProviderError> {
    if !response.status().is_success() {
        return Err(ProviderError::Unavailable);
    }
    response
        .json()
        .await
        .map_err(|_| ProviderError::Unavailable)
}

fn valid_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment != "."
        && segment != ".."
        && !segment
            .chars()
            .any(|character| character.is_control() || matches!(character, '\\' | '%'))
}
