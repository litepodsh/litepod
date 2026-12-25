//! Preview deployments: one short-lived application per open pull request.
//!
//! A preview is a copy of its parent's `applications` row (`preview_of` set,
//! `preview_number` = the PR number) that builds the pull request's branch.
//! Being a real application row, it reuses the whole pipeline: build server,
//! registry, queue, logs, rollout. A failed preview build only fails the
//! preview's own run; the parent's deployment is never touched.
//!
//! Each preview gets `pr-<n>.<parent primary host>` and is always behind basic
//! auth with the credentials from the parent's preview settings. Its variables
//! are the parent's, overlaid with the write-only preview variables, resolved
//! at deploy time (see [`overlay`]).

use std::collections::BTreeMap;

use crate::utils::now_ms;
use sqlx::Row;
use uuid::Uuid;

use crate::{
    dtos::{
        deployment::{
            CreateDomainRequest, PreviewDto, PreviewSettingsDto, UpdatePreviewSettingsRequest,
        },
        response::AppError,
    },
    security::middleware::auth::AuthUser,
    state::state::SharedState,
    utils::security,
};

/// Serializes create/teardown so two deliveries for one PR cannot both create it.
pub(crate) static PREVIEW_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Columns the copy sets itself instead of taking from the parent.
const OWN_COLUMNS: &[&str] = &[
    "id",
    "name",
    "description",
    "git_branch",
    "auto_deploy",
    "deploy_token",
    "deploy_token_digest",
    "preview_of",
    "preview_number",
    "maintenance_for",
    "created_at",
    "updated_at",
];

/// A pull request event, already normalized across providers.
#[derive(Debug)]
pub struct PullRequestEvent {
    pub repo_full_name: String,
    pub base_branch: String,
    pub head_branch: String,
    pub number: i64,
    /// `false` when the PR was closed or merged.
    pub open: bool,
    /// The head lives in another repository. Fork PRs are never built: their code
    /// would run with the application's secrets.
    pub from_fork: bool,
}

pub(super) struct Settings {
    enabled: bool,
    max_previews: i64,
    pub(super) auth_username: Option<String>,
    pub(super) auth_password_hash: Option<String>,
}

pub(super) async fn settings(
    state: &SharedState,
    application_id: &str,
) -> Result<Settings, AppError> {
    let conn = crate::git::repositories::db::get_conn(state).await;
    let row = sqlx::query(
        "SELECT enabled, max_previews, auth_username, auth_password_hash FROM application_preview_settings WHERE application_id = ?1",
    )
    .bind(application_id)
    .fetch_optional(&conn)
    .await?;
    Ok(match row {
        Some(row) => Settings {
            enabled: row.try_get::<i64, _>(0)? != 0,
            max_previews: row.try_get(1)?,
            auth_username: row.try_get(2)?,
            auth_password_hash: row.try_get(3)?,
        },
        None => Settings {
            enabled: false,
            max_previews: 3,
            auth_username: None,
            auth_password_hash: None,
        },
    })
}

