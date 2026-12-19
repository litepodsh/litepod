//! Moves a single-server application to another server of its organization.
//!
//! The application keeps its id, so its environment variables, domains, build
//! settings, build server and deployment history all stay with it. A move
//! optionally copies the named volumes, points the application at the target,
//! deploys there and only then retires the source. Any failure puts the
//! application back on the source, which keeps serving throughout a config-only
//! move. Copying volumes stops the source first, so no write lands after the
//! copy; a failed move starts it again.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sqlx::Row;
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

use crate::{
    backup::stream::{feed_stdin, stdout_to},
    dtos::response::AppError,
    git::repositories::audit_log::AuditOutcome,
    security::middleware::org_scope::AppScope,
    servers::{model::IngressMode, repository, runtime::ServerRuntime},
    state::state::SharedState,
};

const TRANSFER_BUDGET: Duration = Duration::from_secs(1800);

#[derive(Debug, Deserialize)]
pub struct MoveApplicationRequest {
    pub server_id: String,
    #[serde(default)]
    pub copy_volumes: bool,
}

#[derive(Debug, Serialize)]
pub struct ApplicationMoveDto {
    pub id: String,
    pub source_server_id: String,
    pub source_server_name: Option<String>,
    pub target_server_id: String,
    pub target_server_name: Option<String>,
    pub copy_volumes: bool,
    /// `copying_volumes`, `deploying`, `retiring_source`, `succeeded` or `failed`.
    pub status: String,
    /// The deploy on the target, to follow its log.
    pub run_id: Option<String>,
    pub error: Option<String>,
    pub started_at: i64,
    pub finished_at: Option<i64>,
}

fn db(error: sqlx::Error) -> AppError {
    AppError::DatabaseError(error.to_string())
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// The application's latest move, finished or not.
pub async fn latest(
    state: &SharedState,
    application_id: &str,
) -> Result<Option<ApplicationMoveDto>, AppError> {
    let row = sqlx::query(
        "SELECT m.id, m.source_server_id, s.name, m.target_server_id, t.name, m.copy_volumes, m.status, m.run_id, m.error, m.started_at, m.finished_at \
         FROM application_moves m LEFT JOIN servers s ON s.id = m.source_server_id LEFT JOIN servers t ON t.id = m.target_server_id \
         WHERE m.application_id = ?1 ORDER BY m.started_at DESC, m.id DESC LIMIT 1",
    )
    .bind(application_id)
    .fetch_optional(&state.db)
    .await
    .map_err(db)?;
    row.map(|row| {
        Ok(ApplicationMoveDto {
            id: row.try_get(0).map_err(db)?,
            source_server_id: row.try_get(1).map_err(db)?,
            source_server_name: row.try_get(2).map_err(db)?,
            target_server_id: row.try_get(3).map_err(db)?,
            target_server_name: row.try_get(4).map_err(db)?,
            copy_volumes: row.try_get::<i64, _>(5).map_err(db)? != 0,
            status: row.try_get(6).map_err(db)?,
            run_id: row.try_get(7).map_err(db)?,
            error: row.try_get(8).map_err(db)?,
            started_at: row.try_get(9).map_err(db)?,
            finished_at: row.try_get(10).map_err(db)?,
        })
    })
    .transpose()
}

/// Validates the move and runs it in the background; the caller polls `latest`.
pub async fn start(
    state: &SharedState,
    app: &AppScope,
    request: &MoveApplicationRequest,
) -> Result<ApplicationMoveDto, AppError> {
    let (organization_id, application_id) =
        (app.organization_id.as_str(), app.application_id.as_str());
    let placement: Option<(Option<String>, Option<String>)> =
        sqlx::query_as("SELECT server_id, server_group_id FROM applications WHERE id = ?1")
            .bind(application_id)
            .fetch_optional(&state.db)
            .await
            .map_err(db)?;
    let (source, _) = placement.ok_or(AppError::ApplicationNotFound)?;
    let Some(source) = source else {
        return Err(AppError::ValidationError(
            "This application runs on every server of a group; change the group's members instead"
                .into(),
        ));
    };
    let target = request.server_id.trim();
    if target == source {
        return Err(AppError::ValidationError(
            "The application already runs on this server".into(),
        ));
    }
    // Same rules as placing a new application: ready, deployable, this organization's.
    crate::cqrs::commands::project::ready_deployment_server(state, organization_id, target).await?;
    let deploying: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM deployment_jobs WHERE application_id = ?1 AND status IN ('queued', 'building', 'deploying'))",
    )
    .bind(application_id)
    .fetch_one(&state.db)
    .await
    .map_err(db)?;
    if deploying {
        return Err(AppError::ResourceInUse(
            "Wait for the current deployment to finish before moving the application".into(),
        ));
    }

    let id = Uuid::now_v7().to_string();
    let status = if request.copy_volumes {
        "copying_volumes"
    } else {
        "deploying"
    };
    sqlx::query(
        "INSERT INTO application_moves (id, application_id, source_server_id, target_server_id, copy_volumes, status, created_by, started_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )
    .bind(&id)
    .bind(application_id)
    .bind(&source)
    .bind(target)
    .bind(i64::from(request.copy_volumes))
    .bind(status)
    .bind(&app.user.user_id)
    .bind(now_ms())
    .execute(&state.db)
    .await
    .map_err(|error| match error.as_database_error() {
        Some(error) if error.is_unique_violation() => {
            AppError::ResourceInUse("This application is already being moved".into())
        }
        _ => db(error),
    })?;

    let move_ = Move {
        id,
        application_id: application_id.to_owned(),
        source,
        target: target.to_owned(),
        copy_volumes: request.copy_volumes,
        app: app.clone(),
    };
    move_.audit(state, "application.move_started", None).await;
    let background = state.clone();
    tokio::spawn(async move { move_.run(&background).await });
    latest(state, application_id)
        .await?
        .ok_or(AppError::ResourceNotFound)
}

