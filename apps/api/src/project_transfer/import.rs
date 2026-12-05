use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use super::archive::*;
use super::seal::Sealer;
use crate::cqrs::commands::project as project_cmd;
use crate::deployment::compose::store::ComposeFileStore;
use crate::dtos::deployment::{CreateDomainRequest, UpdateSourceRequest};
use crate::dtos::project::{
    CreateApplicationRequest, CreateEnvironmentRequest, CreateProjectRequest,
};
use crate::dtos::response::AppError;
use crate::git::repositories::{db, project};
use crate::security::middleware::auth::AuthUser;
use crate::state::state::SharedState;
use crate::utils::security;

#[derive(Debug, Deserialize)]
pub struct ImportRequest {
    pub archive: ProjectArchive,
    /// Required when the file's secrets are encrypted.
    #[serde(default)]
    pub passphrase: Option<String>,
    /// Imports under another name, e.g. when the original one is taken.
    #[serde(default)]
    pub name: Option<String>,
    /// Where every imported application runs: exactly one of these two.
    #[serde(default)]
    pub server_id: Option<String>,
    #[serde(default)]
    pub server_group_id: Option<String>,
    /// Values for secrets exported as placeholders.
    #[serde(default)]
    pub secrets: Vec<SecretValue>,
    /// Only validate and report; create nothing.
    #[serde(default)]
    pub dry_run: bool,
}

#[derive(Debug, Deserialize)]
pub struct SecretValue {
    pub environment: String,
    pub application: String,
    pub scope: String,
    pub name: String,
    pub value: String,
}

#[derive(Debug, Serialize)]
pub struct ImportReport {
    pub dry_run: bool,
    pub project_id: Option<String>,
    pub project_name: String,
    pub environments: usize,
    pub applications: usize,
    /// Blocking: nothing is created while any remain.
    pub conflicts: Vec<String>,
    /// Pieces that will be skipped or need attention after the import.
    pub warnings: Vec<String>,
    /// Secrets that will be created empty, as `environment/application scope NAME`.
    pub pending_secrets: Vec<String>,
}

/// What the checks decided for each application, in archive order.
struct AppPlan {
    git_provider_id: Option<String>,
    skip_domains: HashSet<usize>,
}

fn db_error(error: impl std::fmt::Display) -> AppError {
    AppError::DatabaseError(error.to_string())
}

fn invalid(message: impl Into<String>) -> AppError {
    AppError::ValidationError(message.into())
}

/// Checks the file against this instance and, unless `dry_run` or a conflict
/// stops it, recreates the project. All or nothing: a failure part-way deletes
/// the half-built project again.
pub async fn import(
    state: &SharedState,
    organization_id: &str,
    user: &AuthUser,
    request: ImportRequest,
) -> Result<ImportReport, AppError> {
    let archive = &request.archive;
    validate_shape(archive)?;
    let sealer = match &archive.secrets {
        Secrets::Placeholders => None,
        Secrets::Encrypted { salt, check } => {
            let passphrase = request
                .passphrase
                .as_deref()
                .filter(|p| !p.is_empty())
                .ok_or_else(|| {
                    invalid("This file's secrets are encrypted: enter its passphrase")
                })?;
            Some(Sealer::open(passphrase, salt, check)?)
        }
    };
    let name = request
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or(archive.project.name.trim())
        .to_owned();

    let mut report = ImportReport {
        dry_run: request.dry_run,
        project_id: None,
        project_name: name.clone(),
        environments: archive.project.environments.len(),
        applications: archive
            .project
            .environments
            .iter()
            .map(|environment| environment.applications.len())
            .sum(),
        conflicts: Vec::new(),
        warnings: Vec::new(),
        pending_secrets: Vec::new(),
    };
    let plans = check(state, organization_id, user, &request, &name, &mut report).await?;
    if request.dry_run {
        return Ok(report);
    }
    if !report.conflicts.is_empty() {
        return Err(invalid(report.conflicts.join("; ")));
    }

    let created = project_cmd::create_project(
        state,
        organization_id,
        &CreateProjectRequest {
            name: name.clone(),
            description: Some(archive.project.description.clone()),
        },
    )
    .await?;
    match apply(
        state,
        organization_id,
        &created.id,
        &request,
        sealer.as_ref(),
        &plans,
        &mut report,
    )
    .await
    {
        Ok(()) => {
            report.project_id = Some(created.id);
            Ok(report)
        }
        Err(error) => {
            if let Err(cleanup) =
                project_cmd::delete_project(state, organization_id, &created.id).await
            {
                tracing::error!(project_id = %created.id, error = %cleanup, "could not remove a partly imported project");
            }
            Err(error)
        }
    }
}