/// Handles a pull request delivery: every application with previews on, built
/// from this repository and the PR's base branch, gets its preview created,
/// redeployed or torn down. Returns how many applications matched; the work
/// itself runs in the background because providers time deliveries out.
pub async fn on_pull_request(
    state: &SharedState,
    provider_id: &str,
    event: PullRequestEvent,
) -> Result<usize, AppError> {
    if event.from_fork && event.open {
        tracing::info!(%provider_id, number = event.number, "previews: fork pull request ignored");
        return Ok(0);
    }
    let conn = crate::git::repositories::db::get_conn(state).await;
    let parents: Vec<String> = sqlx::query_scalar(
        "SELECT a.id FROM applications a JOIN application_preview_settings s ON s.application_id = a.id \
         WHERE ?4 AND s.enabled = 1 AND a.git_provider_id = ?1 AND a.deploy_type = 'git' AND a.git_branch = ?2 \
           AND a.maintenance_for IS NULL AND a.preview_of IS NULL \
           AND (lower(a.git_repo_full_name) = lower(?3) OR substr(lower(a.git_url), -length(?3) - 5) = '/' || lower(?3) || '.git') \
         UNION ALL \
         SELECT a.preview_of FROM applications a \
         WHERE NOT ?4 AND a.git_provider_id = ?1 AND a.preview_number = ?5 AND a.preview_of IS NOT NULL \
           AND (lower(a.git_repo_full_name) = lower(?3) OR substr(lower(a.git_url), -length(?3) - 5) = '/' || lower(?3) || '.git')",
    )
    .bind(provider_id)
    .bind(&event.base_branch)
    .bind(&event.repo_full_name)
    .bind(event.open)
    .bind(event.number)
    .fetch_all(&conn)
    .await?;
    let matched = parents.len();
    for parent in parents {
        let state = state.clone();
        let (number, branch, open) = (event.number, event.head_branch.clone(), event.open);
        tokio::spawn(async move {
            let result = if open {
                upsert(&state, &parent, number, &branch).await
            } else {
                close(&state, &parent, number).await
            };
            if let Err(error) = result {
                tracing::warn!(%parent, number, "previews: pull request handling failed: {error}");
            }
        });
    }
    Ok(matched)
}

async fn find(
    state: &SharedState,
    parent_id: &str,
    number: i64,
) -> Result<Option<String>, AppError> {
    let conn = crate::git::repositories::db::get_conn(state).await;
    sqlx::query_scalar(
        "SELECT id FROM applications WHERE preview_of = ?1 AND preview_number = ?2 AND maintenance_for IS NULL",
    )
    .bind(parent_id)
    .bind(number)
    .fetch_optional(&conn)
    .await
    .map_err(AppError::from)
}

async fn upsert(
    state: &SharedState,
    parent_id: &str,
    number: i64,
    branch: &str,
) -> Result<(), AppError> {
    let _guard = PREVIEW_LOCK.lock().await;
    let settings = settings(state, parent_id).await?;
    if !settings.enabled {
        return Ok(());
    }
    let preview_id = match find(state, parent_id, number).await? {
        Some(id) => {
            sqlx::query(
                "UPDATE applications SET git_branch = ?2 WHERE id = ?1 AND git_branch <> ?2",
            )
            .bind(&id)
            .bind(branch)
            .execute(&crate::git::repositories::db::get_conn(state).await)
            .await?;
            id
        }
        None => {
            let conn = crate::git::repositories::db::get_conn(state).await;
            let count: i64 = sqlx::query_scalar(
                    "SELECT COUNT(*) FROM applications WHERE preview_of = ?1 AND maintenance_for IS NULL",
                )
                .bind(parent_id)
                .fetch_one(&conn)
                .await?;
            if count >= settings.max_previews {
                tracing::info!(%parent_id, number, count, "previews: limit reached, not creating");
                return Ok(());
            }
            create(state, parent_id, number, branch).await?
        }
    };
    crate::deployment::enqueue_for_application(state, &preview_id, "webhook", None).await?;
    Ok(())
}

async fn close(state: &SharedState, parent_id: &str, number: i64) -> Result<(), AppError> {
    let _guard = PREVIEW_LOCK.lock().await;
    if let Some(preview_id) = find(state, parent_id, number).await? {
        teardown(state, &preview_id).await?;
    }
    Ok(())
}