/// Boot: a move the restart cut short cannot be resumed safely, so it is
/// reported instead of guessed at.
// shortcut: no automatic repair; if moves get long enough for restarts to hit them, resume from `status`.
pub async fn fail_interrupted(state: &SharedState) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE application_moves SET status = 'failed', finished_at = ?1, error = 'Litepod restarted during the move. Check which server the application runs on before moving it again.' WHERE finished_at IS NULL",
    )
    .bind(now_ms())
    .execute(&state.db)
    .await
    .map_err(db)?;
    Ok(())
}

/// What ran on the source before the move, to retire it or put it back.
struct Snapshot {
    status: String,
    container_name: String,
    last_error: Option<String>,
    compose: bool,
    project: String,
}

struct Move {
    id: String,
    application_id: String,
    source: String,
    target: String,
    copy_volumes: bool,
    app: AppScope,
}

impl Move {
    async fn run(&self, state: &SharedState) {
        let outcome = self.relocate(state).await;
        if let Err(error) = &outcome {
            tracing::warn!(application_id = %self.application_id, %error, "application move failed");
        }
        let (status, error) = match outcome {
            Ok(()) => ("succeeded", None),
            Err(error) => ("failed", Some(error.to_string())),
        };
        let action = if error.is_none() {
            "application.moved"
        } else {
            "application.move_failed"
        };
        self.audit(state, action, error.as_deref()).await;
        let _ = sqlx::query(
            "UPDATE application_moves SET status = ?1, error = ?2, finished_at = ?3 WHERE id = ?4",
        )
        .bind(status)
        .bind(error)
        .bind(now_ms())
        .bind(&self.id)
        .execute(&state.db)
        .await;
    }

