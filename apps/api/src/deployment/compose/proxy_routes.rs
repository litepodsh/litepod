use crate::{
    deployment::domains,
    dtos::{deployment::ComposeProxyRouteDto, response::AppError},
    state::state::SharedState,
};
use sqlx::Row;

fn row(row: &sqlx::sqlite::SqliteRow) -> Result<ComposeProxyRouteDto, AppError> {
    Ok(ComposeProxyRouteDto {
        domain_id: row.try_get(0)?,
        application_id: row.try_get(1)?,
        service: row.try_get(2)?,
        container_port: row.try_get::<i64, _>(3)? as u16,
    })
}
pub async fn list(
    state: &SharedState,
    application_id: &str,
) -> Result<Vec<ComposeProxyRouteDto>, AppError> {
    let conn = crate::git::repositories::db::get_conn(state).await;
    let rows = sqlx::query("SELECT domain_id, application_id, service, container_port FROM application_compose_proxy_routes WHERE application_id = ?1 ORDER BY domain_id").bind(application_id).fetch_all(&conn).await?;
    let mut out = Vec::new();
    for item in &rows {
        out.push(row(item)?);
    }
    Ok(out)
}
pub async fn upsert(
    state: &SharedState,
    application_id: &str,
    domain_id: &str,
    service: &str,
    container_port: u16,
) -> Result<ComposeProxyRouteDto, AppError> {
    if container_port == 0 {
        return Err(AppError::ValidationError(
            "Container port must be between 1 and 65535".into(),
        ));
    }
    let conn = crate::git::repositories::db::get_conn(state).await;
    let domain_exists = {
        let row =
            sqlx::query("SELECT 1 FROM application_domains WHERE id = ?1 AND application_id = ?2")
                .bind(domain_id)
                .bind(application_id)
                .fetch_optional(&conn)
                .await?;
        row.is_some()
    };
    if !domain_exists {
        return Err(AppError::ResourceNotFound);
    }
    crate::git::repositories::db::retry_on_stale_snapshot(|| async {
        save_on(&conn, application_id, domain_id, service, container_port).await
    })
    .await?;
    get(state, application_id, domain_id)
        .await?
        .ok_or(AppError::ResourceNotFound)
}

pub(crate) async fn get(
    state: &SharedState,
    application_id: &str,
    domain_id: &str,
) -> Result<Option<ComposeProxyRouteDto>, AppError> {
    sqlx::query("SELECT domain_id, application_id, service, container_port FROM application_compose_proxy_routes WHERE domain_id = ?1 AND application_id = ?2")
        .bind(domain_id).bind(application_id).fetch_optional(&state.db).await?.as_ref().map(row).transpose()
}

async fn save_on<'a>(
    conn: impl sqlx::Executor<'a, Database = sqlx::Sqlite>,
    application_id: &str,
    domain_id: &str,
    service: &str,
    container_port: u16,
) -> Result<(), AppError> {
    let now = crate::utils::now_ms();
    sqlx::query("INSERT INTO application_compose_proxy_routes (domain_id, application_id, service, container_port, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?5) ON CONFLICT(domain_id) DO UPDATE SET application_id = excluded.application_id, service = excluded.service, container_port = excluded.container_port, updated_at = excluded.updated_at")
        .bind(domain_id).bind(application_id).bind(service).bind(container_port as i64).bind(now)
        .execute(conn).await?;
    Ok(())
}

/// Validate before committing either row. An unconfigured domain would otherwise
/// briefly expose the default web service under the new hostname.
pub(crate) struct GitRouteChange<'a> {
    service: &'a str,
    port: u16,
    previous: Option<ComposeProxyRouteDto>,
    pub redeploy: bool,
}