/// Copies the parent row, gives the copy its own address, and returns its id.
async fn create(
    state: &SharedState,
    parent_id: &str,
    number: i64,
    branch: &str,
) -> Result<String, AppError> {
    let conn = crate::git::repositories::db::get_conn(state).await;
    let parent_name: String = sqlx::query_scalar("SELECT name FROM applications WHERE id = ?1")
        .bind(parent_id)
        .fetch_one(&conn)
        .await?;
    // Read from the schema so a column added later is copied without touching this.
    let columns: Vec<String> =
        sqlx::query_scalar("SELECT name FROM pragma_table_info('applications')")
            .fetch_all(&conn)
            .await?;
    let copied = columns
        .iter()
        .filter(|column| !OWN_COLUMNS.contains(&column.as_str()))
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "INSERT INTO applications (id, name, description, git_branch, auto_deploy, preview_of, preview_number, created_at, updated_at, {copied}) \
         SELECT ?1, ?2, ?3, ?4, 0, ?5, ?6, ?7, ?7, {copied} FROM applications WHERE id = ?5"
    );
    let id = Uuid::now_v7().to_string();
    sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(&id)
        .bind(format!("{parent_name}-pr-{number}"))
        .bind(format!(
            "Preview of {parent_name} · pull request #{number} ({branch})"
        ))
        .bind(branch)
        .bind(parent_id)
        .bind(number)
        .bind(now_ms())
        .execute(&conn)
        .await?;
    let addressed = async {
        super::ensure_deployment(state, &id).await?;
        add_domain(state, parent_id, &id, number).await
    }
    .await;
    if let Err(error) = addressed {
        teardown(state, &id).await?;
        return Err(error);
    }
    audit(state, &id, "preview.created", number, Some(branch)).await;
    Ok(id)
}

/// `pr-<n>.<parent primary host>`, same port and scheme. With no parent domain
/// it falls back to a generated hostname served by Caddy.
async fn add_domain(
    state: &SharedState,
    parent_id: &str,
    preview_id: &str,
    number: i64,
) -> Result<(), AppError> {
    let parent_domains = super::domains::list(state, parent_id).await?;
    let primary = parent_domains
        .iter()
        .find(|domain| domain.is_primary && !domain.is_local);
    let server_id = if super::domains::targets_server_group(state, preview_id).await? {
        match primary.and_then(|domain| domain.server_id.clone()) {
            Some(id) => Some(id),
            None => Some(
                crate::servers::groups::resolve_target_servers(state, preview_id)
                    .await?
                    .into_iter()
                    .next()
                    .ok_or_else(|| {
                        AppError::ValidationError("The server group has no preview target".into())
                    })?
                    .id,
            ),
        }
    } else {
        None
    };
    let (host, port, https) = match primary {
        Some(primary) => (
            format!("pr-{number}.{}", primary.host),
            primary.port,
            primary.https,
        ),
        None => {
            let hostname = if let Some(id) = &server_id {
                crate::servers::replica::for_replica(
                    id,
                    super::domains::random_sslip_host(state, preview_id),
                )
                .await?
            } else if state.dev_mode {
                format!(
                    "pr-{number}-{}.localhost",
                    &preview_id[preview_id.len() - 8..]
                )
            } else {
                super::domains::random_sslip_host(state, preview_id).await?
            };
            (
                hostname,
                super::app_container_port(state, preview_id).await?,
                false,
            )
        }
    };
    super::domains::create(
        state,
        preview_id,
        CreateDomainRequest {
            certificate: Default::default(),
            host,
            port,
            https: Some(https),
            https_redirect: None,
            protocol: None,
            is_primary: Some(true),
            path: None,
            server_id,
        },
    )
    .await?;
    Ok(())
}

/// Removes a preview: container, routes, files and row.
async fn teardown(state: &SharedState, preview_id: &str) -> Result<(), AppError> {
    let conn = crate::git::repositories::db::get_conn(state).await;
    let number: Option<i64> = sqlx::query_scalar(
        "SELECT preview_number FROM applications WHERE id = ?1 AND preview_of IS NOT NULL",
    )
    .bind(preview_id)
    .fetch_optional(&conn)
    .await?
    .flatten();
    let Some(number) = number else { return Ok(()) };
    super::queue::cancel_for_preview(state, preview_id).await?;
    audit(state, preview_id, "preview.deleted", number, None).await;
    super::cleanup(state, preview_id).await;
    sqlx::query("DELETE FROM applications WHERE id = ?1 AND preview_of IS NOT NULL")
        .bind(preview_id)
        .execute(&conn)
        .await?;
    Ok(())
}

