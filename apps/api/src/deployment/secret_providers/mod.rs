pub(crate) mod azure_key_vault;
pub(crate) mod infisical;

use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", content = "settings", rename_all = "snake_case")]
pub(crate) enum ProviderConfig {
    Infisical(infisical::Config),
    AzureKeyVault(azure_key_vault::Config),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProviderError {
    InvalidConfiguration,
    InvalidSelector,
    Authentication,
    AccessDenied,
    MissingSecret,
    Unavailable,
}

#[async_trait::async_trait]
pub(crate) trait SecretSession: Send + Sync {
    async fn read(&self, selector: &str) -> Result<String, ProviderError>;
}

impl ProviderConfig {
    pub(crate) async fn connect(&self) -> Result<Box<dyn SecretSession>, ProviderError> {
        match self {
            Self::Infisical(config) => Ok(Box::new(config.connect().await?)),
            Self::AzureKeyVault(config) => Ok(Box::new(config.connect().await?)),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SecretReference<'a> {
    pub alias: &'a str,
    pub selector: &'a str,
}

impl<'a> SecretReference<'a> {
    pub(crate) fn parse(value: &'a str) -> Result<Option<Self>, ProviderError> {
        let Some(reference) = value.strip_prefix("${{vault.") else {
            return Ok(None);
        };
        let (alias, selector) = reference
            .strip_suffix("}}")
            .and_then(|body| body.split_once('.'))
            .filter(|(alias, selector)| {
                valid_alias(alias) && !selector.is_empty() && !selector.contains(['{', '}'])
            })
            .ok_or(ProviderError::InvalidSelector)?;
        Ok(Some(Self { alias, selector }))
    }
}

pub(crate) fn valid_alias(alias: &str) -> bool {
    !alias.is_empty()
        && alias.len() <= 64
        && alias
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_short_and_overlapping_secret_values() {
        let secrets = vec!["prefix-pin".to_owned(), "pin".to_owned()];
        assert_eq!(
            redact("error: prefix-pin, pin", &secrets),
            "error: [redacted], [redacted]"
        );
    }

    #[test]
    fn parses_vault_references_without_interpreting_provider_selectors() {
        assert_eq!(SecretReference::parse("literal"), Ok(None));
        assert_eq!(
            SecretReference::parse("${{vault.production.payments/API_KEY}}"),
            Ok(Some(SecretReference {
                alias: "production",
                selector: "payments/API_KEY",
            }))
        );
        assert_eq!(
            SecretReference::parse("${{vault.production.}}"),
            Err(ProviderError::InvalidSelector)
        );
    }
}

use std::collections::HashMap;

use crate::git::repositories::db::get_conn;
use crate::state::state::SharedState;

pub(crate) fn has_references(environment: &[(String, String)]) -> bool {
    environment
        .iter()
        .any(|(_, value)| value.starts_with("${{vault."))
}

pub(crate) async fn resolve_runtime(
    state: &SharedState,
    app: &str,
    environment: &mut [(String, String)],
) -> Result<Vec<String>, String> {
    let mut sessions = HashMap::<String, Box<dyn SecretSession>>::new();
    let mut values = HashMap::<(String, String), String>::new();
    for (name, value) in environment {
        let Some(reference) = SecretReference::parse(value)
            .map_err(|_| format!("Invalid vault reference in runtime variable {name}"))?
        else {
            continue;
        };
        let alias = reference.alias;
        let failure =
            |error| format!("Vault provider '{alias}' for runtime variable {name}: {error:?}");
        if !sessions.contains_key(alias) {
            let pool = get_conn(state).await;
            let config: String = sqlx::query_scalar(
                "SELECT sp.config FROM applications a
                 JOIN environments e ON e.id = a.environment_id
                 JOIN projects p ON p.id = e.project_id
                 JOIN secret_providers sp ON sp.organization_id = p.organization_id
                 WHERE a.id = ? AND sp.alias = ? AND EXISTS (
                    SELECT 1 FROM secret_provider_grants g
                    WHERE g.provider_id = sp.id AND g.project_id = p.id
                    AND (g.environment_id IS NULL OR g.environment_id = e.id)
                 )",
            )
            .bind(app)
            .bind(alias)
            .fetch_optional(&pool)
            .await
            .map_err(|_| "Could not load the vault provider configuration".to_owned())?
            .ok_or_else(|| {
                format!("Vault provider '{alias}' is unavailable for runtime variable {name}")
            })?;
            let config: ProviderConfig = serde_json::from_str(&config)
                .map_err(|_| failure(ProviderError::InvalidConfiguration))?;
            sessions.insert(alias.to_owned(), config.connect().await.map_err(failure)?);
        }
        let key = (alias.to_owned(), reference.selector.to_owned());
        if !values.contains_key(&key) {
            let secret = sessions[alias]
                .read(reference.selector)
                .await
                .map_err(failure)?;
            values.insert(key.clone(), secret);
        }
        *value = values[&key].clone();
    }
    let mut secrets: Vec<_> = values
        .into_values()
        .filter(|value| !value.is_empty())
        .collect();
    secrets.sort_unstable_by_key(|value| std::cmp::Reverse(value.len()));
    Ok(secrets)
}

pub(crate) fn redact(text: &str, secrets: &[String]) -> String {
    secrets.iter().fold(text.to_owned(), |text, secret| {
        text.replace(secret, "[redacted]")
    })
}
