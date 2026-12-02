use axum::{Json, extract::State, response::IntoResponse};
use serde::Deserialize;

use crate::dtos::response::{AppError, ok};
use crate::project_transfer::{self, ImportRequest};
use crate::security::authz::extract::{RequireOrg, RequireProject, perm};
use crate::security::authz::{Permission, Target};
use crate::state::state::SharedState;

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct ExportRequest {
    /// Seals every secret with this passphrase. Without it, secrets are left
    /// out of the file and only their names are exported.
    #[serde(default)]
    pub passphrase: Option<String>,
}

/// Exports one project as a portable file. A POST so the passphrase travels in
/// the body, never in a URL or an access log.
#[utoipa::path(
    post,
    path = "/api/v1/organizations/{organization_id}/projects/{project_id}/export",
    params(
        ("organization_id" = String, Path, description = "Organization UUID"),
        ("project_id" = String, Path, description = "Project UUID")
    ),
    responses((status = 200, description = "Portable project file")),
    tag = "projects"
)]
pub async fn export_project_handler(
    State(state): State<SharedState>,
    RequireProject(scope, _): RequireProject<perm::ProjectRead>,
    Json(request): Json<ExportRequest>,
) -> Result<impl IntoResponse, AppError> {
    let with_secrets = request.passphrase.as_deref().is_some_and(|p| !p.is_empty());
    // Sealed values are the plaintext under another key, so they need the same
    // right as revealing them; names alone need only read access.
    let needed = if with_secrets {
        Permission::AppEnvRead
    } else {
        Permission::AppRead
    };
    let environments = crate::git::repositories::project::list_environments(
        &state,
        &scope.organization_id,
        &scope.project_id,
    )
    .await
    .map_err(AppError::DatabaseError)?;
    for environment in &environments {
        let target = Target::Environment {
            project_id: &scope.project_id,
            environment_id: &environment.id,
        };
        if !scope.permissions.allows(needed, target) {
            return Err(AppError::InsufficientPermissions);
        }
    }
    let archive = project_transfer::export(
        &state,
        &scope.organization_id,
        &scope.project_id,
        request.passphrase.as_deref(),
    )
    .await?;
    crate::git::repositories::audit_log::record(
        &state,
        &scope.organization_id,
        &scope.user,
        "project.exported",
        Some("project"),
        Some(&scope.project_id),
        Some(&archive.project.name),
        Some(if with_secrets {
            "secrets: encrypted"
        } else {
            "secrets: placeholders"
        }),
        None,
        None,
        None,
    )
    .await
    .ok();
    Ok(ok(archive))
}

/// Checks a project file against this instance (`dry_run`) or recreates it.
#[utoipa::path(
    post,
    path = "/api/v1/organizations/{organization_id}/projects/import",
    params(("organization_id" = String, Path, description = "Organization UUID")),
    request_body(content = Object, description = "`archive` (an exported file), `server_id` or `server_group_id`, and optional `passphrase`, `name`, `secrets`, `dry_run`", content_type = "application/json"),
    responses((status = 200, description = "Import preview or result")),
    tag = "projects"
)]
pub async fn import_project_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ProjectCreate>,
    Json(request): Json<ImportRequest>,
) -> Result<impl IntoResponse, AppError> {
    let dry_run = request.dry_run;
    let report = project_transfer::import(&state, &org.organization_id, &org.user, request).await?;
    if !dry_run && let Some(project_id) = &report.project_id {
        crate::handler::dashboard::invalidate_organization_dashboard(&state, &org.organization_id)
            .await;
        crate::git::repositories::audit_log::record(
            &state,
            &org.organization_id,
            &org.user,
            "project.imported",
            Some("project"),
            Some(project_id),
            Some(&report.project_name),
            None,
            None,
            None,
            None,
        )
        .await
        .ok();
    }
    Ok(ok(report))
}