/// Tears down every preview of `parent_id`; the SQL cascade alone would leave containers running.
pub async fn teardown_all(state: &SharedState, parent_id: &str) -> Result<(), AppError> {
    let conn = crate::git::repositories::db::get_conn(state).await;
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM applications WHERE preview_of = ?1 AND maintenance_for IS NULL",
    )
    .bind(parent_id)
    .fetch_all(&conn)
    .await?;
    for id in ids {
        teardown(state, &id).await?;
    }
    Ok(())
}

/// Audit entry with no user behind it, attributed to the pull request.
async fn audit(
    state: &SharedState,
    preview_id: &str,
    action: &str,
    number: i64,
    branch: Option<&str>,
) {
    let Ok((organization_id, _, _)) = super::owner_ids(state, preview_id).await else {
        return;
    };
    let conn = crate::git::repositories::db::get_conn(state).await;
    let name: Option<String> = sqlx::query_scalar("SELECT name FROM applications WHERE id = ?1")
        .bind(preview_id)
        .fetch_optional(&conn)
        .await
        .ok()
        .flatten();
    let actor = AuthUser {
        user_id: String::new(),
        email: String::new(),
        name: format!("Pull request #{number}"),
        is_sysadmin: false,
        token_id: None,
        token_name: Some(format!("Pull request #{number}")),
    };
    let metadata = serde_json::json!({ "preview": true, "pull_request": number, "branch": branch })
        .to_string();
    let _ = crate::git::repositories::audit_log::record(
        state,
        &organization_id,
        &actor,
        action,
        Some("application"),
        Some(preview_id),
        name.as_deref(),
        Some(&metadata),
        None,
        None,
        None,
    )
    .await;
}

pub(crate) async fn parent(
    state: &SharedState,
    application_id: &str,
) -> Result<Option<String>, AppError> {
    let conn = crate::git::repositories::db::get_conn(state).await;
    sqlx::query_scalar("SELECT preview_of FROM applications WHERE id = ?1")
        .bind(application_id)
        .fetch_optional(&conn)
        .await
        .map_err(AppError::from)
        .map(Option::flatten)
}

/// The variables a preview runs and builds with: its parent's, then the preview
/// variables, then anything set on the preview itself. `own` is returned as is
/// for an application that is not a preview.
pub(crate) async fn overlay(
    state: &SharedState,
    application_id: &str,
    scope: &str,
    own: Vec<(String, String)>,
) -> Result<Vec<(String, String)>, AppError> {
    let Some(parent) = parent(state, application_id).await? else {
        return Ok(own);
    };
    let mut merged = BTreeMap::new();
    merged.extend(
        super::stored_environment(state, "application_environment_variables", &parent, scope)
            .await?,
    );
    merged.extend(
        super::stored_environment(state, "application_preview_variables", &parent, scope).await?,
    );
    merged.extend(own);
    Ok(merged.into_iter().collect())
}

/// `NAME=<mask>` lines for the editor; values never leave the server.
async fn masked_variables(
    state: &SharedState,
    application_id: &str,
    scope: &str,
) -> Result<String, AppError> {
    let conn = crate::git::repositories::db::get_conn(state).await;
    let names: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM application_preview_variables WHERE application_id = ?1 AND scope = ?2 ORDER BY name",
    )
    .bind(application_id)
    .bind(scope)
    .fetch_all(&conn)
    .await?;
    Ok(names
        .iter()
        .map(|name| format!("{name}={}", super::MASK))
        .collect::<Vec<_>>()
        .join("\n"))
}