    async fn audit(&self, state: &SharedState, action: &str, error: Option<&str>) {
        let names: Vec<Option<String>> =
            sqlx::query_scalar("SELECT name FROM servers WHERE id IN (?1, ?2) ORDER BY id = ?2")
                .bind(&self.source)
                .bind(&self.target)
                .fetch_all(&state.db)
                .await
                .unwrap_or_default();
        let name = |index: usize| names.get(index).cloned().flatten().unwrap_or_default();
        let metadata = serde_json::json!({
            "from_server_id": self.source,
            "from_server": name(0),
            "to_server_id": self.target,
            "to_server": name(1),
            "copy_volumes": self.copy_volumes,
        })
        .to_string();
        let _ = crate::git::repositories::audit_log::record(
            state,
            &self.app.organization_id,
            &self.app.user,
            action,
            Some("application"),
            Some(&self.application_id),
            Some(&self.app.application_name),
            Some(&metadata),
            None,
            Some(if error.is_some() {
                AuditOutcome::Failure
            } else {
                AuditOutcome::Success
            }),
            error,
        )
        .await;
    }

    async fn set_status(&self, state: &SharedState, status: &str) {
        let _ = sqlx::query("UPDATE application_moves SET status = ?1 WHERE id = ?2")
            .bind(status)
            .bind(&self.id)
            .execute(&state.db)
            .await;
    }

    async fn relocate(&self, state: &SharedState) -> Result<(), AppError> {
        let snapshot = snapshot(state, &self.application_id).await?;
        if snapshot.status == "not_deployed" && !self.copy_volumes {
            // Nothing runs anywhere yet: the next deploy simply goes to the target.
            return set_server(state, &self.application_id, &self.target).await;
        }
        let source = ServerRuntime::for_server(state, &self.source).await?;
        let target = ServerRuntime::for_server(state, &self.target).await?;
        let running = snapshot.status == "running";
        let containers = source_containers(&source, &snapshot).await;
        let mut stopped = Vec::new();
        let mut copied = Vec::new();

        let moved = async {
            if self.copy_volumes {
                let volumes =
                    volume_names(state, &self.application_id, &source, &containers).await?;
                if running && !containers.is_empty() {
                    if !volumes.is_empty() {
                        source.prepare_volume_transfer().await?;
                        target.prepare_volume_transfer().await?;
                    }
                    podman(&source, &["stop", "--time", "30"], &containers).await?;
                    stopped.clone_from(&containers);
                }
                for volume in &volumes {
                    copied.push(volume.clone());
                    copy_volume(&source, &target, volume, &self.id).await?;
                }
            }
            set_server(state, &self.application_id, &self.target).await?;
            if running {
                self.set_status(state, "deploying").await;
                self.deploy(state).await?;
            }
            Ok::<_, AppError>(())
        }
        .await;
        if let Err(error) = moved {
            self.roll_back(state, &snapshot, &target, &source, &stopped, &copied)
                .await;
            return Err(error);
        }

        self.set_status(state, "retiring_source").await;
        self.retire_source(state, &snapshot, &source).await;
        Ok(())
    }

