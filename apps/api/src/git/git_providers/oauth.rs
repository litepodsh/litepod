use sqlx::Row;

use super::{CONNECT_ATTEMPTS, CONNECT_RETRY_DELAY};
use crate::{dtos::response::AppError, state::state::SharedState, utils::now_ms};

const NONCE_TTL_MS: i64 = 600_000;

/// One pending Git provider redirect, consumed by its callback.
pub(crate) struct StateEntry {
    pub(super) organization_id: String,
    pub(super) _user_id: String,
    pub(super) provider_id: String,
    pub(super) purpose: &'static str,
    pub(super) created_at: i64,
}

fn random_token() -> String {
    use rand::Rng;
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    URL_SAFE_NO_PAD.encode(bytes)
}

pub(super) fn put_state(state: &SharedState, entry: StateEntry) -> Result<String, AppError> {
    let token = random_token();
    let mut guard = state
        .oauth_states
        .lock()
        .map_err(|_| AppError::InternalError("State lock poisoned".into()))?;
    let cutoff = now_ms() - NONCE_TTL_MS;
    guard.retain(|_, entry| entry.created_at >= cutoff);
    guard.insert(token.clone(), entry);
    Ok(token)
}

pub(super) fn take_state(
    state: &SharedState,
    token: &str,
    purpose: &str,
) -> Result<StateEntry, AppError> {
    state
        .oauth_states
        .lock()
        .map_err(|_| AppError::InternalError("State lock poisoned".into()))?
        .remove(token)
        .filter(|entry| entry.purpose == purpose && entry.created_at >= now_ms() - NONCE_TTL_MS)
        .ok_or_else(|| {
            AppError::ValidationError(
                "This link has expired or was already used — start again".into(),
            )
        })
}

pub(super) fn client() -> Result<reqwest::Client, AppError> {
    reqwest::Client::builder()
        .user_agent("litepod")
        // Idle limits, not a total one: archives and paged listings can take a while.
        .connect_timeout(std::time::Duration::from_secs(10))
        .read_timeout(std::time::Duration::from_secs(60))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| AppError::InternalError(format!("HTTP client build failed: {e}")))
}

/// Sends a token refresh, again only if it could not connect. A refresh token works once, so a
/// request that may have reached the provider is never repeated.
pub(super) async fn send_refresh(
    request: reqwest::RequestBuilder,
) -> Result<reqwest::Response, reqwest::Error> {
    for _ in 1..CONNECT_ATTEMPTS {
        let Some(copy) = request.try_clone() else {
            break;
        };
        match copy.send().await {
            Err(error) if error.is_connect() => tokio::time::sleep(CONNECT_RETRY_DELAY).await,
            result => return result,
        }
    }
    request.send().await
}

const OAUTH_COLUMNS: &str = "oauth_client_id, oauth_client_secret_encrypted, oauth_redirect_uri, \
     oauth_access_token_encrypted, oauth_refresh_token_encrypted, oauth_expires_at, \
     oauth_scopes, oauth_user_id, oauth_user_login, oauth_connected_at, webhook_secret, \
     provider_type, host_url";

#[derive(Debug, Clone)]
pub(super) struct OauthRow {
    pub(super) oauth_client_id: Option<String>,
    pub(super) oauth_client_secret_encrypted: Option<String>,
    #[allow(dead_code)]
    pub(super) oauth_redirect_uri: Option<String>,
    pub(super) oauth_access_token_encrypted: Option<String>,
    pub(super) oauth_refresh_token_encrypted: Option<String>,
    pub(super) oauth_expires_at: Option<i64>,
    pub(super) oauth_scopes: Option<String>,
    pub(super) oauth_user_id: Option<String>,
    pub(super) oauth_user_login: Option<String>,
    pub(super) oauth_connected_at: Option<i64>,
    pub(super) webhook_secret: Option<String>,
    pub(super) provider_type: String,
    pub(super) host_url: String,
}

fn parse_oauth_row(row: &sqlx::sqlite::SqliteRow) -> Result<OauthRow, AppError> {
    Ok(OauthRow {
        oauth_client_id: row.try_get("oauth_client_id")?,
        oauth_client_secret_encrypted: row.try_get("oauth_client_secret_encrypted")?,
        oauth_redirect_uri: row.try_get("oauth_redirect_uri")?,
        oauth_access_token_encrypted: row.try_get("oauth_access_token_encrypted")?,
        oauth_refresh_token_encrypted: row.try_get("oauth_refresh_token_encrypted")?,
        oauth_expires_at: row.try_get("oauth_expires_at")?,
        oauth_scopes: row.try_get("oauth_scopes")?,
        oauth_user_id: row.try_get("oauth_user_id")?,
        oauth_user_login: row.try_get("oauth_user_login")?,
        oauth_connected_at: row.try_get("oauth_connected_at")?,
        webhook_secret: row.try_get("webhook_secret")?,
        provider_type: row.try_get("provider_type")?,
        host_url: row.try_get("host_url")?,
    })
}

