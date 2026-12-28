//! Refuses a Compose save that claims a host port something else already holds.
//!
//! A redeploy with fixed host ports stops the running release before it starts
//! the new one, so finding the collision at deploy time leaves the app down.

use sqlx::Row;

use crate::{
    deployment::{
        compose::{
            catalog::{DirectExposure, OccupiedPort, PortSpan, catalog_from_yaml, conflicts},
            store::{ComposeFileStore, PortMapping},
        },
        domains,
        runtime_endpoints::{REMOTE_PORT_MAX, REMOTE_PORT_MIN},
    },
    dtos::response::AppError,
    servers::{groups, model::IngressMode, repository::ServerRecord, reverse_ssh},
    state::state::SharedState,
};

/// Checks only what this save adds: an app that already runs with a port must
/// stay editable. Content that does not parse is left to the caller's own checks.
pub async fn reject_new(
    state: &SharedState,
    application_id: &str,
    content: &str,
    mappings: &[PortMapping],
) -> Result<(), AppError> {
    let Some(after) = exposures(content, mappings) else {
        return Ok(());
    };
    let before = saved(state, application_id).await;
    let is_new = |exposure: &DirectExposure| !before.contains(exposure);
    let added: Vec<_> = after.iter().filter(|e| is_new(e)).cloned().collect();
    if added.is_empty() {
        return Ok(());
    }

    let mut errors = Vec::new();
    for (index, left) in after.iter().enumerate() {
        for right in &after[index + 1..] {
            if (is_new(left) || is_new(right))
                && left.overlaps(right.host_ip.as_deref(), &right.published, &right.protocol)
            {
                errors.push(format!(
                    "{} is published more than once in this application",
                    left.label()
                ));
            }
        }
    }

    let organization_id = organization_of(state, application_id).await?;
    for server in groups::resolve_target_servers(state, application_id).await? {
        let occupied = occupied(state, &server, application_id, &organization_id).await?;
        errors.extend(conflicts(&added, &occupied));
    }
    if errors.is_empty() {
        return Ok(());
    }
    errors.sort();
    errors.dedup();
    Err(AppError::ValidationError(format!(
        "{}. Choose another host port.",
        errors.join("; ")
    )))
}

/// Every host port the file and the Ports section claim; `None` for a file that
/// cannot be read.
fn exposures(content: &str, mappings: &[PortMapping]) -> Option<Vec<DirectExposure>> {
    let single = |port| PortSpan {
        start: port,
        end: port,
    };
    let mut found: Vec<_> = mappings
        .iter()
        .map(|mapping| DirectExposure {
            service: mapping.service.clone(),
            host_ip: None,
            published: single(mapping.host_port),
            target: single(mapping.container_port),
            protocol: mapping.protocol.clone(),
            legacy: false,
        })
        .collect();
    if content.trim().is_empty() {
        return Some(found);
    }
    for service in catalog_from_yaml(content, false).ok()?.services {
        if !service.host_network {
            found.extend(service.direct_exposures);
            continue;
        }
        // Host networking ignores `ports:` and binds what the service listens on.
        for port in service.suggested_internal_ports {
            for protocol in ["tcp", "udp"] {
                found.push(DirectExposure {
                    service: service.name.clone(),
                    host_ip: None,
                    published: single(port),
                    target: single(port),
                    protocol: protocol.into(),
                    legacy: false,
                });
            }
        }
    }
    Some(found)
}

/// Unreadable files claim nothing here, so one broken app cannot block the rest.
async fn saved(state: &SharedState, application_id: &str) -> Vec<DirectExposure> {
    let store = ComposeFileStore::new(&state.data_dir, application_id);
    let content = store.read_content().await.unwrap_or_default();
    let mappings = store.read_port_mappings().await.unwrap_or_default();
    exposures(&content, &mappings)
        .or_else(|| exposures("", &mappings))
        .unwrap_or_default()
}

async fn organization_of(state: &SharedState, application_id: &str) -> Result<String, AppError> {
    let conn = crate::git::repositories::db::get_conn(state).await;
    Ok(sqlx::query_scalar(
        "SELECT p.organization_id FROM applications a
         INNER JOIN environments e ON e.id = a.environment_id
         INNER JOIN projects p ON p.id = e.project_id
         WHERE a.id = ?1",
    )
    .bind(application_id)
    .fetch_one(&conn)
    .await?)
}