/// Replaces the preview variables of one scope. A line still holding the mask
/// keeps its stored value, the same contract as the environment editor.
async fn save_variables(
    state: &SharedState,
    application_id: &str,
    scope: &str,
    content: &str,
) -> Result<(), AppError> {
    let parsed = super::parse_environment_content(content)?;
    let key = security::get_encryption_key();
    let conn = crate::git::repositories::db::get_conn(state).await;
    let mut tx = conn.begin().await?;
    let kept: Vec<&str> = parsed.iter().map(|(name, _)| name.as_str()).collect();
    let existing: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM application_preview_variables WHERE application_id = ?1 AND scope = ?2",
    )
    .bind(application_id)
    .bind(scope)
    .fetch_all(&mut *tx)
    .await?;
    for name in existing
        .iter()
        .filter(|name| !kept.contains(&name.as_str()))
    {
        sqlx::query("DELETE FROM application_preview_variables WHERE application_id = ?1 AND scope = ?2 AND name = ?3")
            .bind(application_id)
            .bind(scope)
            .bind(name)
            .execute(&mut *tx)
            .await?;
    }
    for (name, value) in &parsed {
        if value == super::MASK && existing.contains(name) {
            continue;
        }
        let encrypted = security::encrypt_data(value, &key).map_err(AppError::InternalError)?;
        sqlx::query(
            "INSERT INTO application_preview_variables (application_id, scope, name, encrypted_value, updated_at) VALUES (?1, ?2, ?3, ?4, ?5) \
             ON CONFLICT(application_id, scope, name) DO UPDATE SET encrypted_value = excluded.encrypted_value, updated_at = excluded.updated_at",
        )
        .bind(application_id)
        .bind(scope)
        .bind(name)
        .bind(encrypted)
        .bind(now_ms())
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await.map_err(AppError::from)
}

pub async fn get(
    state: &SharedState,
    application_id: &str,
) -> Result<PreviewSettingsDto, AppError> {
    let settings = settings(state, application_id).await?;
    let conn = crate::git::repositories::db::get_conn(state).await;
    let rows = sqlx::query(
        "SELECT a.id, a.preview_number, a.git_branch, a.created_at, d.status FROM applications a \
         LEFT JOIN application_deployments d ON d.application_id = a.id \
         WHERE a.preview_of = ?1 AND a.maintenance_for IS NULL ORDER BY a.preview_number DESC",
    )
    .bind(application_id)
    .fetch_all(&conn)
    .await?;
    let mut previews = Vec::new();
    for row in &rows {
        let id: String = row.try_get(0)?;
        let domain = super::domains::list(state, &id)
            .await?
            .into_iter()
            .find(|d| d.is_primary);
        previews.push(PreviewDto {
            url: domain.map(|domain| domain.url),
            id,
            number: row.try_get(1)?,
            branch: row.try_get::<Option<String>, _>(2)?.unwrap_or_default(),
            created_at: row.try_get(3)?,
            status: row.try_get(4)?,
        });
    }
    Ok(PreviewSettingsDto {
        enabled: settings.enabled,
        max_previews: settings.max_previews,
        has_password: settings.auth_password_hash.is_some(),
        auth_username: settings.auth_username,
        runtime_variables: masked_variables(state, application_id, "runtime").await?,
        build_variables: masked_variables(state, application_id, "build").await?,
        previews,
    })
}

/// A partial change to the preview settings: what is absent stays as it is.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PreviewChange {
    pub enabled: Option<bool>,
    pub max_previews: Option<i64>,
    pub auth_username: Option<String>,
    pub auth_password: Option<String>,
    /// The whole `.env` document of the scope, as in [`UpdatePreviewSettingsRequest`].
    pub runtime_variables: Option<String>,
    pub build_variables: Option<String>,
}

/// The full request `change` amounts to on top of the current settings, already
/// checked, so it can be refused before anything is stored.
pub async fn merged(
    state: &SharedState,
    application_id: &str,
    change: PreviewChange,
) -> Result<UpdatePreviewSettingsRequest, AppError> {
    let current = get(state, application_id).await?;
    let variables = |new: Option<String>, stored: String| match new {
        None => Ok(stored),
        Some(content) => {
            let known = super::parse_environment_content(&stored)?;
            for (name, value) in super::parse_environment_content(&content)? {
                if value == super::MASK && !known.iter().any(|(stored, _)| *stored == name) {
                    return Err(AppError::ValidationError(format!(
                        "`{name}` has no stored value to keep: send its value"
                    )));
                }
            }
            Ok(content)
        }
    };
    let request = UpdatePreviewSettingsRequest {
        enabled: change.enabled.unwrap_or(current.enabled),
        max_previews: change.max_previews.unwrap_or(current.max_previews),
        auth_username: change
            .auth_username
            .unwrap_or(current.auth_username.unwrap_or_default()),
        auth_password: change.auth_password,
        runtime_variables: variables(change.runtime_variables, current.runtime_variables)?,
        build_variables: variables(change.build_variables, current.build_variables)?,
    };
    check(state, application_id, &request, current.has_password).await?;
    if request.enabled && !receives_pull_requests(state, application_id).await? {
        return Err(AppError::ValidationError(
            "Previews need the repository to come from a GitHub, Gitea or Forgejo provider: no other source sends pull request events".into(),
        ));
    }
    Ok(request)
}