    /// Queues an ordinary deploy, now aimed at the target, and waits for it.
    async fn deploy(&self, state: &SharedState) -> Result<(), AppError> {
        let job = crate::deployment::enqueue_for_application(
            state,
            &self.application_id,
            "manual_deploy",
            Some(&self.app.user.user_id),
        )
        .await?;
        let _ = sqlx::query("UPDATE application_moves SET run_id = ?1 WHERE id = ?2")
            .bind(&job.run_id)
            .bind(&self.id)
            .execute(&state.db)
            .await;
        // shortcut: no timeout of its own; the queue fails a job stuck past 40 minutes.
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            let job = crate::deployment::queue::get(state, &job.id).await?;
            match job.status.as_str() {
                "succeeded" => return Ok(()),
                "failed" | "canceled" => {
                    return Err(AppError::ValidationError(format!(
                        "The deploy on the new server did not succeed: {}",
                        job.sanitized_error.unwrap_or_else(|| job.status.clone())
                    )));
                }
                _ => {}
            }
        }
    }

    /// The target is serving: remove the source's containers and every route
    /// or tunnel that still points at it.
    async fn retire_source(
        &self,
        state: &SharedState,
        snapshot: &Snapshot,
        source: &ServerRuntime,
    ) {
        remove_containers(source, snapshot).await;
        drop_endpoints(state, &self.application_id, &self.source).await;
        let (Ok(Some(from)), Ok(Some(to))) = (
            repository::get(state, &self.source).await,
            repository::get(state, &self.target).await,
        ) else {
            return;
        };
        if matches!(from.ingress_mode, IngressMode::PublicEdge) {
            // The application is no longer on this server, so the rebuild drops its routes.
            if let Err(error) = crate::servers::ingress::sync_server_routes(state, &from).await {
                tracing::warn!(server = %from.name, %error, "could not drop the moved application's routes");
            }
        }
        // Central Caddy serves the local server and private relays under the same
        // route id, so the target's deploy already replaced the route; only a
        // public-edge target leaves the central route behind.
        let central = |server: &repository::ServerRecord| {
            server.kind == "local" || matches!(server.ingress_mode, IngressMode::PrivateRelay)
        };
        if central(&from) && !central(&to) {
            remove_central_routes(state, &self.application_id).await;
        }
    }

    /// Puts the application back exactly where it was.
    async fn roll_back(
        &self,
        state: &SharedState,
        snapshot: &Snapshot,
        target: &ServerRuntime,
        source: &ServerRuntime,
        stopped: &[String],
        copied: &[String],
    ) {
        if let Err(error) = set_server(state, &self.application_id, &self.source).await {
            tracing::error!(application_id = %self.application_id, %error, "could not put a failed move back on its source server");
            return;
        }
        let _ = sqlx::query(
            "UPDATE application_deployments SET status = ?1, container_name = ?2, last_error = ?3, updated_at = ?4 WHERE application_id = ?5",
        )
        .bind(&snapshot.status)
        .bind(&snapshot.container_name)
        .bind(&snapshot.last_error)
        .bind(now_ms())
        .bind(&self.application_id)
        .execute(&state.db)
        .await;
        remove_containers(target, snapshot).await;
        drop_endpoints(state, &self.application_id, &self.target).await;
        for volume in copied {
            let _ = target
                .podman(&[
                    "volume".into(),
                    "rm".into(),
                    "--force".into(),
                    volume.into(),
                ])
                .await;
        }
        if !stopped.is_empty()
            && let Err(error) = podman(source, &["start"], stopped).await
        {
            tracing::error!(application_id = %self.application_id, %error, "could not start the source again after a failed move");
        }
        if let Ok(Some(to)) = repository::get(state, &self.target).await
            && matches!(to.ingress_mode, IngressMode::PublicEdge)
        {
            let _ = crate::servers::ingress::sync_server_routes(state, &to).await;
        }
        let restored = if source.is_remote() {
            crate::servers::ingress::sync_application(state, &self.application_id).await
        } else {
            crate::deployment::domains::reconcile_all_routes(state)
                .await
                .map(|_| ())
        };
        if let Err(error) = restored {
            tracing::warn!(application_id = %self.application_id, %error, "could not restore the source routes after a failed move");
        }
    }
}

async fn snapshot(state: &SharedState, application_id: &str) -> Result<Snapshot, AppError> {
    let row = sqlx::query(
        "SELECT status, container_name, last_error FROM application_deployments WHERE application_id = ?1",
    )
    .bind(application_id)
    .fetch_optional(&state.db)
    .await
    .map_err(db)?;
    let (status, container_name, last_error) = match row {
        Some(row) => (
            row.try_get(0).map_err(db)?,
            row.try_get(1).map_err(db)?,
            row.try_get(2).map_err(db)?,
        ),
        None => ("not_deployed".to_owned(), String::new(), None),
    };
    let source = crate::deployment::source::get(state, application_id).await?;
    let compose = source.deploy_type == "compose"
        || (source.deploy_type == "git" && source.build_method == "compose");
    let project = crate::deployment::rollout::active_project(state, application_id)
        .await
        .map_err(AppError::InternalError)?;
    Ok(Snapshot {
        status,
        container_name,
        last_error,
        compose,
        project,
    })
}

/// The application's containers on the source, running or not.
async fn source_containers(runtime: &ServerRuntime, snapshot: &Snapshot) -> Vec<String> {
    if !snapshot.compose {
        if snapshot.container_name.is_empty() {
            return Vec::new();
        }
        let exists = runtime
            .podman(&[
                "container".into(),
                "exists".into(),
                snapshot.container_name.clone().into(),
            ])
            .await
            .is_ok();
        return if exists {
            vec![snapshot.container_name.clone()]
        } else {
            Vec::new()
        };
    }
    crate::deployment::compose_standalone::project_containers(runtime, &snapshot.project).await
}