/// Requests authenticated for an organization must always scope the lookup to that organization.
pub(super) async fn load_row(
    state: &SharedState,
    provider_id: &str,
    organization_id: &str,
) -> Result<OauthRow, AppError> {
    let conn = crate::git::repositories::db::get_conn(state).await;
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {OAUTH_COLUMNS} FROM git_providers WHERE id = ?1 AND organization_id = ?2"
    )))
    .bind(provider_id)
    .bind(organization_id)
    .fetch_optional(&conn)
    .await?
    .ok_or(AppError::ProviderNotFound)?;
    parse_oauth_row(&row)
}

/// Only for trusted internal provider IDs, never for request input.
pub(super) async fn load_row_unscoped(
    state: &SharedState,
    provider_id: &str,
) -> Result<OauthRow, AppError> {
    let conn = crate::git::repositories::db::get_conn(state).await;
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {OAUTH_COLUMNS} FROM git_providers WHERE id = ?1"
    )))
    .bind(provider_id)
    .fetch_optional(&conn)
    .await?
    .ok_or(AppError::ProviderNotFound)?;
    parse_oauth_row(&row)
}

pub(crate) fn git_webhook_url(public_url: &str, provider_id: &str) -> String {
    format!(
        "{}/api/v1/webhooks/git/{provider_id}",
        public_url.trim_end_matches('/')
    )
}

pub(crate) async fn ensure_webhook_secret(
    state: &SharedState,
    provider_id: &str,
    organization_id: &str,
) -> Result<String, AppError> {
    let row = load_row(state, provider_id, organization_id).await?;
    if let Some(secret) = row.webhook_secret.as_ref().filter(|s| !s.is_empty()) {
        return Ok(secret.clone());
    }
    let secret = random_token();
    let conn = crate::git::repositories::db::get_conn(state).await;
    sqlx::query(
        "UPDATE git_providers SET webhook_secret = ?1, updated_at = ?2 WHERE id = ?3 AND organization_id = ?4",
    )
    .bind(secret.clone())
    .bind(now_ms())
    .bind(provider_id)
    .bind(organization_id)
    .execute(&conn)
    .await?;
    Ok(secret)
}

pub(super) async fn clear_tokens(state: &SharedState, provider_id: &str) -> Result<(), AppError> {
    let conn = crate::git::repositories::db::get_conn(state).await;
    sqlx::query(
        "UPDATE git_providers SET \
            oauth_access_token_encrypted = NULL, \
            oauth_refresh_token_encrypted = NULL, \
            oauth_expires_at = NULL, \
            oauth_user_id = NULL, \
            oauth_user_login = NULL, \
            oauth_connected_at = NULL, \
            updated_at = ?1 \
         WHERE id = ?2",
    )
    .bind(now_ms())
    .bind(provider_id)
    .execute(&conn)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn expired_callbacks_are_rejected_and_pruned() {
        let (state, path) = crate::testing::test_state().await;
        let expired = || StateEntry {
            organization_id: "org".into(),
            _user_id: "user".into(),
            provider_id: "provider".into(),
            purpose: "install",
            created_at: now_ms() - NONCE_TTL_MS - 1,
        };
        let first = put_state(&state, expired()).unwrap();
        let second = put_state(&state, expired()).unwrap();
        assert!(!state.oauth_states.lock().unwrap().contains_key(&first));
        assert!(matches!(
            take_state(&state, &second, "install"),
            Err(AppError::ValidationError(_))
        ));
        assert!(state.oauth_states.lock().unwrap().is_empty());
        crate::testing::cleanup_database(&path);
    }

    fn refresh_request(port: u16) -> reqwest::RequestBuilder {
        client()
            .unwrap()
            .post(format!("http://127.0.0.1:{port}/token"))
            .form(&[("refresh_token", "once")])
    }

    #[tokio::test]
    async fn refresh_is_sent_again_until_the_provider_accepts_the_connection() {
        let free = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = free.local_addr().unwrap().port();
        drop(free);
        let provider = tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            let listener = TcpListener::bind(("127.0.0.1", port)).await.unwrap();
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = vec![0; 4096];
            let read = stream.read(&mut request).await.unwrap();
            stream
                .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
                .await
                .unwrap();
            String::from_utf8_lossy(&request[..read]).into_owned()
        });
        let response = send_refresh(refresh_request(port)).await.unwrap();
        assert!(response.status().is_success());
        assert!(provider.await.unwrap().starts_with("POST /token"));
    }

    #[tokio::test]
    async fn refresh_that_may_have_arrived_is_not_sent_again() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let provider = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let _ = stream.read(&mut [0; 4096]).await;
            drop(stream);
            let wait = std::time::Duration::from_secs(2);
            tokio::time::timeout(wait, listener.accept()).await.is_ok()
        });
        assert!(send_refresh(refresh_request(port)).await.is_err());
        assert!(!provider.await.unwrap(), "the refresh token was sent twice");
    }
}
