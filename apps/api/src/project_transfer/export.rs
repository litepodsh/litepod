use sqlx::Row;

use super::archive::*;
use super::seal::Sealer;
use crate::deployment::compose::store::ComposeFileStore;
use crate::dtos::health_check::UpdateHealthCheckRequest;
use crate::dtos::response::AppError;
use crate::git::repositories::{db, project};
use crate::state::state::SharedState;
use crate::utils::security;

fn db_error(error: impl std::fmt::Display) -> AppError {
    AppError::DatabaseError(error.to_string())
}

/// Builds the portable file for one project. With a passphrase every secret is
/// sealed with it; without one, secrets are left out and only their names travel.
pub async fn export(
    state: &SharedState,
    organization_id: &str,
    project_id: &str,
    passphrase: Option<&str>,
) -> Result<ProjectArchive, AppError> {
    let (sealer, secrets) = match passphrase.filter(|p| !p.is_empty()) {
        Some(passphrase) => {
            let (sealer, salt, check) = Sealer::create(passphrase)?;
            (Some(sealer), Secrets::Encrypted { salt, check })
        }
        None => (None, Secrets::Placeholders),
    };
    let detail =
        crate::cqrs::queries::project::get_project(state, organization_id, project_id).await?;
    let mut environments = Vec::with_capacity(detail.environments.len());
    for environment in detail.environments {
        let mut applications = Vec::with_capacity(environment.applications.len());
        for application in environment.applications {
            applications.push(
                export_application(
                    state,
                    &application.id,
                    application.name,
                    application.description,
                    application.template_kind,
                    application.catalog_icon_url,
                    sealer.as_ref(),
                )
                .await?,
            );
        }
        environments.push(ArchivedEnvironment {
            name: environment.name,
            description: environment.description,
            is_production: environment.is_production,
            applications,
        });
    }
    Ok(ProjectArchive {
        format: FORMAT.into(),
        version: VERSION,
        exported_at: chrono::Utc::now().timestamp_millis(),
        edition: if state.is_cloud {
            "cloud"
        } else {
            "self_hosted"
        }
        .into(),
        secrets,
        project: ArchivedProject {
            name: detail.project.name,
            description: detail.project.description,
            environments,
        },
    })
}

/// Re-seals a value stored under the instance key, or drops it in placeholder mode.
fn reseal(sealer: Option<&Sealer>, encrypted: Option<String>) -> Result<Option<String>, AppError> {
    let (Some(sealer), Some(encrypted)) = (sealer, encrypted) else {
        return Ok(None);
    };
    let plain = security::decrypt_data(&encrypted, &security::get_encryption_key())
        .map_err(AppError::InternalError)?;
    sealer.seal(&plain).map(Some)
}

