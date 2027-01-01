//! Runtime retention only. Never infer successful releases from Podman labels
//! or deployment history: either can include a failed readiness candidate.
use crate::{dtos::response::AppError, servers::runtime::ServerRuntime, state::state::SharedState};

pub async fn set(state: &SharedState, app: &str, keep: i32) -> Result<(), AppError> {
    if keep < -1 {
        return Err(AppError::ValidationError(
            "Expected -1 (all) or a nonnegative release count".into(),
        ));
    }
    let result = sqlx::query("UPDATE applications SET compose_retention = ?, updated_at = ? WHERE id = ? AND preview_of IS NULL AND (deploy_type = 'compose' OR (deploy_type = 'git' AND build_method = 'compose'))")
        .bind(keep).bind(crate::utils::now_ms()).bind(app).execute(&state.db).await?;
    if result.rows_affected() == 0 {
        return Err(AppError::ValidationError(
            "Retention requires a production Compose application".into(),
        ));
    }
    Ok(())
}

async fn expired(
    db: &sqlx::SqlitePool,
    app: &str,
    current: &str,
    previous: Option<&str>,
) -> Result<Vec<(i64, String)>, sqlx::Error> {
    let mut tx = db.begin().await?;
    let (server, keep): (String, i32) = sqlx::query_as("SELECT COALESCE(server_id,'local'), CASE WHEN preview_of IS NULL THEN compose_retention ELSE 0 END FROM applications WHERE id = ?")
        .bind(app).fetch_one(&mut *tx).await?;
    sqlx::query("DELETE FROM compose_previous_releases WHERE application_id = ? AND server_id = ? AND project = ?")
        .bind(app).bind(&server).bind(current).execute(&mut *tx).await?;
    if let Some(project) = previous.filter(|p| *p != current && !p.is_empty()) {
        sqlx::query("INSERT INTO compose_previous_releases(application_id, server_id, project) VALUES (?, ?, ?) ON CONFLICT DO NOTHING")
            .bind(app).bind(&server).bind(project).execute(&mut *tx).await?;
    }
    let mut rows = Vec::new();
    if keep >= 0 {
        rows = sqlx::query_as("SELECT id, project FROM compose_previous_releases WHERE application_id = ? AND server_id = ? ORDER BY id DESC LIMIT -1 OFFSET ?")
            .bind(app).bind(server).bind(keep).fetch_all(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(rows)
}

/// Only after a successful Compose switch. Cleanup cannot undo a cutover.
pub async fn after_promotion(
    state: &SharedState,
    app: &str,
    runtime: &ServerRuntime,
    current: &str,
    previous: Option<&str>,
) {
    let rows = match expired(&state.db, app, current, previous).await {
        Ok(rows) => rows,
        Err(error) => {
            tracing::warn!(%app, %error, "Could not reconcile Compose retention");
            return;
        }
    };
    for (id, project) in rows {
        if !super::compose_standalone::teardown_project(runtime, &project).await {
            // Keep the row for retry on the next successful promotion.
            continue;
        }
        if let Err(error) = sqlx::query("DELETE FROM compose_previous_releases WHERE id = ?")
            .bind(id)
            .execute(&state.db)
            .await
        {
            tracing::warn!(%app, %error, "Could not forget expired Compose release");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn compose_retention_tracks_only_superseded_projects_per_app() {
        let db = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::query(
            "CREATE TABLE applications(id TEXT PRIMARY KEY, server_id TEXT, preview_of TEXT)",
        )
        .execute(&db)
        .await
        .unwrap();
        sqlx::raw_sql(include_str!("../../migrations/0122_compose_retention.sql"))
            .execute(&db)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO applications VALUES ('app','local',NULL,-1), ('preview','local','app',-1)",
        )
        .execute(&db)
        .await
        .unwrap();
        for (old, new) in [("a", "b"), ("b", "c"), ("c", "d")] {
            assert!(
                expired(&db, "app", new, Some(old))
                    .await
                    .unwrap()
                    .is_empty()
            );
        }
        let preview = expired(&db, "preview", "y", Some("x")).await.unwrap();
        assert_eq!(preview[0].1, "x");
        sqlx::query("UPDATE applications SET compose_retention=2 WHERE id='app'")
            .execute(&db)
            .await
            .unwrap();
        let rows = expired(&db, "app", "d", Some("c")).await.unwrap();
        assert_eq!(rows, [(1, "a".into())]);
        sqlx::query("UPDATE applications SET compose_retention=0 WHERE id='app'")
            .execute(&db)
            .await
            .unwrap();
        let rows = expired(&db, "app", "a", Some("a")).await.unwrap();
        assert_eq!(rows, [(3, "c".into()), (2, "b".into())]);
    }
}
