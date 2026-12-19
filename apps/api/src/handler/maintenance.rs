use axum::{Extension, Json, extract::State};
use podman_api::Podman;
use serde::Deserialize;

use crate::{
    deployment::git::railpack::cache_name,
    dtos::response::{AppError, ok},
    notifications::event::CleanupSummary,
    security::middleware::auth::AuthUser,
    state::state::SharedState,
};

#[derive(Debug, Deserialize)]
pub struct PruneRequest {
    pub containers: Option<bool>,
    pub images: Option<bool>,
    pub volumes: Option<bool>,
    pub railpack_cache: Option<bool>,
}

async fn local_railpack_caches(
    state: &SharedState,
) -> Result<std::collections::HashMap<String, bool>, AppError> {
    let rows = sqlx::query_as::<_, (String, bool)>(
        "SELECT a.id, EXISTS (SELECT 1 FROM deployment_jobs j WHERE j.application_id = a.id
            AND j.status IN ('queued', 'building', 'deploying'))
          OR EXISTS (SELECT 1 FROM application_deployment_runs r WHERE r.application_id = a.id
            AND r.status IN ('queued', 'building', 'deploying'))
         FROM applications a WHERE a.server_id = 'local' OR a.build_server_id = 'local'",
    )
    .fetch_all(&state.db)
    .await
    .map_err(|e| AppError::DatabaseError(e.to_string()))?;
    Ok(rows
        .into_iter()
        .map(|(id, busy)| (cache_name(&id), busy))
        .collect())
}

async fn prune_railpack_cache(
    state: &SharedState,
    podman: &Podman,
    result: &mut CleanupSummary,
) -> Result<(), AppError> {
    let usage = podman
        .data_usage()
        .await
        .map_err(|e| AppError::InternalError(format!("Railpack cache inspection failed: {e}")))?;
    let caches = local_railpack_caches(state).await?;
    for volume in usage.volumes.unwrap_or_default() {
        let Some(name) = volume.volume_name else {
            continue;
        };
        let Some(&busy) = caches.get(&name) else {
            continue;
        };
        if busy || volume.links != Some(0) || state.data_volume.as_ref() == Some(&name) {
            result.railpack_cache_skipped += 1;
            continue;
        }
        // delete() refuses a newly attached volume. remove() would force removal.
        match podman.volumes().get(&name).delete().await {
            Ok(()) => {
                result.railpack_cache_freed += 1;
                result.railpack_cache_space += volume.size.unwrap_or_default().max(0);
            }
            Err(podman_api::Error::Fault { code, .. }) if code.as_u16() == 404 => {}
            Err(podman_api::Error::Fault { code, .. }) if code.as_u16() == 409 => {
                result.railpack_cache_skipped += 1;
            }
            Err(e) => {
                return Err(AppError::InternalError(format!(
                    "Railpack cache cleanup failed: {e}"
                )));
            }
        }
    }
    Ok(())
}

pub async fn delete_deployment_history_handler(
    State(state): State<SharedState>,
    Extension(user): Extension<AuthUser>,
) -> Result<impl axum::response::IntoResponse, AppError> {
    if !user.is_sysadmin {
        return Err(AppError::InsufficientPermissions);
    }
    let deleted = crate::deployment::history::delete_all_completed(&state).await?;
    let _ = crate::security::security_events::record(
        &state,
        None,
        &user,
        "maintenance.history_deleted",
        Some(&format!("{deleted:?}")),
    )
    .await;
    Ok(ok(deleted))
}