impl<'a> GitRouteChange<'a> {
    pub async fn prepare(
        state: &SharedState,
        app: &str,
        id: &str,
        host: &str,
        port: i64,
        service: Option<&'a str>,
    ) -> Result<Option<Self>, AppError> {
        let Some(service) = service else {
            return Ok(None);
        };
        super::validate_service_name(service).map_err(AppError::ValidationError)?;
        if domains::is_local(host) {
            return Err(AppError::ValidationError(
                "Only public domains can select a Compose service".into(),
            ));
        }
        let port = u16::try_from(port)
            .ok()
            .filter(|port| *port > 0)
            .ok_or_else(|| AppError::ValidationError("Invalid Compose port".into()))?;
        let source = super::super::source::get(state, app).await?;
        if !source.is_git_compose() {
            return Err(AppError::ValidationError(
                "Expected a Git Compose application".into(),
            ));
        }
        let public = source.compose_public_service.as_deref() == Some(service);
        let catalog = super::super::git::compose::catalog(state, app, &source).await?;
        if !catalog.map_or(public, |catalog| {
            catalog.services.iter().any(|s| s.name == service)
        }) {
            return Err(AppError::ValidationError(format!(
                "Compose service '{service}' was not found"
            )));
        }
        let routes = list(state, app).await?;
        let local = domains::application_uses_local_caddy(state, app).await?;
        let public_port = source.container_port == Some(i64::from(port));
        if !local
            && ((!public && public_port)
                || routes
                    .iter()
                    .any(|r| r.service != service && r.container_port == port))
        {
            return Err(AppError::ValidationError(format!(
                "Remote Compose services cannot share container port {port}"
            )));
        }
        let routed = (public && (local || public_port))
            || routes
                .iter()
                .any(|r| r.service == service && (local || r.container_port == port));
        let previous = routes.into_iter().find(|r| r.domain_id == id);
        Ok(Some(Self {
            service,
            port,
            previous,
            redeploy: !routed,
        }))
    }

    pub async fn save(
        &self,
        tx: &mut sqlx::SqliteConnection,
        app: &str,
        id: &str,
    ) -> Result<(), AppError> {
        save_on(tx, app, id, self.service, self.port).await
    }

    pub async fn restore(
        &self,
        tx: &mut sqlx::SqliteConnection,
        app: &str,
        id: &str,
    ) -> Result<(), AppError> {
        if let Some(previous) = &self.previous {
            save_on(tx, app, id, &previous.service, previous.container_port).await?;
        } else {
            delete_by_domain(tx, app, id).await?;
        }
        Ok(())
    }
}

/// Stores a route and applies what can be applied without downtime.
///
/// The Caddy route is pushed immediately, like every other domain write. Joining
/// the shared proxy network cannot be done without recreating the container, so
/// a service that was not routed before only marks the deployment stale and the
/// UI asks for a redeploy.
pub async fn save(
    state: &SharedState,
    application_id: &str,
    domain_id: &str,
    service: &str,
    container_port: u16,
) -> Result<ComposeProxyRouteDto, AppError> {
    let already_routed = list(state, application_id)
        .await?
        .iter()
        .any(|route| route.service == service);
    let saved = upsert(state, application_id, domain_id, service, container_port).await?;

    let domain = domains::get(state, application_id, domain_id).await?;
    // Only the embedded Caddy dials container names. A remote application is
    // reconciled by `servers::ingress` after its deployment.
    if domains::application_uses_local_caddy(state, application_id).await?
        && let Some((container_name, container_port)) =
            domains::caddy_target(state, application_id, &domain).await?
    {
        domains::push_caddy_route(state, &domain, &container_name, container_port).await?;
    }
    if !already_routed
        || crate::deployment::compose::marker_routes::references_route(
            state,
            application_id,
            service,
            container_port,
        )
        .await?
    {
        domains::mark_stale(state, application_id, true).await?;
    }
    Ok(saved)
}

/// Drops a route and takes its Caddy route down with it, so the domain stops
/// answering instead of silently falling through to litepod's catch-all.
pub async fn remove(
    state: &SharedState,
    application_id: &str,
    domain_id: &str,
) -> Result<(), AppError> {
    let removed = get(state, application_id, domain_id).await?;
    delete_by_domain(&state.db, application_id, domain_id).await?;
    if removed.is_none() {
        return Ok(());
    }
    if let Ok(domain) = domains::get(state, application_id, domain_id).await {
        domains::remove_caddy_route(state, application_id, domain_id, &domain.host).await;
    }
    domains::mark_stale(state, application_id, true).await?;
    Ok(())
}

async fn delete_by_domain<'a>(
    conn: impl sqlx::Executor<'a, Database = sqlx::Sqlite>,
    application_id: &str,
    domain_id: &str,
) -> Result<(), AppError> {
    sqlx::query(
        "DELETE FROM application_compose_proxy_routes WHERE application_id = ?1 AND domain_id = ?2",
    )
    .bind(application_id)
    .bind(domain_id)
    .execute(conn)
    .await?;
    Ok(())
}