/// Structural checks that do not depend on this instance; failing any of them
/// means the file is not one we wrote (or was edited by hand into nonsense).
fn validate_shape(archive: &ProjectArchive) -> Result<(), AppError> {
    if archive.format != FORMAT {
        return Err(invalid("This is not a Litepod project file"));
    }
    if archive.version != VERSION {
        return Err(invalid(format!(
            "This project file uses format version {}; this Litepod reads version {VERSION}",
            archive.version
        )));
    }
    if archive.project.name.trim().is_empty() {
        return Err(invalid("The project in this file has no name"));
    }
    let environments = &archive.project.environments;
    if environments.iter().filter(|e| e.is_production).count() > 1 {
        return Err(invalid("The file has more than one production environment"));
    }
    let mut environment_names = HashSet::new();
    for environment in environments {
        if !environment_names.insert(environment.name.trim()) {
            return Err(invalid(format!(
                "Environment {} appears twice in the file",
                environment.name
            )));
        }
        let mut application_names = HashSet::new();
        for application in &environment.applications {
            if !application_names.insert(application.name.trim()) {
                return Err(invalid(format!(
                    "Application {} appears twice in {}",
                    application.name, environment.name
                )));
            }
            for variable in &application.variables {
                if !matches!(variable.scope.as_str(), "runtime" | "build")
                    || !crate::deployment::is_environment_name(&variable.name)
                {
                    return Err(invalid(format!(
                        "{}/{} has an invalid variable {}",
                        environment.name, application.name, variable.name
                    )));
                }
            }
        }
    }
    Ok(())
}