async fn podman(
    runtime: &ServerRuntime,
    command: &[&str],
    names: &[String],
) -> Result<(), AppError> {
    let mut args: Vec<OsString> = command.iter().map(OsString::from).collect();
    args.extend(names.iter().map(OsString::from));
    runtime.podman(&args).await.map(|_| ())
}

async fn remove_containers(runtime: &ServerRuntime, snapshot: &Snapshot) {
    if snapshot.compose {
        crate::deployment::compose_standalone::teardown_project(runtime, &snapshot.project).await;
    } else if !snapshot.container_name.is_empty() {
        let _ = podman(
            runtime,
            &["rm", "--force", "--ignore"],
            std::slice::from_ref(&snapshot.container_name),
        )
        .await;
    }
}

/// Named volumes the application's containers mount, plus its managed volumes
/// (which also covers a stopped application with no container left).
async fn volume_names(
    state: &SharedState,
    application_id: &str,
    runtime: &ServerRuntime,
    containers: &[String],
) -> Result<Vec<String>, AppError> {
    let mut names: BTreeSet<String> = sqlx::query_scalar(
        "SELECT podman_name FROM application_managed_volumes WHERE application_id = ?1",
    )
    .bind(application_id)
    .fetch_all(&state.db)
    .await
    .map_err(db)?
    .into_iter()
    .collect();
    if !containers.is_empty() {
        let mut args: Vec<OsString> = vec!["container".into(), "inspect".into()];
        args.extend(containers.iter().map(OsString::from));
        args.extend(["--format".into(), "json".into()]);
        let output = runtime.podman(&args).await?;
        names.extend(mounted_volumes(&output.stdout)?);
    }
    Ok(names.into_iter().collect())
}

/// Named volumes in `podman container inspect --format json` output. Anonymous
/// volumes (64 hex characters) are left out: a new container gets fresh ones on
/// every deploy anyway.
fn mounted_volumes(inspect_json: &str) -> Result<Vec<String>, AppError> {
    let containers: Vec<serde_json::Value> =
        serde_json::from_str(inspect_json).map_err(|error| {
            AppError::InternalError(format!("Podman returned invalid inspect JSON: {error}"))
        })?;
    Ok(containers
        .iter()
        .filter_map(|container| container["Mounts"].as_array())
        .flatten()
        .filter(|mount| mount["Type"] == "volume")
        .filter_map(|mount| mount["Name"].as_str())
        .filter(|name| !(name.len() == 64 && name.bytes().all(|byte| byte.is_ascii_hexdigit())))
        .map(str::to_owned)
        .collect())
}

/// Spool the source archive before replacing the volume on the target.
async fn copy_volume(
    source: &ServerRuntime,
    target: &ServerRuntime,
    name: &str,
    move_id: &str,
) -> Result<(), AppError> {
    let spool_error = |error: std::io::Error| {
        AppError::InternalError(format!(
            "Could not stage volume {name} on local disk: {error}"
        ))
    };
    let spool = std::env::temp_dir().join(format!("litepod-move-{move_id}-{name}.tar"));
    let copied = async {
        let mut file = tokio::fs::File::create(&spool).await.map_err(spool_error)?;
        let export = source.export_volume(name).await?;
        stdout_to(export, &mut file, TRANSFER_BUDGET, "Volume export").await?;
        file.flush().await.map_err(spool_error)?;
        // A copy left on the target by an earlier move must not mix with this one.
        if target
            .podman(&["volume".into(), "exists".into(), name.into()])
            .await
            .is_ok()
        {
            target
                .podman(&["volume".into(), "rm".into(), name.into()])
                .await?;
        }
        target
            .podman(&["volume".into(), "create".into(), name.into()])
            .await?;
        let mut file = tokio::fs::File::open(&spool).await.map_err(spool_error)?;
        let import = target.import_volume(name).await?;
        feed_stdin(import, &mut file, TRANSFER_BUDGET, "Volume import").await
    }
    .await;
    let _ = tokio::fs::remove_file(&spool).await;
    copied
        .map_err(|error| AppError::InternalError(format!("Could not copy volume {name}: {error}")))
}

