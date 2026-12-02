use std::time::Duration;

use reqwest::{Client, StatusCode, Url};
use serde::{Deserialize, Serialize};

use super::{ProviderError, SecretSession};
use crate::utils::security::{decrypt_data, get_encryption_key};

const API_VERSION: &str = "7.4";

#[derive(Deserialize, Serialize)]
pub(crate) struct Config {
    pub vault_uri: String,
    pub tenant_id: String,
    pub client_id: String,
    pub encrypted_client_secret: String,
}

pub(crate) struct Session {
    client: Client,
    vault: Url,
    token: String,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
}

#[derive(Deserialize)]
struct SecretBundle {
    value: String,
}

impl Config {
    pub(crate) async fn connect(&self) -> Result<Session, ProviderError> {
        let vault = vault_url(&self.vault_uri).ok_or(ProviderError::InvalidConfiguration)?;
        if !valid_tenant(&self.tenant_id) || self.client_id.is_empty() {
            return Err(ProviderError::InvalidConfiguration);
        }
        let secret = decrypt_data(&self.encrypted_client_secret, &get_encryption_key())
            .map_err(|_| ProviderError::InvalidConfiguration)?;
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(10))
            .build()
            .map_err(|_| ProviderError::Unavailable)?;
        let mut token_url = Url::parse("https://login.microsoftonline.com/")
            .map_err(|_| ProviderError::InvalidConfiguration)?;
        token_url
            .path_segments_mut()
            .map_err(|_| ProviderError::InvalidConfiguration)?
            .clear()
            .extend([self.tenant_id.as_str(), "oauth2", "v2.0", "token"]);
        let response = client
            .post(token_url)
            .form(&[
                ("grant_type", "client_credentials"),
                ("client_id", self.client_id.as_str()),
                ("client_secret", secret.as_str()),
                ("scope", "https://vault.azure.net/.default"),
            ])
            .send()
            .await
            .map_err(|_| ProviderError::Unavailable)?;
        if response.status().is_client_error() {
            return Err(ProviderError::Authentication);
        }
        let token: TokenResponse = decode(response).await?;
        Ok(Session {
            client,
            vault,
            token: token.access_token,
        })
    }
}

impl Session {
    /// Lists one secret name to prove the identity can reach the vault without knowing a secret.
    pub(crate) async fn check(&self) -> Result<(), ProviderError> {
        let response = self
            .get(&["secrets"])?
            .query(&[("maxresults", "1")])
            .send()
            .await
            .map_err(|_| ProviderError::Unavailable)?;
        status(&response)?;
        decode::<serde_json::Value>(response).await.map(drop)
    }

    fn get(&self, path: &[&str]) -> Result<reqwest::RequestBuilder, ProviderError> {
        let mut url = self.vault.clone();
        url.path_segments_mut()
            .map_err(|_| ProviderError::InvalidConfiguration)?
            .clear()
            .extend(path);
        Ok(self
            .client
            .get(url)
            .bearer_auth(&self.token)
            .query(&[("api-version", API_VERSION)]))
    }
}

#[async_trait::async_trait]
impl SecretSession for Session {
    async fn read(&self, selector: &str) -> Result<String, ProviderError> {
        if !valid_secret_name(selector) {
            return Err(ProviderError::InvalidSelector);
        }
        let response = self
            .get(&["secrets", selector])?
            .send()
            .await
            .map_err(|_| ProviderError::Unavailable)?;
        status(&response)?;
        Ok(decode::<SecretBundle>(response).await?.value)
    }
}

fn status(response: &reqwest::Response) -> Result<(), ProviderError> {
    match response.status() {
        StatusCode::NOT_FOUND => Err(ProviderError::MissingSecret),
        StatusCode::FORBIDDEN => Err(ProviderError::AccessDenied),
        StatusCode::UNAUTHORIZED => Err(ProviderError::Authentication),
        _ => Ok(()),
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

// shortcut: Azure public cloud only (*.vault.azure.net, login.microsoftonline.com); add sovereign clouds when someone asks.
fn vault_url(uri: &str) -> Option<Url> {
    let url = Url::parse(uri).ok()?;
    let host = url.host_str()?;
    let name = host.strip_suffix(".vault.azure.net")?;
    let valid = url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none()
        && (3..=24).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
    valid.then_some(url)
}

fn valid_tenant(tenant: &str) -> bool {
    !tenant.is_empty()
        && tenant.len() <= 256
        && tenant
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.'))
}

fn valid_secret_name(name: &str) -> bool {
    (1..=127).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_public_vault_origins() {
        assert!(vault_url("https://contoso-prod.vault.azure.net/").is_some());
        assert!(vault_url("https://contoso-prod.vault.azure.net").is_some());
        assert!(vault_url("http://contoso-prod.vault.azure.net/").is_none());
        assert!(vault_url("https://contoso.vault.azure.net.evil.com/").is_none());
        assert!(vault_url("https://contoso.vault.azure.net:8443/").is_none());
        assert!(vault_url("https://contoso.vault.azure.net/secrets").is_none());
        assert!(vault_url("https://a.b.vault.azure.net/").is_none());
    }

    #[test]
    fn secret_names_follow_key_vault_rules() {
        assert!(valid_secret_name("db-password"));
        assert!(!valid_secret_name("DB_PASSWORD"));
        assert!(!valid_secret_name("db/password"));
        assert!(!valid_secret_name(""));
        assert!(!valid_tenant("../common"));
        assert!(valid_tenant("contoso.onmicrosoft.com"));
    }
}