async fn check(
    state: &SharedState,
    organization_id: &str,
    user: &AuthUser,
    request: &ImportRequest,
    name: &str,
    report: &mut ImportReport,
) -> Result<Vec<Vec<AppPlan>>, AppError> {
    let archive = &request.archive;
    let conn = db::get_conn(state).await;

    let taken: Option<i64> =
        sqlx::query_scalar("SELECT 1 FROM projects WHERE organization_id = ?1 AND name = ?2")
            .bind(organization_id)
            .bind(name)
            .fetch_optional(&conn)
            .await
            .map_err(db_error)?;
    if taken.is_some() {
        report.conflicts.push(format!(
            "A project named {name} already exists; import it under another name"
        ));
    }

    match (&request.server_id, &request.server_group_id) {
        (None, None) => report
            .conflicts
            .push("Choose the server or server group the applications will run on".into()),
        (server_id, group_id) => {
            if let Err(error) = project_cmd::resolve_placement(
                state,
                organization_id,
                server_id.as_deref(),
                group_id.as_deref(),
            )
            .await
            {
                report.conflicts.push(error.to_string());
            }
        }
    }

    let here = if state.is_cloud {
        "cloud"
    } else {
        "self_hosted"
    };
    if archive.edition != here {
        report.warnings.push(format!(
            "This file was exported from a {} instance; its Compose files and placement are checked against this one's rules",
            archive.edition.replace('_', "-")
        ));
    }

    let providers = sqlx::query(
        "SELECT id, name, provider_type, host_url FROM git_providers WHERE organization_id = ?1",
    )
    .bind(organization_id)
    .fetch_all(&conn)
    .await
    .map_err(db_error)?;
    let host_ports = ComposeFileStore::list_host_ports(state)
        .await
        .map_err(AppError::InternalError)?;
    let supplied: HashSet<(&str, &str, &str, &str)> = request
        .secrets
        .iter()
        .map(|s| {
            (
                s.environment.as_str(),
                s.application.as_str(),
                s.scope.as_str(),
                s.name.as_str(),
            )
        })
        .collect();

    let mut plans = Vec::with_capacity(archive.project.environments.len());
    for environment in &archive.project.environments {
        let names: HashSet<&str> = environment
            .applications
            .iter()
            .map(|a| a.name.as_str())
            .collect();
        let mut environment_plans = Vec::with_capacity(environment.applications.len());
        for application in &environment.applications {
            let label = format!("{}/{}", environment.name, application.name);
            let source = &application.source;

            if let Some(compose) = &application.compose {
                if !compose.content.trim().is_empty() {
                    let valid = serde_yaml::from_str::<serde_yaml::Value>(&compose.content)
                        .map_err(|error| format!("Invalid YAML: {error}"))
                        .and_then(|_| {
                            crate::deployment::compose::validate_tenant_compose(
                                &compose.content,
                                user.is_sysadmin,
                            )
                        });
                    if let Err(error) = valid {
                        report.conflicts.push(format!("{label}: {error}"));
                    }
                }
                for mapping in &compose.port_mappings {
                    if host_ports.contains(&mapping.host_port) {
                        report.conflicts.push(format!(
                            "{label}: host port {} is already published by another application",
                            mapping.host_port
                        ));
                    }
                }
            }

            let mut git_provider_id = None;
            if let Some(wanted) = &source.git_provider {
                let wanted_host = crate::git::git_providers::effective_host_url(
                    &wanted.provider_type,
                    &wanted.host_url,
                )
                .ok();
                let mut matches = providers.iter().filter(|row| {
                    let kind: String = row.get(2);
                    let host: String = row.get(3);
                    kind == wanted.provider_type
                        && crate::git::git_providers::effective_host_url(&kind, &host).ok()
                            == wanted_host
                });
                let all: Vec<_> = matches.by_ref().collect();
                let chosen = all
                    .iter()
                    .find(|row| row.get::<String, _>(1) == wanted.name)
                    .or(all.first());
                match chosen {
                    Some(row) => git_provider_id = Some(row.get::<String, _>(0)),
                    None => report.warnings.push(format!(
                        "{label}: no {} Git provider here; it will clone {} without one (private repositories need the provider re-linked{})",
                        wanted.provider_type,
                        source.git_url.as_deref().unwrap_or("its repository"),
                        if source.auto_deploy { ", auto-deploy stays off" } else { "" }
                    )),
                }
            }
            if source.git_username.is_some() && source.git_password.is_none() {
                report.warnings.push(format!(
                    "{label}: repository credentials were not included; enter them again"
                ));
            }
            if source.registry_username.is_some() && source.registry_password.is_none() {
                report.warnings.push(format!(
                    "{label}: registry credentials were not included; enter them again"
                ));
            }
            if source.source_upload {
                report.warnings.push(format!(
                    "{label}: its source was an uploaded ZIP; upload it again"
                ));
            } else if source.deploy_type == "static" {
                report.warnings.push(format!(
                    "{label}: static site files are not in the file; upload them again"
                ));
            }

            let mut skip_domains = HashSet::new();
            for (index, domain) in application.domains.iter().enumerate() {
                let used: Option<i64> = sqlx::query_scalar(
                    "SELECT 1 FROM application_domains WHERE host = ?1 AND port = ?2 AND COALESCE(path, '') = COALESCE(?3, '')",
                )
                .bind(domain.host.trim().to_ascii_lowercase())
                .bind(domain.port)
                .bind(&domain.path)
                .fetch_optional(&conn)
                .await
                .map_err(db_error)?;
                if used.is_some() {
                    skip_domains.insert(index);
                    report.warnings.push(format!(
                        "{label}: domain {} is already in use here and will be skipped",
                        domain.host
                    ));
                }
            }

            for variable in application.variables.iter().filter(|v| v.value.is_none()) {
                let key = (
                    environment.name.as_str(),
                    application.name.as_str(),
                    variable.scope.as_str(),
                    variable.name.as_str(),
                );
                if !supplied.contains(&key) {
                    report
                        .pending_secrets
                        .push(format!("{label} {} {}", variable.scope, variable.name));
                }
            }

            for link in &application.links {
                if !names.contains(link.as_str()) {
                    report.warnings.push(format!(
                        "{label}: linked database {link} is not in the file; the link is skipped"
                    ));
                }
            }

            environment_plans.push(AppPlan {
                git_provider_id,
                skip_domains,
            });
        }
        plans.push(environment_plans);
    }
    Ok(plans)
}