async fn set_server(
    state: &SharedState,
    application_id: &str,
    server_id: &str,
) -> Result<(), AppError> {
    sqlx::query("UPDATE applications SET server_id = ?1, updated_at = ?2 WHERE id = ?3")
        .bind(server_id)
        .bind(now_ms())
        .bind(application_id)
        .execute(&state.db)
        .await
        .map_err(db)?;
    Ok(())
}

/// Loopback endpoints and private-relay tunnels the application held on `server_id`.
async fn drop_endpoints(state: &SharedState, application_id: &str, server_id: &str) {
    let _guard = crate::servers::ingress::lock_reconciliation().await;
    let relay_ports: Vec<i64> = sqlx::query_scalar(
        "SELECT relay_port FROM application_relay_endpoints WHERE application_id = ?1 AND server_id = ?2",
    )
    .bind(application_id)
    .bind(server_id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    for table in [
        "application_relay_endpoints",
        "application_runtime_endpoints",
    ] {
        let _ = sqlx::query(sqlx::AssertSqlSafe(format!(
            "DELETE FROM {table} WHERE application_id = ?1 AND server_id = ?2"
        )))
        .bind(application_id)
        .bind(server_id)
        .execute(&state.db)
        .await;
    }
    for port in relay_ports {
        crate::servers::ingress::remove_relay(port as u16).await;
    }
}

async fn remove_central_routes(state: &SharedState, application_id: &str) {
    let Ok(domains) = crate::deployment::domains::list(state, application_id).await else {
        return;
    };
    for domain in domains.into_iter().filter(|domain| !domain.is_local) {
        if let Err(error) = crate::deployment::remove_caddy_route_config(
            state,
            &crate::deployment::domains::route_id(&domain.id),
            &domain.host,
        )
        .await
        {
            tracing::warn!(host = %domain.host, %error, "could not remove the central route of a moved application");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{auth_user, cleanup_database, seed_application, test_state};

    fn scope(application_id: &str) -> AppScope {
        AppScope {
            organization_id: "organization-a".into(),
            project_id: "organization-a-project".into(),
            environment_id: "organization-a-environment".into(),
            application_id: application_id.into(),
            application_name: application_id.into(),
            user: auth_user("editor"),
            role_id: 1,
            permissions: Default::default(),
        }
    }

    fn request(server_id: &str) -> MoveApplicationRequest {
        MoveApplicationRequest {
            server_id: server_id.into(),
            copy_volumes: false,
        }
    }

    async fn insert_server(state: &SharedState, id: &str, organization_id: &str) {
        sqlx::query(
            "INSERT INTO servers (id, kind, name, organization_id, ingress_mode, state, ssh_host, ssh_port, ssh_user, created_at, updated_at) VALUES (?1, 'ssh', ?1, ?2, 'private_relay', 'ready', '198.51.100.2', 22, 'litepod', 0, 0)",
        )
        .bind(id)
        .bind(organization_id)
        .execute(&state.db)
        .await
        .unwrap();
    }

    async fn server_of(state: &SharedState, application_id: &str) -> Option<String> {
        sqlx::query_scalar("SELECT server_id FROM applications WHERE id = ?1")
            .bind(application_id)
            .fetch_one(&state.db)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn a_move_needs_another_ready_server_of_the_same_organization() {
        let (state, path) = test_state().await;
        let (project, environment, app) = seed_application(&state, "organization-a").await;
        seed_application(&state, "organization-b").await;
        let scope = scope(&app);
        for target in ["organization-a-server", "organization-b-server", "missing"] {
            assert!(
                start(&state, &scope, &request(target)).await.is_err(),
                "{target}"
            );
        }
        insert_server(&state, "organization-a-busy", "organization-a").await;
        sqlx::query("INSERT INTO application_deployment_runs (id, application_id, source_type, build_method, status, started_at, triggered_by) VALUES ('run', ?1, 'git', 'dockerfile', 'building', 0, 'manual_deploy')")
            .bind(&app)
            .execute(&state.db)
            .await
            .unwrap();
        sqlx::query("INSERT INTO deployment_jobs (id, application_id, project_id, environment_id, organization_id, source_type, source_snapshot, build_method, build_snapshot, status, queued_at, run_id) VALUES ('job', ?1, ?2, ?3, 'organization-a', 'git', '{}', 'dockerfile', '{}', 'building', 0, 'run')")
            .bind(&app)
            .bind(&project)
            .bind(&environment)
            .execute(&state.db)
            .await
            .unwrap();
        let busy = start(&state, &scope, &request("organization-a-busy"))
            .await
            .unwrap_err();
        assert!(matches!(busy, AppError::ResourceInUse(_)), "{busy}");
        assert_eq!(
            server_of(&state, &app).await.as_deref(),
            Some("organization-a-server")
        );
        drop(state);
        cleanup_database(&path);
    }

    #[tokio::test]
    async fn a_never_deployed_application_just_changes_server() {
        let (state, path) = test_state().await;
        let (_, _, app) = seed_application(&state, "organization-a").await;
        insert_server(&state, "organization-a-target", "organization-a").await;
        sqlx::query("UPDATE organizations SET audit_logs_enabled = 1")
            .execute(&state.db)
            .await
            .unwrap();
        let started = start(&state, &scope(&app), &request("organization-a-target"))
            .await
            .unwrap();
        assert_eq!(started.source_server_id, "organization-a-server");
        let mut finished = None;
        for _ in 0..50 {
            let latest = latest(&state, &app).await.unwrap().unwrap();
            if latest.finished_at.is_some() {
                finished = Some(latest);
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let finished = finished.expect("the move finishes");
        assert_eq!(finished.status, "succeeded", "{:?}", finished.error);
        assert_eq!(
            server_of(&state, &app).await.as_deref(),
            Some("organization-a-target")
        );
        let audited: Vec<String> =
            sqlx::query_scalar("SELECT action FROM audit_logs WHERE target_id = ?1 ORDER BY rowid")
                .bind(&app)
                .fetch_all(&state.db)
                .await
                .unwrap();
        assert_eq!(audited, ["application.move_started", "application.moved"]);
        drop(state);
        cleanup_database(&path);
    }

    #[tokio::test]
    async fn a_running_application_cannot_change_server_by_a_plain_update() {
        let (state, path) = test_state().await;
        let (project, environment, app) = seed_application(&state, "organization-a").await;
        insert_server(&state, "organization-a-target", "organization-a").await;
        sqlx::query("INSERT INTO application_deployments (application_id, status, container_name, hostname, updated_at) VALUES (?1, 'running', 'c', 'h', 0)")
            .bind(&app)
            .execute(&state.db)
            .await
            .unwrap();
        let error = crate::cqrs::commands::project::update_application(
            &state,
            "organization-a",
            &project,
            &environment,
            &app,
            &crate::dtos::project::UpdateApplicationRequest {
                name: None,
                description: None,
                icon_url: None,
                server_id: Some(Some("organization-a-target".into())),
                server_group_id: None,
            },
        )
        .await
        .unwrap_err();
        assert!(
            error.to_string().contains("Move to another server"),
            "{error}"
        );
        assert_eq!(
            server_of(&state, &app).await.as_deref(),
            Some("organization-a-server")
        );
        drop(state);
        cleanup_database(&path);
    }

    #[test]
    fn only_named_volumes_are_copied() {
        let inspect = format!(
            r#"[{{"Mounts":[{{"Type":"volume","Name":"litepod-managed-1"}},{{"Type":"bind","Source":"/srv"}},{{"Type":"volume","Name":"{}"}}]}},{{"Mounts":[{{"Type":"volume","Name":"app-x-compose_db"}}]}}]"#,
            "a".repeat(64)
        );
        assert_eq!(
            mounted_volumes(&inspect).unwrap(),
            ["litepod-managed-1", "app-x-compose_db"]
        );
    }
}