async fn export_application(
    state: &SharedState,
    application_id: &str,
    name: String,
    description: String,
    template_kind: Option<String>,
    catalog_icon_url: Option<String>,
    sealer: Option<&Sealer>,
) -> Result<ArchivedApplication, AppError> {
    let conn = db::get_conn(state).await;
    let config = crate::deployment::source::get(state, application_id).await?;
    let row = sqlx::query(
        "SELECT registry_username, registry_password_encrypted, git_credentials_username, git_credentials_password_encrypted, p.name, p.provider_type, p.host_url \
         FROM applications a LEFT JOIN git_providers p ON p.id = a.git_provider_id WHERE a.id = ?1",
    )
    .bind(application_id)
    .fetch_one(&conn)
    .await
    .map_err(db_error)?;
    let git_provider = match row.try_get::<Option<String>, _>(4).map_err(db_error)? {
        Some(provider_name) => Some(ArchivedGitProvider {
            name: provider_name,
            provider_type: row.try_get(5).map_err(db_error)?,
            host_url: row.try_get(6).map_err(db_error)?,
        }),
        None => None,
    };
    let source = ArchivedSource {
        deploy_type: config.deploy_type.clone(),
        build_method: config.build_method,
        git_url: config.git_url,
        git_branch: config.git_branch,
        git_provider,
        auto_deploy: config.auto_deploy,
        watch_paths: config.watch_paths,
        dockerfile_path: config.dockerfile_path,
        compose_file_path: config.compose_file_path,
        compose_public_service: config.compose_public_service,
        container_port: config.container_port,
        railpack_project_path: Some(config.railpack_project_path),
        railpack_start_command: config.railpack_start_command,
        image_url: config.image_url,
        restart_policy: Some(config.restart_policy),
        build_cpu_cores: config.build_cpu_cores,
        build_memory_mib: config.build_memory_mib,
        build_swap_mib: config.build_swap_mib,
        clean_build: config.clean_build,
        runtime_cpu_cores: config.runtime_cpu_cores,
        runtime_memory_mib: config.runtime_memory_mib,
        source_upload: config.source_upload,
        registry_username: row.try_get(0).map_err(db_error)?,
        registry_password: reseal(sealer, row.try_get(1).map_err(db_error)?)?,
        git_username: row.try_get(2).map_err(db_error)?,
        git_password: reseal(sealer, row.try_get(3).map_err(db_error)?)?,
    };

    let compose = if config.deploy_type == "compose" {
        let store = ComposeFileStore::new(&state.data_dir, application_id);
        Some(ArchivedCompose {
            content: store
                .read_content()
                .await
                .map_err(AppError::InternalError)?,
            port_mappings: store
                .read_port_mappings()
                .await
                .map_err(AppError::InternalError)?,
        })
    } else {
        None
    };

    let catalog = match project::get_catalog_base(state, application_id)
        .await
        .map_err(AppError::DatabaseError)?
    {
        Some(base) => {
            let (requires_https, url_persisted) = project::get_catalog_flags(state, application_id)
                .await
                .map_err(AppError::DatabaseError)?;
            Some(ArchivedCatalog {
                template_id: base.template_id,
                icon_url: catalog_icon_url,
                primary_port: project::get_catalog_primary_port(state, application_id)
                    .await
                    .map_err(AppError::DatabaseError)?,
                ports: project::get_catalog_ports(state, application_id)
                    .await
                    .map_err(AppError::DatabaseError)?,
                requires_https,
                url_persisted,
            })
        }
        None => None,
    };

    let mut variables = Vec::new();
    for scope in ["runtime", "build"] {
        for (name, value) in
            crate::deployment::decrypted_environment(state, application_id, scope).await?
        {
            variables.push(ArchivedVariable {
                scope: scope.into(),
                name,
                value: sealer.map(|sealer| sealer.seal(&value)).transpose()?,
            });
        }
    }

    // Generated hosts (sslip.io and the like) belong to this instance's address;
    // the destination generates its own on the first deploy.
    let domain_rows = sqlx::query(
        "SELECT host, port, https, https_redirect, is_primary, path, protocol FROM application_domains WHERE application_id = ?1 AND is_generated = 0 ORDER BY created_at",
    )
    .bind(application_id)
    .fetch_all(&conn)
    .await
    .map_err(db_error)?;
    let mut domains = Vec::with_capacity(domain_rows.len());
    for row in &domain_rows {
        domains.push(ArchivedDomain {
            host: row.try_get(0).map_err(db_error)?,
            port: row.try_get(1).map_err(db_error)?,
            https: row.try_get::<i64, _>(2).map_err(db_error)? != 0,
            https_redirect: row.try_get::<i64, _>(3).map_err(db_error)? != 0,
            is_primary: row.try_get::<i64, _>(4).map_err(db_error)? != 0,
            path: row.try_get(5).map_err(db_error)?,
            protocol: Some(row.try_get(6).map_err(db_error)?),
        });
    }

    let check = crate::health_checks::get(state, application_id).await?;
    let health_check = check.enabled.then(|| UpdateHealthCheckRequest {
        enabled: check.enabled,
        protocol: check.protocol,
        path: check.path,
        port: check.port,
        interval_seconds: check.interval_seconds,
        timeout_seconds: check.timeout_seconds,
        unhealthy_threshold: check.unhealthy_threshold,
        restart_on_unhealthy: check.restart_on_unhealthy,
    });

    let links = sqlx::query_scalar(
        "SELECT r.name FROM application_network_links l JOIN applications r ON r.id = l.resource_application_id WHERE l.application_id = ?1 AND r.maintenance_for IS NULL ORDER BY l.created_at",
    )
    .bind(application_id)
    .fetch_all(&conn)
    .await
    .map_err(db_error)?;

    Ok(ArchivedApplication {
        name,
        description,
        template_kind,
        source,
        catalog,
        compose,
        variables,
        domains,
        health_check,
        links,
    })
}