async fn apply(
    state: &SharedState,
    organization_id: &str,
    project_id: &str,
    request: &ImportRequest,
    sealer: Option<&Sealer>,
    plans: &[Vec<AppPlan>],
    report: &mut ImportReport,
) -> Result<(), AppError> {
    let supplied: HashMap<(&str, &str, &str, &str), &str> = request
        .secrets
        .iter()
        .map(|s| {
            (
                (
                    s.environment.as_str(),
                    s.application.as_str(),
                    s.scope.as_str(),
                    s.name.as_str(),
                ),
                s.value.as_str(),
            )
        })
        .collect();
    let production = project::list_environments(state, organization_id, project_id)
        .await
        .map_err(AppError::DatabaseError)?
        .into_iter()
        .find(|environment| environment.is_production)
        .ok_or(AppError::EnvironmentNotFound)?;

    for (environment, plans) in request.archive.project.environments.iter().zip(plans) {
        let environment_id = if environment.is_production {
            production.id.clone()
        } else {
            project_cmd::create_environment(
                state,
                organization_id,
                project_id,
                &CreateEnvironmentRequest {
                    name: environment.name.clone(),
                    description: Some(environment.description.clone()),
                },
            )
            .await?
            .id
        };

        let mut created: HashMap<&str, String> = HashMap::new();
        for (application, plan) in environment.applications.iter().zip(plans) {
            let label = format!("{}/{}", environment.name, application.name);
            let application_id = Uuid::now_v7().to_string();
            project_cmd::create_application_with_id(
                state,
                organization_id,
                project_id,
                &environment_id,
                &application_id,
                application.template_kind.as_deref(),
                &CreateApplicationRequest {
                    name: application.name.clone(),
                    description: Some(application.description.clone()),
                    server_id: request.server_id.clone(),
                    server_group_id: request.server_group_id.clone(),
                },
            )
            .await
            .map_err(|error| invalid(format!("{label}: {error}")))?;
            created.insert(application.name.as_str(), application_id.clone());

            let unseal = |value: &Option<String>| -> Result<Option<String>, AppError> {
                match (sealer, value) {
                    (Some(sealer), Some(value)) => sealer.unseal(value).map(Some),
                    _ => Ok(None),
                }
            };
            let variables = application
                .variables
                .iter()
                .map(|variable| {
                    let value = match unseal(&variable.value)? {
                        Some(value) => value,
                        None => supplied
                            .get(&(
                                environment.name.as_str(),
                                application.name.as_str(),
                                variable.scope.as_str(),
                                variable.name.as_str(),
                            ))
                            .map(|value| value.to_string())
                            .unwrap_or_default(),
                    };
                    Ok((variable.scope.as_str(), variable.name.clone(), value))
                })
                .collect::<Result<Vec<_>, AppError>>()?;
            let source = &application.source;
            let registry_password = unseal(&source.registry_password)?;
            let git_password = unseal(&source.git_password)?;
            let git_provider_id = plan.git_provider_id.clone();
            let plan_domains = &plan.skip_domains;

            async {
                if let Some(catalog) = &application.catalog {
                    let conn = db::get_conn(state).await;
                    project::set_catalog_metadata(
                        &conn,
                        &application_id,
                        &catalog.template_id,
                        catalog.icon_url.as_deref(),
                        catalog.primary_port,
                        chrono::Utc::now().timestamp_millis(),
                    )
                    .await
                    .map_err(AppError::DatabaseError)?;
                    project::set_catalog_ports(
                        &conn,
                        &application_id,
                        &catalog.ports,
                        catalog.requires_https,
                        catalog.url_persisted,
                    )
                    .await
                    .map_err(AppError::DatabaseError)?;
                }

                if let Some(compose) = &application.compose {
                    let store = ComposeFileStore::new(&state.data_dir, &application_id);
                    store
                        .write_content(&compose.content)
                        .await
                        .map_err(AppError::ValidationError)?;
                    store
                        .write_port_mappings(&compose.port_mappings)
                        .await
                        .map_err(AppError::ValidationError)?;
                }

                // An app whose source was never set up has nothing to save, and
                // `save` would reject it for the missing repository.
                let unconfigured = source.deploy_type == "git"
                    && source.git_url.as_deref().unwrap_or("").trim().is_empty();
                if !source.source_upload && !unconfigured {
                    let has_provider = git_provider_id.is_some();
                    crate::deployment::source::save(
                        state,
                        &application_id,
                        UpdateSourceRequest {
                            deploy_type: source.deploy_type.clone(),
                            build_method: source.build_method.clone(),
                            git_provider_id,
                            git_url: source.git_url.clone(),
                            git_branch: source.git_branch.clone(),
                            auto_deploy: Some(source.auto_deploy && has_provider),
                            watch_paths: source.watch_paths.clone(),
                            dockerfile_path: source.dockerfile_path.clone(),
                            compose_file_path: source.compose_file_path.clone(),
                            compose_public_service: source.compose_public_service.clone(),
                            container_port: source.container_port,
                            railpack_project_path: source.railpack_project_path.clone(),
                            railpack_start_command: source.railpack_start_command.clone(),
                            image_url: source.image_url.clone(),
                            registry_username: source.registry_username.clone(),
                            registry_password,
                            restart_policy: source.restart_policy.clone(),
                            build_cpu_cores: source.build_cpu_cores,
                            build_memory_mib: source.build_memory_mib,
                            build_swap_mib: source.build_swap_mib,
                        },
                    )
                    .await?;
                    // `save` only takes credentials pasted into the URL; set them
                    // directly rather than rebuilding a URL around the password.
                    if let (false, Some(username), Some(password)) =
                        (has_provider, &source.git_username, &git_password)
                    {
                        let encrypted =
                            security::encrypt_data(password, &security::get_encryption_key())
                                .map_err(AppError::InternalError)?;
                        let conn = db::get_conn(state).await;
                        sqlx::query(
                            "UPDATE applications SET git_credentials_username = ?1, git_credentials_password_encrypted = ?2 WHERE id = ?3",
                        )
                        .bind(username)
                        .bind(encrypted)
                        .bind(&application_id)
                        .execute(&conn)
                        .await
                        .map_err(db_error)?;
                    }
                    if source.deploy_type == "git" && source.build_method == "railpack" {
                        crate::deployment::source::set_clean_build(state, &application_id, source.clean_build).await?;
                    }
                }
                if source.runtime_cpu_cores.is_some() || source.runtime_memory_mib.is_some() {
                    crate::deployment::source::set_runtime_limits(
                        state,
                        &application_id,
                        source.runtime_cpu_cores,
                        source.runtime_memory_mib,
                    )
                    .await?;
                }

                for scope in ["runtime", "build"] {
                    let pairs: Vec<(String, String)> = variables
                        .iter()
                        .filter(|(variable_scope, _, _)| *variable_scope == scope)
                        .map(|(_, name, value)| (name.clone(), value.clone()))
                        .collect();
                    if !pairs.is_empty() {
                        crate::deployment::save_environment_once(state, &application_id, scope, &pairs)
                            .await?;
                    }
                }

                if let Some(health_check) = &application.health_check {
                    crate::health_checks::upsert(state, &application_id, health_check).await?;
                }
                Ok::<(), AppError>(())
            }
            .await
            .map_err(|error| invalid(format!("{label}: {error}")))?;

            // A domain that cannot be routed here (wrong ingress, reserved host)
            // should not sink the whole import; it is reported and left out.
            for (index, domain) in application.domains.iter().enumerate() {
                if plan_domains.contains(&index) {
                    continue;
                }
                let result = crate::deployment::domains::create(
                    state,
                    &application_id,
                    CreateDomainRequest {
                        certificate: Default::default(),
                        host: domain.host.clone(),
                        port: domain.port,
                        https: Some(domain.https),
                        https_redirect: Some(domain.https_redirect),
                        is_primary: Some(domain.is_primary),
                        path: domain.path.clone(),
                        server_id: None,
                        protocol: domain.protocol.clone(),
                    },
                )
                .await;
                if let Err(error) = result {
                    report.warnings.push(format!(
                        "{label}: domain {} was skipped: {error}",
                        domain.host
                    ));
                }
            }
        }

        for application in &environment.applications {
            for link in &application.links {
                let (Some(from), Some(to)) = (
                    created.get(application.name.as_str()),
                    created.get(link.as_str()),
                ) else {
                    continue;
                };
                if let Err(error) =
                    crate::deployment::resource_networks::attach(state, from, to).await
                {
                    report.warnings.push(format!(
                        "{}/{}: link to {link} was skipped: {error}",
                        environment.name, application.name
                    ));
                }
            }
        }
    }
    Ok(())
}
