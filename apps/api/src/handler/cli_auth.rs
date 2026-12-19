//! OAuth device authorization for the CLI. Only a signed-in browser may approve.
use axum::{
    Extension, Form, Json,
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use chrono::{Duration, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    dtos::response::AppError,
    git::repositories::{personal_access_token as tokens, user},
    handler::common::require_session_auth,
    security::middleware::auth::AuthUser,
    state::state::SharedState,
    utils::security::{digest_token, generate_token},
};

const CLI_LIFETIME: Duration = Duration::days(90);

fn reply(status: StatusCode, value: Value) -> Response {
    (status, [(header::CACHE_CONTROL, "no-store")], Json(value)).into_response()
}

fn error(code: &str) -> Response {
    reply(StatusCode::BAD_REQUEST, json!({"error": code}))
}

#[derive(Deserialize)]
pub struct Device {
    client_id: String,
}

pub async fn device(
    State(state): State<SharedState>,
    Form(form): Form<Device>,
) -> Result<Response, AppError> {
    if form.client_id != "litepod-cli" {
        return Ok(error("invalid_client"));
    }
    let secret = generate_token();
    let code = generate_token()[..10].to_ascii_uppercase();
    sqlx::query("DELETE FROM cli_device_authorizations WHERE expires_at <= unixepoch()")
        .execute(&state.db)
        .await?;
    sqlx::query("INSERT INTO cli_device_authorizations (device_digest, code_digest, expires_at) VALUES (?1, ?2, unixepoch() + 600)")
        .bind(digest_token(&secret)).bind(digest_token(&code)).execute(&state.db).await?;
    Ok(reply(
        StatusCode::OK,
        json!({
            "device_code":secret, "user_code":format!("{}-{}", &code[..5], &code[5..]),
            "verification_uri":format!("{}/cli/activate", super::oauth::ui_url(&state).await),
            "expires_in":600, "interval":5
        }),
    ))
}

#[derive(Deserialize)]
pub struct Decision {
    user_code: String,
    approve: bool,
    #[serde(default)]
    allow_deploy: bool,
    #[serde(default)]
    allow_exec: bool,
}

pub async fn authorize(
    State(state): State<SharedState>,
    Extension(actor): Extension<AuthUser>,
    Json(input): Json<Decision>,
) -> Result<StatusCode, AppError> {
    require_session_auth(&actor)?;
    let code = input.user_code.trim().replace('-', "").to_ascii_uppercase();
    let result = sqlx::query(
        "UPDATE cli_device_authorizations SET approved = ?1, user_id = ?2, allow_deploy = ?4, allow_exec = ?5
        WHERE code_digest = ?3 AND approved IS NULL AND expires_at > unixepoch()",
    )
    .bind(input.approve)
    .bind(&actor.user_id)
    .bind(digest_token(&code))
    .bind(input.approve && input.allow_deploy)
    .bind(input.approve && input.allow_exec)
    .execute(&state.db)
    .await?;
    if result.rows_affected() != 1 {
        return Err(AppError::ValidationError(
            "Invalid or expired device code".into(),
        ));
    }
    let action = if input.approve {
        "cli.authorized"
    } else {
        "cli.denied"
    };
    let _ = crate::security::security_events::record(
        &state,
        Some(&actor.user_id),
        &actor,
        action,
        Some("Litepod CLI"),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct Exchange {
    client_id: String,
    grant_type: String,
    device_code: String,
}

pub async fn exchange(
    State(state): State<SharedState>,
    Form(form): Form<Exchange>,
) -> Result<Response, AppError> {
    if form.client_id != "litepod-cli"
        || form.grant_type != "urn:ietf:params:oauth:grant-type:device_code"
    {
        return Ok(error("invalid_request"));
    }
    let digest = digest_token(&form.device_code);
    // Only the winner of the delete can mint a token, even under concurrent polling.
    let decision: Option<(bool, String, bool, bool)> = sqlx::query_as(
        "DELETE FROM cli_device_authorizations WHERE device_digest = ?1 AND approved IS NOT NULL
         AND expires_at > unixepoch() RETURNING approved, user_id, allow_deploy, allow_exec",
    )
    .bind(&digest)
    .fetch_optional(&state.db)
    .await?;
    let Some((approved, user_id, allow_deploy, allow_exec)) = decision else {
        let pending = sqlx::query(
            "UPDATE cli_device_authorizations SET next_poll = unixepoch() + 5
            WHERE device_digest = ?1 AND expires_at > unixepoch() AND next_poll <= unixepoch()",
        )
        .bind(&digest)
        .execute(&state.db)
        .await?;
        if pending.rows_affected() == 1 {
            return Ok(error("authorization_pending"));
        }
        let active: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM cli_device_authorizations
            WHERE device_digest = ?1 AND expires_at > unixepoch())",
        )
        .bind(&digest)
        .fetch_one(&state.db)
        .await?;
        return Ok(error(if active { "slow_down" } else { "expired_token" }));
    };
    if !approved
        || !user::get_user_by_id_result(&state, &user_id)
            .await?
            .as_ref()
            .is_some_and(user::is_active)
    {
        return Ok(error("access_denied"));
    }
    let token = format!("lp_cli_{}", generate_token());
    let expires = (Utc::now() + CLI_LIFETIME)
        .format("%Y-%m-%d %H:%M:%S")
        .to_string();
    let mut scopes = vec!["org.read", "project.read", "app.read", "app.logs.read"];
    if allow_deploy {
        scopes.push("app.deploy");
    }
    if allow_exec {
        scopes.push("cli.app.exec");
    }
    tokens::create(
        &state,
        &Uuid::now_v7().to_string(),
        &user_id,
        "Litepod CLI",
        &token,
        &token[..17],
        &json!(scopes).to_string(),
        Some(&expires),
        None,
    )
    .await?;
    Ok(reply(
        StatusCode::OK,
        json!({"access_token":token, "token_type":"Bearer",
        "expires_in":CLI_LIFETIME.num_seconds(), "scope":scopes.join(" ")}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{auth_user, cleanup_database, test_state_for};

    #[tokio::test]
    async fn cli_device_single_use() {
        check_grant(false, false).await;
        check_grant(true, false).await;
        check_grant(false, true).await;
    }

    async fn check_grant(allow_deploy: bool, allow_exec: bool) {
        let (state, path) = test_state_for(false).await;
        let response = device(
            State(state.clone()),
            Form(Device {
                client_id: "litepod-cli".into(),
            }),
        )
        .await
        .unwrap();
        let bytes = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        let grant: Value = serde_json::from_slice(&bytes).unwrap();
        let poll = || {
            exchange(
                State(state.clone()),
                Form(Exchange {
                    client_id: "litepod-cli".into(),
                    grant_type: "urn:ietf:params:oauth:grant-type:device_code".into(),
                    device_code: grant["device_code"].as_str().unwrap().into(),
                }),
            )
        };
        let approve = |actor| {
            authorize(
                State(state.clone()),
                Extension(actor),
                Json(Decision {
                    user_code: grant["user_code"].as_str().unwrap().into(),
                    approve: true,
                    allow_deploy,
                    allow_exec,
                }),
            )
        };
        assert_eq!(poll().await.unwrap().status(), StatusCode::BAD_REQUEST);
        let mut bearer = auth_user("editor");
        bearer.token_id = Some("pat".into());
        assert!(approve(bearer).await.is_err());
        approve(auth_user("editor")).await.unwrap();
        assert!(approve(auth_user("viewer")).await.is_err());
        let before = Utc::now().timestamp();
        let (a, b) = tokio::join!(poll(), poll());
        let statuses = [a.unwrap().status(), b.unwrap().status()];
        assert_eq!(statuses.iter().filter(|s| **s == StatusCode::OK).count(), 1);
        let issued = tokens::list_for_user(&state, "editor").await.unwrap();
        assert_eq!(issued.len(), 1);
        let expires = chrono::NaiveDateTime::parse_from_str(
            issued[0].expires_at.as_deref().unwrap(),
            "%Y-%m-%d %H:%M:%S",
        )
        .unwrap()
        .and_utc()
        .timestamp();
        assert!((before..=Utc::now().timestamp()).contains(&(expires - 90 * 86400)));
        tokens::touch_last_used(&state, &issued[0].id).await;
        let after_use = tokens::list_for_user(&state, "editor").await.unwrap();
        assert_eq!(after_use[0].expires_at, issued[0].expires_at);
        let mut expected = vec!["org.read", "project.read", "app.read", "app.logs.read"];
        if allow_deploy {
            expected.push("app.deploy");
        }
        if allow_exec {
            expected.push("cli.app.exec");
        }
        assert_eq!(issued[0].scopes, json!(expected).to_string());
        cleanup_database(&path);
    }
}