async fn occupied(
    state: &SharedState,
    server: &ServerRecord,
    application_id: &str,
    organization_id: &str,
) -> Result<Vec<OccupiedPort>, AppError> {
    let mut occupied = infrastructure(state, server);
    let conn = crate::git::repositories::db::get_conn(state).await;

    // Across organizations on purpose: the shared local server has one set of ports.
    let rows = sqlx::query(
        "SELECT a.id, a.name, p.organization_id FROM applications a
         INNER JOIN environments e ON e.id = a.environment_id
         INNER JOIN projects p ON p.id = e.project_id
         WHERE a.id != ?2 AND a.maintenance_for IS NULL AND (a.server_id = ?1
            OR a.server_group_id IN (SELECT group_id FROM server_group_members WHERE server_id = ?1))",
    )
    .bind(&server.id)
    .bind(application_id)
    .fetch_all(&conn)
    .await?;
    for row in &rows {
        let owner = owner(row, organization_id)?;
        let id: String = row.try_get(0)?;
        for exposure in saved(state, &id).await {
            occupied.push(OccupiedPort {
                owner: owner.clone(),
                host_ip: exposure.host_ip,
                published: exposure.published,
                protocol: exposure.protocol,
            });
        }
    }

    if server.kind == "local" {
        let rows = sqlx::query(
            "SELECT a.id, a.name, p.organization_id, d.host, d.port FROM application_domains d
             INNER JOIN applications a ON a.id = d.application_id
             INNER JOIN environments e ON e.id = a.environment_id
             INNER JOIN projects p ON p.id = e.project_id
             WHERE a.id != ?2 AND a.server_id = ?1 AND a.maintenance_for IS NULL",
        )
        .bind(&server.id)
        .bind(application_id)
        .fetch_all(&conn)
        .await?;
        for row in &rows {
            let Ok(port) = u16::try_from(row.try_get::<i64, _>(4)?) else {
                continue;
            };
            if domains::is_local(row.try_get(3)?) {
                occupied.push(claim(owner(row, organization_id)?, port, port, "tcp"));
            }
        }
    }
    Ok(occupied)
}

/// Names the app only to its own organization.
fn owner(row: &sqlx::sqlite::SqliteRow, organization_id: &str) -> Result<String, AppError> {
    Ok(if row.try_get::<&str, _>(2)? == organization_id {
        format!("\"{}\"", row.try_get::<&str, _>(1)?)
    } else {
        "another application on this server".into()
    })
}

fn claim(owner: String, start: u16, end: u16, protocol: &str) -> OccupiedPort {
    OccupiedPort {
        owner,
        host_ip: None,
        published: PortSpan { start, end },
        protocol: protocol.into(),
    }
}