/// Whether the application's Git provider delivers pull requests here.
async fn receives_pull_requests(
    state: &SharedState,
    application_id: &str,
) -> Result<bool, AppError> {
    let conn = crate::git::repositories::db::get_conn(state).await;
    let provider: Option<String> = sqlx::query_scalar(
        "SELECT p.provider_type FROM applications a JOIN git_providers p ON p.id = a.git_provider_id WHERE a.id = ?1",
    )
    .bind(application_id)
    .fetch_optional(&conn)
    .await?;
    Ok(matches!(
        provider.as_deref(),
        Some("github" | "gitea" | "forgejo")
    ))
}

/// Everything that makes a request unusable, without writing anything.
async fn check(
    state: &SharedState,
    application_id: &str,
    request: &UpdatePreviewSettingsRequest,
    has_password: bool,
) -> Result<(), AppError> {
    let conn = crate::git::repositories::db::get_conn(state).await;
    let (deploy_type, preview_of): (String, Option<String>) =
        sqlx::query_as("SELECT deploy_type, preview_of FROM applications WHERE id = ?1")
            .bind(application_id)
            .fetch_optional(&conn)
            .await?
            .ok_or(AppError::ApplicationNotFound)?;
    if deploy_type != "git" || preview_of.is_some() {
        return Err(AppError::ValidationError(
            "Preview deployments are only available for Git applications".into(),
        ));
    }
    if !(1..=20).contains(&request.max_previews) {
        return Err(AppError::ValidationError(
            "The preview limit must be between 1 and 20".into(),
        ));
    }
    let username = request.auth_username.trim();
    let password = request.auth_password.as_deref().filter(|p| !p.is_empty());
    if let Some(password) = password {
        super::basic_auth::validate_password(password)?;
    }
    if !username.is_empty() {
        super::basic_auth::validate_username(username)?;
    }
    if request.enabled && (username.is_empty() || (password.is_none() && !has_password)) {
        return Err(AppError::ValidationError(
            "Set a username and password first: previews are always behind basic auth".into(),
        ));
    }
    // Validate both documents before writing either.
    super::parse_environment_content(&request.runtime_variables)?;
    super::parse_environment_content(&request.build_variables)?;
    Ok(())
}