pub async fn prune_handler(
    State(state): State<SharedState>,
    Extension(user): Extension<AuthUser>,
    Json(request): Json<PruneRequest>,
) -> Result<impl axum::response::IntoResponse, AppError> {
    if !user.is_sysadmin {
        return Err(AppError::InsufficientPermissions);
    }

    let podman = Podman::new(&state.podman_socket)
        .map_err(|e| AppError::InternalError(format!("Podman unavailable: {e}")))?;

    let mut result = CleanupSummary::default();

    if request.railpack_cache.unwrap_or(false) {
        prune_railpack_cache(&state, &podman, &mut result).await?;
    }

    if request.containers.unwrap_or(false) {
        let report = podman
            .containers()
            .prune(&Default::default())
            .await
            .map_err(|e| AppError::InternalError(format!("Container prune failed: {e}")))?;
        result.containers_freed = report.len() as i64;
        result.containers_space = report.iter().map(|r| r.size.unwrap_or(0) as i64).sum();
    }

    if request.images.unwrap_or(false) {
        if let Some(report) = podman
            .images()
            .prune(&Default::default())
            .await
            .map_err(|e| AppError::InternalError(format!("Image prune failed: {e}")))?
        {
            result.images_freed = report.len() as i64;
            result.images_space = report.iter().map(|r| r.size.unwrap_or(0) as i64).sum();
        }
    }

    if request.volumes.unwrap_or(false) {
        let report = podman
            .volumes()
            .prune(&Default::default())
            .await
            .map_err(|e| AppError::InternalError(format!("Volume prune failed: {e}")))?;
        result.volumes_freed = report.len() as i64;
        result.volumes_space = report.iter().map(|r| r.size.unwrap_or(0) as i64).sum();
    }

    crate::notifications::notify_cleanup(
        &state,
        result.clone(),
        Some(crate::handler::common::actor_label(&user).as_str()),
    )
    .await;

    let _ = crate::security::security_events::record(
        &state,
        None,
        &user,
        "maintenance.pruned",
        Some(&format!(
            "containers:{}, images:{}, volumes:{}, railpack_cache:{}, railpack_removed:{}, railpack_skipped:{}",
            request.containers.unwrap_or(false),
            request.images.unwrap_or(false),
            request.volumes.unwrap_or(false),
            request.railpack_cache.unwrap_or(false),
            result.railpack_cache_freed,
            result.railpack_cache_skipped
        )),
    )
    .await;

    Ok(ok(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{auth_user, cleanup_database, seed_application, test_state};

    #[tokio::test]
    async fn railpack_cleanup_is_opt_in_and_requires_sysadmin() {
        let old: PruneRequest = serde_json::from_str(r#"{"volumes":true}"#).unwrap();
        assert!(!old.railpack_cache.unwrap_or(false));
        let (state, path) = test_state().await;
        let request = serde_json::from_str(r#"{"railpack_cache":true}"#).unwrap();
        let result =
            prune_handler(State(state), Extension(auth_user("editor")), Json(request)).await;
        assert!(matches!(result, Err(AppError::InsufficientPermissions)));
        cleanup_database(&path);
    }

    async fn local_app(state: &SharedState) -> String {
        let (_, _, app) = seed_application(state, "organization-a").await;
        sqlx::query("INSERT OR IGNORE INTO servers (id, kind, name, ingress_mode, state, created_at, updated_at) VALUES ('local', 'local', 'Local', 'central', 'ready', 1, 1)")
            .execute(&state.db).await.unwrap();
        let id = uuid::Uuid::now_v7().to_string();
        sqlx::query(
            "UPDATE applications SET id=?1, server_id='local', build_method='railpack' WHERE id=?2",
        )
        .bind(&id)
        .bind(app)
        .execute(&state.db)
        .await
        .unwrap();
        id
    }

    #[tokio::test]
    async fn local_cache_selection_protects_active_apps() {
        let (state, path) = test_state().await;
        let id = local_app(&state).await;
        seed_application(&state, "organization-b").await;
        let cache = cache_name(&id);
        let caches = local_railpack_caches(&state).await.unwrap();
        assert_eq!(caches.len(), 1);
        assert!(!caches[&cache]);
        crate::deployment::history::start(&state, &id, "git", "railpack", "manual", None, None)
            .await
            .unwrap();
        assert!(local_railpack_caches(&state).await.unwrap()[&cache]);
        cleanup_database(&path);
    }

    #[tokio::test]
    #[ignore = "requires a local PODMAN_SOCKET"]
    async fn railpack_prune_only_deletes_the_exact_idle_cache() {
        use podman_api::opts::VolumeCreateOpts;
        let podman = Podman::new(std::env::var("PODMAN_SOCKET").unwrap()).unwrap();
        let (state, path) = test_state().await;
        let id = local_app(&state).await;
        let cache = cache_name(&id);
        let run =
            crate::deployment::history::start(&state, &id, "git", "railpack", "manual", None, None)
                .await
                .unwrap();
        let other = format!("{cache}-other");
        for name in [&cache, &other] {
            podman
                .volumes()
                .create(&VolumeCreateOpts::builder().name(name).build())
                .await
                .unwrap();
        }
        let mut result = CleanupSummary::default();
        let outcome = async {
            prune_railpack_cache(&state, &podman, &mut result).await?;
            crate::deployment::history::finish(&state, &run, "succeeded", None).await?;
            prune_railpack_cache(&state, &podman, &mut result).await
        }
        .await;
        let deleted = podman.volumes().get(&cache).inspect().await.is_err();
        let preserved = podman.volumes().get(&other).inspect().await.is_ok();
        for name in [&cache, &other] {
            let _ = podman.volumes().get(name).delete().await;
        }
        cleanup_database(&path);
        outcome.unwrap();
        assert!(deleted && preserved);
        assert_eq!(result.railpack_cache_skipped, 1);
        assert_eq!(result.railpack_cache_freed, 1);
    }
}