/// Ports Litepod itself needs on this server. A remote without its own Caddy
/// leaves 80 and 443 free for applications.
fn infrastructure(state: &SharedState, server: &ServerRecord) -> Vec<OccupiedPort> {
    let litepod = |start, end, protocol| claim("Litepod".into(), start, end, protocol);
    let mut claims = Vec::new();
    let reserved: Vec<u16> = if server.kind == "local" {
        claims.extend(reverse_ssh::port().map(|port| litepod(port, port, "tcp")));
        state
            .reserved_ports
            .iter()
            .filter_map(|port| u16::try_from(*port).ok())
            .collect()
    } else {
        claims.push(litepod(
            REMOTE_PORT_MIN as u16,
            REMOTE_PORT_MAX as u16,
            "tcp",
        ));
        match server.ingress_mode {
            IngressMode::PublicEdge => vec![80, 443],
            _ => Vec::new(),
        }
    };
    for port in reserved {
        claims.push(litepod(port, port, "tcp"));
        claims.push(litepod(port, port, "udp"));
    }
    claims
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{seed_application, test_state_with_network};

    fn udp(host_port: u16) -> PortMapping {
        PortMapping {
            service: "web".into(),
            host_port,
            container_port: 3478,
            protocol: "udp".into(),
        }
    }

    fn compose(port: &str) -> String {
        format!("services:\n  web:\n    image: x\n    ports: [\"{port}\"]\n")
    }

    async fn message(state: &SharedState, content: &str, mappings: &[PortMapping]) -> String {
        match reject_new(state, "organization-a-app", content, mappings).await {
            Ok(()) => String::new(),
            Err(AppError::ValidationError(message)) => message,
            Err(error) => panic!("unexpected error: {error}"),
        }
    }

    #[tokio::test]
    async fn refuses_only_new_ports_that_are_taken_on_the_same_server() {
        let dir = std::env::temp_dir().join(format!("litepod-ports-{}", uuid::Uuid::now_v7()));
        let (state, path) = test_state_with_network("", dir.clone()).await;
        let (_, environment, _) = seed_application(&state, "organization-a").await;
        seed_application(&state, "organization-b").await;
        sqlx::query("INSERT INTO applications (id, environment_id, name, server_id, created_at, updated_at) VALUES ('chat', ?1, 'chat', 'organization-a-server', 0, 0)")
            .bind(&environment)
            .execute(&state.db)
            .await
            .unwrap();
        let chat = ComposeFileStore::new(&dir, "chat");
        chat.write_content(&compose("5222:5222")).await.unwrap();
        chat.write_port_mappings(&[udp(3478)]).await.unwrap();

        // The file, the Ports section and ranges all count; the protocol matters.
        assert!(
            message(&state, &compose("5222:80"), &[])
                .await
                .contains("TCP 5222 is already used by \"chat\"")
        );
        assert!(
            message(&state, &compose("5220-5230:5220-5230"), &[])
                .await
                .contains("\"chat\"")
        );
        assert!(message(&state, "", &[udp(3478)]).await.contains("UDP 3478"));
        assert_eq!(message(&state, &compose("5222:80/udp"), &[]).await, "");
        assert_eq!(message(&state, &compose("5223:80"), &[]).await, "");
        assert!(
            message(&state, &compose("3479:80/udp"), &[udp(3479)])
                .await
                .contains("more than once")
        );
        assert!(
            message(&state, &compose("42010:80"), &[])
                .await
                .contains("Litepod")
        );

        // 80 and 443 are taken only where Litepod runs Caddy.
        assert_eq!(message(&state, &compose("443:443"), &[]).await, "");
        sqlx::query("UPDATE servers SET ingress_mode = 'public_edge' WHERE kind = 'ssh'")
            .execute(&state.db)
            .await
            .unwrap();
        assert!(
            message(&state, &compose("443:443"), &[])
                .await
                .contains("Litepod")
        );

        // An already saved clash does not block unrelated edits.
        let own = ComposeFileStore::new(&dir, "organization-a-app");
        own.write_content(&compose("5222:80")).await.unwrap();
        let edited = compose("5222:80").replace("image: x", "image: y");
        assert_eq!(message(&state, &edited, &[]).await, "");

        // Another server is free to reuse the port.
        assert!(
            reject_new(&state, "organization-b-app", &compose("5222:80"), &[])
                .await
                .is_ok()
        );
        // On a shared server the other organization's app stays unnamed.
        sqlx::query("UPDATE applications SET server_id = 'organization-a-server' WHERE id = 'organization-b-app'")
            .execute(&state.db)
            .await
            .unwrap();
        let error = reject_new(&state, "organization-b-app", &compose("5222:80"), &[])
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("another application") && !error.contains("chat"));

        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_file(path);
    }

    #[tokio::test]
    async fn local_server_counts_reserved_ports_and_local_domains() {
        let dir = std::env::temp_dir().join(format!("litepod-ports-{}", uuid::Uuid::now_v7()));
        let (mut state, path) = test_state_with_network("", dir.clone()).await;
        std::sync::Arc::get_mut(&mut state).unwrap().reserved_ports = [80, 443].into();
        for organization in ["organization-a", "organization-b"] {
            seed_application(&state, organization).await;
        }
        sqlx::query("INSERT OR IGNORE INTO servers (id, kind, name, ingress_mode, state, created_at, updated_at) VALUES ('local', 'local', 'Local server', 'central', 'ready', 0, 0)")
            .execute(&state.db)
            .await
            .unwrap();
        sqlx::query("UPDATE applications SET server_id = 'local'")
            .execute(&state.db)
            .await
            .unwrap();
        for (id, host, port) in [("d1", "localhost", 10_000), ("d2", "example.com", 3000)] {
            sqlx::query("INSERT INTO application_domains (id, application_id, host, port, created_at, updated_at) VALUES (?1, 'organization-b-app', ?2, ?3, 0, 0)")
                .bind(id)
                .bind(host)
                .bind(port)
                .execute(&state.db)
                .await
                .unwrap();
        }

        assert!(
            message(&state, &compose("443:443"), &[])
                .await
                .contains("Litepod")
        );
        assert!(
            message(&state, &compose("10000:80"), &[])
                .await
                .contains("another application")
        );
        // A public domain's port is internal, so the host port is free.
        assert_eq!(message(&state, &compose("3000:3000"), &[]).await, "");

        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_file(path);
    }
}