pub async fn save(
    state: &SharedState,
    application_id: &str,
    request: UpdatePreviewSettingsRequest,
) -> Result<PreviewSettingsDto, AppError> {
    let conn = crate::git::repositories::db::get_conn(state).await;
    let _guard = PREVIEW_LOCK.lock().await;
    let current = settings(state, application_id).await?;
    check(
        state,
        application_id,
        &request,
        current.auth_password_hash.is_some(),
    )
    .await?;
    let username = request.auth_username.trim();
    let hash = match request.auth_password.as_deref().filter(|p| !p.is_empty()) {
        Some(password) => Some(
            bcrypt::hash(password, super::basic_auth::BCRYPT_COST)
                .map_err(|e| AppError::InternalError(format!("bcrypt hash failed: {e}")))?,
        ),
        None => current.auth_password_hash,
    };
    if !request.enabled {
        teardown_all(state, application_id).await?;
    }
    sqlx::query(
        "INSERT INTO application_preview_settings (application_id, enabled, max_previews, auth_username, auth_password_hash, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6) ON CONFLICT(application_id) DO UPDATE SET enabled = excluded.enabled, \
         max_previews = excluded.max_previews, auth_username = excluded.auth_username, \
         auth_password_hash = excluded.auth_password_hash, updated_at = excluded.updated_at",
    )
    .bind(application_id)
    .bind(i64::from(request.enabled))
    .bind(request.max_previews)
    .bind(Some(username).filter(|u| !u.is_empty()))
    .bind(&hash)
    .bind(now_ms())
    .execute(&conn)
    .await?;
    save_variables(state, application_id, "runtime", &request.runtime_variables).await?;
    save_variables(state, application_id, "build", &request.build_variables).await?;
    if request.enabled {
        let domains: Vec<String> = sqlx::query_scalar(
            "SELECT d.id FROM application_domains d JOIN applications a ON a.id = d.application_id \
             WHERE a.preview_of = ?1 AND a.maintenance_for IS NULL",
        )
        .bind(application_id)
        .fetch_all(&conn)
        .await?;
        for domain in domains {
            super::reconcile_domain_route(state, &domain).await?;
        }
    }
    get(state, application_id).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn preview_variables_overlay_the_parent_and_stay_write_only() {
        let (state, _path) = crate::testing::test_state_for(false).await;
        let (_, _, parent) = crate::testing::seed_application(&state, "organization-a").await;
        sqlx::query("UPDATE applications SET deploy_type = 'git' WHERE id = ?1")
            .bind(&parent)
            .execute(&state.db)
            .await
            .unwrap();
        crate::deployment::save_environment(&state, &parent, "runtime", "API_KEY=prod\nKEEP=1")
            .await
            .unwrap();
        save(
            &state,
            &parent,
            UpdatePreviewSettingsRequest {
                enabled: true,
                max_previews: 2,
                auth_username: "team".into(),
                auth_password: Some("a-long-password".into()),
                runtime_variables: "API_KEY=staging".into(),
                build_variables: String::new(),
            },
        )
        .await
        .unwrap();

        let shown = get(&state, &parent).await.unwrap();
        assert!(!shown.runtime_variables.contains("staging"));
        assert!(shown.has_password);

        // Saving the masked document back keeps the stored value.
        save(
            &state,
            &parent,
            UpdatePreviewSettingsRequest {
                enabled: true,
                max_previews: 2,
                auth_username: "team".into(),
                auth_password: None,
                runtime_variables: shown.runtime_variables,
                build_variables: String::new(),
            },
        )
        .await
        .unwrap();

        let preview = Uuid::now_v7().to_string();
        sqlx::query(
            "INSERT INTO applications (id, environment_id, name, server_id, deploy_type, preview_of, preview_number, created_at, updated_at) \
             SELECT ?1, environment_id, 'web-pr-7', server_id, 'git', id, 7, 1, 1 FROM applications WHERE id = ?2",
        )
        .bind(&preview)
        .bind(&parent)
        .execute(&state.db)
        .await
        .unwrap();
        let env = crate::deployment::decrypted_environment(&state, &preview, "runtime")
            .await
            .unwrap();
        assert_eq!(
            env,
            vec![
                ("API_KEY".into(), "staging".into()),
                ("KEEP".into(), "1".into())
            ]
        );
        crate::deployment::save_environment(&state, &preview, "runtime", "API_KEY=preview-7")
            .await
            .unwrap();
        let env = crate::deployment::decrypted_environment(&state, &preview, "runtime")
            .await
            .unwrap();
        assert_eq!(env[0], ("API_KEY".into(), "preview-7".into()));
        let shown = crate::deployment::environment(&state, &preview, "runtime", true)
            .await
            .unwrap();
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].name, "API_KEY");
        assert_eq!(shown[0].value, super::super::MASK);
        assert!(shown[0].masked);
    }

    #[tokio::test]
    async fn preview_has_protected_ingress_and_closes_after_parent_branch_changes() {
        let data_dir = std::env::temp_dir().join(Uuid::now_v7().to_string());
        let (state, _path) = crate::testing::test_state_with_network("192.0.2.5", data_dir).await;
        let (_, _, parent) = crate::testing::seed_application(&state, "organization-a").await;
        sqlx::query(
            "INSERT INTO git_providers (id, organization_id, name, provider_type, host_url, username, password_encrypted, created_at, updated_at)
             VALUES ('gh', 'organization-a', 'GitHub', 'github', 'https://github.com', 'user', 'encrypted', 1, 1)",
        )
        .execute(&state.db)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE applications SET server_id = 'local', deploy_type = 'git', build_method = 'docker',
             git_provider_id = 'gh', git_url = 'https://github.com/team/demo.git', git_branch = 'main',
             dockerfile_path = 'Dockerfile', container_port = 8080 WHERE id = ?1",
        )
        .bind(&parent)
        .execute(&state.db)
        .await
        .unwrap();
        save(
            &state,
            &parent,
            UpdatePreviewSettingsRequest {
                enabled: true,
                max_previews: 1,
                auth_username: "team".into(),
                auth_password: Some("a-long-password".into()),
                runtime_variables: String::new(),
                build_variables: String::new(),
            },
        )
        .await
        .unwrap();

        upsert(&state, &parent, 7, "feature").await.unwrap();
        upsert(&state, &parent, 8, "other").await.unwrap();
        upsert(&state, &parent, 7, "renamed-feature").await.unwrap();
        let previews = get(&state, &parent).await.unwrap().previews;
        assert_eq!(previews.len(), 1);
        assert_eq!(previews[0].branch, "renamed-feature");
        let domains = super::super::domains::list(&state, &previews[0].id)
            .await
            .unwrap();
        assert_eq!(domains.len(), 1);
        assert!(!domains[0].is_local);
        let auth = super::super::basic_auth::load_payload_for_domain(&state, &domains[0].id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(auth.accounts[0].0, "team");
        assert!(bcrypt::verify("a-long-password", &auth.accounts[0].1).unwrap());
        let direct_domain = super::super::domains::create(
            &state,
            &previews[0].id,
            CreateDomainRequest {
                host: "localhost".into(),
                port: 8081,
                https: Some(false),
                certificate: Default::default(),
                https_redirect: None,
                protocol: None,
                is_primary: None,
                path: None,
                server_id: None,
            },
        )
        .await;
        assert!(matches!(direct_domain, Err(AppError::ValidationError(_))));

        sqlx::query("UPDATE applications SET git_branch = 'next' WHERE id = ?1")
            .bind(&parent)
            .execute(&state.db)
            .await
            .unwrap();
        let matched = on_pull_request(
            &state,
            "gh",
            PullRequestEvent {
                repo_full_name: "team/demo".into(),
                base_branch: "main".into(),
                head_branch: "renamed-feature".into(),
                number: 7,
                open: false,
                from_fork: false,
            },
        )
        .await
        .unwrap();
        assert_eq!(matched, 1);
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while find(&state, &parent, 7).await.unwrap().is_some() {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        let branch: String =
            sqlx::query_scalar("SELECT git_branch FROM applications WHERE id = ?1")
                .bind(&parent)
                .fetch_one(&state.db)
                .await
                .unwrap();
        assert_eq!(branch, "next");
    }

    #[tokio::test]
    async fn previews_cannot_be_enabled_without_credentials() {
        let (state, _path) = crate::testing::test_state_for(false).await;
        let (_, _, parent) = crate::testing::seed_application(&state, "organization-a").await;
        sqlx::query("UPDATE applications SET deploy_type = 'git' WHERE id = ?1")
            .bind(&parent)
            .execute(&state.db)
            .await
            .unwrap();
        let result = save(
            &state,
            &parent,
            UpdatePreviewSettingsRequest {
                enabled: true,
                max_previews: 3,
                auth_username: String::new(),
                auth_password: None,
                runtime_variables: String::new(),
                build_variables: String::new(),
            },
        )
        .await;
        assert!(matches!(result, Err(AppError::ValidationError(_))));
    }
}
