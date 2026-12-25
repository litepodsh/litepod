use std::collections::HashSet;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use rand::RngExt;
use uuid::Uuid;

use crate::dtos::response::AppError;

pub(super) fn required(
    value: Option<&str>,
    default: &str,
    label: &str,
) -> Result<String, AppError> {
    let value = value.unwrap_or(default).trim();
    if value.is_empty() {
        return Err(AppError::ValidationError(format!("{label} is required")));
    }
    Ok(value.to_string())
}

pub(super) fn validate_identifier(value: &str, label: &str) -> Result<(), AppError> {
    let valid = value.len() <= 63
        && value
            .chars()
            .enumerate()
            .all(|(index, character)| match character {
                'a'..='z' | 'A'..='Z' | '_' => true,
                '0'..='9' => index > 0,
                _ => false,
            });
    if !valid {
        return Err(AppError::ValidationError(format!(
            "{label} must start with a letter or underscore and contain only letters, digits, or underscores"
        )));
    }
    Ok(())
}

pub(super) fn resolve_image(value: Option<&str>, default: &str) -> Result<String, AppError> {
    let value = required(value, default, "Docker image")?;
    let valid = !value.is_empty()
        && !value.contains(char::is_whitespace)
        && value.chars().all(|character| {
            character.is_ascii_alphanumeric()
                || matches!(character, '.' | '_' | '-' | '/' | ':' | '@' | '+')
        });
    if !valid {
        return Err(AppError::ValidationError(
            "Docker image must be a complete image reference without whitespace".into(),
        ));
    }
    Ok(value)
}

pub(super) fn resolve_volume_name(
    input: Option<&str>,
    application_name: &str,
    fallback: &str,
) -> Result<String, AppError> {
    let name = input.map(str::trim).filter(|value| !value.is_empty());
    let value = match name {
        Some(name) => name.to_owned(),
        None => {
            let normalized = application_name
                .trim()
                .to_ascii_lowercase()
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect::<String>();
            let name = normalized.trim_matches('-');
            let name = if name.is_empty() { fallback } else { name };
            format!("{name}-data")
        }
    };
    let valid = !value.is_empty()
        && value.len() <= 100
        && value.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.')
        });
    if !valid {
        return Err(AppError::ValidationError(
            "Volume name must contain only letters, digits, hyphens, underscores, or periods"
                .into(),
        ));
    }
    Ok(value)
}

pub(super) fn resolve_instance_id(
    input: Option<String>,
    private_alias: &str,
) -> Result<String, AppError> {
    if private_alias.trim().is_empty() {
        return Err(AppError::ValidationError(
            "Private alias is required".into(),
        ));
    }
    let id = input.unwrap_or_else(|| Uuid::now_v7().to_string());
    Uuid::parse_str(&id)
        .map_err(|_| AppError::ValidationError("Template instance ID is invalid".into()))?;
    Ok(id)
}

pub(super) fn validate_public_endpoint(
    service: &str,
    host: &str,
    port: u16,
    reserved_ports: &HashSet<u16>,
    used_ports: &HashSet<u16>,
) -> Result<(), AppError> {
    if host.trim().is_empty() {
        return Err(AppError::ValidationError(format!(
            "Configure a public server host before publishing {service}"
        )));
    }
    if reserved_ports.contains(&port) || used_ports.contains(&port) {
        return Err(AppError::ValidationError(format!(
            "Host port {port} is already in use or reserved"
        )));
    }
    Ok(())
}

pub(super) fn generate_password() -> String {
    URL_SAFE_NO_PAD.encode(rand::rng().random::<[u8; 24]>())
}

pub(super) fn validate_password(value: &str, label: &str) -> Result<(), AppError> {
    if value.trim() != value || value.contains(['\n', '\r']) {
        return Err(AppError::ValidationError(format!(
            "{label} must not contain line breaks or surrounding whitespace"
        )));
    }
    Ok(())
}

pub(super) fn resolve_password(value: Option<&str>, label: &str) -> Result<String, AppError> {
    match value.filter(|value| !value.is_empty()) {
        Some(value) => {
            validate_password(value, label)?;
            Ok(value.to_owned())
        }
        None => Ok(generate_password()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_names_use_the_application_or_the_template_fallback() {
        assert_eq!(
            resolve_volume_name(Some("  "), " My App ", "mongodb").unwrap(),
            "my-app-data"
        );
        assert_eq!(
            resolve_volume_name(None, "---", "mongodb").unwrap(),
            "mongodb-data"
        );
        assert_eq!(
            resolve_volume_name(Some(" custom.name "), "app", "mongodb").unwrap(),
            "custom.name"
        );
        assert!(resolve_volume_name(Some("../bad"), "app", "mongodb").is_err());
        assert!(resolve_volume_name(None, &"a".repeat(96), "mongodb").is_err());
    }

    #[test]
    fn rejects_invalid_template_inputs_before_deployment() {
        assert!(resolve_instance_id(None, " ").is_err());
        assert!(resolve_instance_id(Some("bad".into()), "private").is_err());
        assert!(resolve_image(Some("image --flag"), "default").is_err());
        assert!(resolve_password(Some("a\nb"), "Password").is_err());
        assert!(resolve_password(Some(" secret"), "Password").is_err());
        assert_eq!(resolve_password(None, "Password").unwrap().len(), 32);
    }
}
