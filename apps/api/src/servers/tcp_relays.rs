//! Explicit operator grants; never infer public exposure from an app's ports.
use super::ingress::{ensure_relay, remove_relay};
use super::{repository, setup};
use crate::{deployment::rollout, state::state::SharedState};
use std::collections::HashMap;

#[derive(Debug)]
struct Grant {
    app: String,
    service: String,
    container: u16,
}

fn parse(value: &str) -> Option<HashMap<u16, Grant>> {
    let mut grants = HashMap::new();
    for entry in value.split(',') {
        let mut parts = entry.trim().split(':');
        let public = parts.next()?.parse::<u16>().ok()?;
        let app = parts.next()?;
        let service = parts.next()?;
        let container = parts.next()?.parse::<u16>().ok()?;
        if parts.next().is_some()
            || matches!(public,0..=1023|6001|43000..=43999)
            || container == 0
            || grants.contains_key(&public)
            || [app, service].iter().any(|s| {
                s.is_empty()
                    || !s
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            })
        {
            return None;
        }
        grants.insert(
            public,
            Grant {
                app: app.into(),
                service: service.into(),
                container,
            },
        );
    }
    Some(grants)
}

// Prefer the private endpoint when a service also has a public mapping.
fn published(output: &str) -> Option<u16> {
    ["127.0.0.1:", "0.0.0.0:"].into_iter().find_map(|prefix| {
        output.lines().find_map(|line| {
            line.trim()
                .strip_prefix(prefix)?
                .parse::<u16>()
                .ok()
                .filter(|p| *p != 0)
        })
    })
}

fn grants_for(app: &str) -> Vec<(u16, Grant)> {
    let mut grants: Vec<_> = std::env::var("LITEPOD_TCP_RELAYS")
        .ok()
        .and_then(|s| parse(&s))
        .unwrap_or_default()
        .into_iter()
        .filter(|(_, g)| g.app == app)
        .collect();
    grants.sort_by_key(|(port, _)| *port);
    grants
}

pub(crate) async fn targets(state: &SharedState, app: &str) -> Result<Vec<(String, u16)>, String> {
    let grants = grants_for(app);
    if grants.is_empty() {
        return Ok(vec![]);
    }
    let enabled:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM applications a JOIN servers s ON s.id=a.server_id WHERE a.id=? AND s.kind='ssh' AND s.ingress_mode='private_relay')").bind(app).fetch_one(&state.db).await.map_err(|e|e.to_string())?;
    Ok(grants
        .into_iter()
        .filter(|_| enabled)
        .map(|(_, g)| (g.service, g.container))
        .collect())
}

static LIMITS: std::sync::LazyLock<std::sync::Mutex<HashMap<u16, Option<u16>>>> =
    std::sync::LazyLock::new(Default::default);

pub(crate) async fn status(app: &str) -> Vec<serde_json::Value> {
    let mut rows = vec![];
    for (port, g) in grants_for(app) {
        let status = super::ingress::listener_status(port).await;
        let minimum = LIMITS.lock().unwrap().get(&port).copied().flatten();
        rows.push(serde_json::json!({"port":port,"service":g.service,"target":g.container,"status":status,"minimum":minimum}));
    }
    rows
}

async fn reconcile(state: &SharedState, public: u16, grant: &Grant) -> Result<(), String> {
    let server_id: Option<String> = sqlx::query_scalar("SELECT s.id FROM applications a JOIN servers s ON s.id=a.server_id JOIN application_deployments d ON d.application_id=a.id WHERE a.id=? AND d.status='running' AND s.kind='ssh' AND s.ingress_mode='private_relay'")
        .bind(&grant.app).fetch_optional(&state.db).await.map_err(|e|e.to_string())?;
    let Some(id) = server_id else {
        remove_relay(public).await;
        return Ok(());
    };
    let server = repository::get(state, &id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or("missing server")?;
    let server = repository::ensure_host_key_known_hosts(state, server)
        .await
        .map_err(|e| e.to_string())?;
    let minimum = setup::command(
        &server,
        &["cat", "/proc/sys/net/ipv4/ip_unprivileged_port_start"],
    )
    .await
    .ok()
    .and_then(|s| s.trim().parse::<u16>().ok());
    LIMITS.lock().unwrap().insert(public, minimum);
    let runtime = rollout::active_runtime_name(state, &grant.app).await?;
    let name = format!("{runtime}-{}", grant.service);
    let target = format!("{}/tcp", grant.container);
    let ports = setup::podman_command(&server, &["port", &name, &target])
        .await
        .map_err(|e| e.to_string())?;
    let remote = published(&ports).ok_or("no active TCP publication")?;
    ensure_relay(&server, public, remote)
        .await
        .map_err(|e| e.to_string())
}

pub(super) fn spawn(state: SharedState) {
    let Ok(value) = std::env::var("LITEPOD_TCP_RELAYS") else {
        return;
    };
    if value.trim().is_empty() {
        return;
    }
    let Some(grants) = parse(&value) else {
        tracing::error!("Invalid LITEPOD_TCP_RELAYS; no additional listeners started");
        return;
    };
    for (public, grant) in grants {
        let state = state.clone();
        tokio::spawn(async move {
            loop {
                if super::ingress::listener_status(public).await == "denied" {
                    remove_relay(public).await;
                }
                if let Err(error) = reconcile(&state, public, &grant).await {
                    remove_relay(public).await;
                    tracing::warn!(public,%error,"TCP relay unavailable");
                }
                tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_unique_grants_only() {
        let grants = parse("5222:app-1:chat:5222, 8448:app-1:web:8008").unwrap();
        assert_eq!(grants[&8448].container, 8008);
        for bad in [
            "443:a:x:22",
            "43000:a:x:80",
            "6001:a:x:2",
            "1883:a:x:1,1883:b:y:2",
            "1883:a:x:0",
            "1883:a:x:53/udp",
            "1883:a::80",
        ] {
            assert!(parse(bad).is_none());
        }
    }
    #[test]
    fn select_only_local_tcp_destinations() {
        assert_eq!(published("0.0.0.0:1234\n127.0.0.1:5678"), Some(5678));
        assert_eq!(published("0.0.0.0:1234"), Some(1234));
        assert_eq!(published("10.1.1.2:80\n127.0.0.1:0"), None);
    }
}
