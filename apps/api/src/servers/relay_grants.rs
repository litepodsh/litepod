use crate::state::state::SharedState;
use std::collections::HashMap;
#[derive(Debug)]
pub(super) struct Grant {
    pub(super) app: String,
    pub(super) service: String,
    pub(super) container: u16,
}

pub(super) fn parse(value: &str) -> Option<HashMap<u16, Grant>> {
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

pub(super) async fn running_server(
    state: &SharedState,
    grant: &Grant,
) -> Result<Option<String>, String> {
    let server_id: Option<String> = sqlx::query_scalar("SELECT s.id FROM applications a JOIN servers s ON s.id=a.server_id JOIN application_deployments d ON d.application_id=a.id WHERE a.id=? AND d.status='running' AND s.kind='ssh' AND s.ingress_mode='private_relay'")
        .bind(&grant.app).fetch_optional(&state.db).await.map_err(|e|e.to_string())?;
    Ok(server_id)
}
