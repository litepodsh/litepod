use sqlx::Row;
use uuid::Uuid;

use crate::dtos::audit_log::{AuditLogDto, AuditLogFilters};
use crate::mcp::agent::{agent_for, name_words};
use crate::security::middleware::auth::AuthUser;
use crate::security::middleware::request_context::{self, RequestContext};
use crate::state::state::SharedState;

/// Coarse-grained outcome — `None` means "unknown" and shows up distinctly in
/// reports rather than getting folded into `success`. Handlers decide based on
/// whether their work succeeded; CLI/batch callers (which don't have an
/// outcome story) pass `None`.
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)] // variants are part of the planned audit reporting interface.
pub enum AuditOutcome {
    Success,
    Failure,
}

impl AuditOutcome {
    fn as_str(self) -> &'static str {
        match self {
            AuditOutcome::Success => "success",
            AuditOutcome::Failure => "failure",
        }
    }
}

/// Writes one audit log row, unless the organization has audit logging
/// turned off. This is the only gate — call sites never check the toggle
/// themselves, so a mutation handler can't forget it and can't get it wrong.
///
/// Takes the whole `AuthUser` rather than a bare id so a personal access
/// token's identity (`token_id`/`token_name`, set by `auth_middleware` when
/// the request is authenticated by `Authorization: Bearer` instead of the
/// session cookie) is stamped on the row automatically — every existing
/// caller already had an `AuthUser` in scope, so this cost callers a
/// `.user_id` deletion each rather than a new argument.
///
/// `RequestContext` carries the IP, user agent and request id captured by
/// `request_context_middleware` so audit rows can answer "where did this
/// delete come from". `None` reads the current request, which a spawned task
/// no longer has: capture `request_context::current()` before spawning. Pass
/// `&RequestContext::synthetic()` when the request is not the actor's own —
/// recording nothing is better than blaming them for someone else's IP.
///
/// Never fails the caller's real operation: logging errors are the caller's
/// to swallow (`.await.ok()`) or warn on, not to propagate.
#[allow(clippy::too_many_arguments)]
pub async fn record(
    state: &SharedState,
    organization_id: &str,
    actor: &AuthUser,
    action: &str,
    target_type: Option<&str>,
    target_id: Option<&str>,
    target_name: Option<&str>,
    metadata: Option<&str>,
    context: Option<&RequestContext>,
    outcome: Option<AuditOutcome>,
    error_message: Option<&str>,
) -> Result<(), String> {
    crate::users::presence::on_audit(&actor.user_id, action, target_name);
    if state.is_cloud {
        let foreign_sysadmin = actor.is_sysadmin
            && crate::git::repositories::role::get_organization_member_role(
                state,
                organization_id,
                &actor.user_id,
            )
            .await
            .is_none();
        if foreign_sysadmin || action.starts_with("deployment.") || action.starts_with("server.") {
            let _ = crate::security::security_events::record_for_organization(
                state,
                organization_id,
                Some(actor),
                action,
                target_name,
            )
            .await;
        }
        // shortcut: support access stays out of the customer's log, show it there if
        // customers ever need to review it. It remains in the SysAdmin's trail above.
        if foreign_sysadmin {
            return Ok(());
        }
    }
    let conn = crate::git::repositories::db::get_conn(state).await;
    let enabled: Option<i64> =
        sqlx::query_scalar("SELECT audit_logs_enabled FROM organizations WHERE id = ?1")
            .bind(organization_id)
            .fetch_optional(&conn)
            .await
            .map_err(|e| e.to_string())?;
    if enabled.unwrap_or(0) == 0 {
        return Ok(());
    }
    // No current request either = background work (reconcile, prune, webhook
    // delivery) where there is no live HTTP request. Synthesize a row
    // id so the column is non-null and the log entry can still be referenced;
    // leave IP and user-agent `NULL` since we genuinely don't have them.
    let context = context
        .cloned()
        .or_else(request_context::current)
        .unwrap_or_else(RequestContext::synthetic);
    let ip_str = context.source_ip.map(|ip| ip.to_string());
    sqlx::query(
        "INSERT INTO audit_logs (id, organization_id, actor_user_id, action, target_type, target_id, target_name, metadata, actor_token_id, actor_token_name, source_ip, user_agent, request_id, outcome, error_message) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
    )
    .bind(Uuid::now_v7().to_string())
    .bind(organization_id)
    // An empty id is a non-user actor (SCIM), named by `token_name` instead.
    .bind(Some(actor.user_id.as_str()).filter(|id| !id.is_empty()))
    .bind(action)
    .bind(target_type)
    .bind(target_id)
    .bind(target_name)
    .bind(metadata)
    .bind(&actor.token_id)
    .bind(&actor.token_name)
    .bind(ip_str)
    .bind(context.user_agent.as_deref())
    .bind(&context.request_id)
    .bind(outcome.map(|o| o.as_str()))
    .bind(error_message)
    .execute(&conn)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// `mcp_client` in SQL, for filtering before the page is cut. Keep the two alike.
const MCP_CLIENT_SQL: &str = "CASE WHEN json_valid(a.metadata) AND json_extract(a.metadata, '$.source') = 'mcp' \
     THEN COALESCE(json_extract(a.metadata, '$.proposed_via'), \
                   CASE a.action WHEN 'mcp.connected' THEN a.target_name END, \
                   a.actor_token_name) END";

/// The MCP client an entry names: the one that proposed the change, else the
/// token that made it, else the client a person just connected.
fn mcp_client(entry: &AuditLogDto) -> Option<String> {
    let metadata: serde_json::Value = serde_json::from_str(entry.metadata.as_deref()?).ok()?;
    if metadata["source"] != "mcp" {
        return None;
    }
    let connected = (entry.action == "mcp.connected")
        .then_some(entry.target_name.as_deref())
        .flatten();
    let name = metadata["proposed_via"]
        .as_str()
        .or(connected)
        .or(entry.actor_token_name.as_deref())?;
    Some(
        name.strip_prefix(crate::mcp::session::TITLE_PREFIX)
            .unwrap_or(name)
            .to_owned(),
    )
}

fn row_to_dto(row: &sqlx::sqlite::SqliteRow) -> AuditLogDto {
    let mut entry = AuditLogDto {
        id: row.try_get(0).unwrap(),
        action: row.try_get(1).unwrap(),
        target_type: row.try_get(2).unwrap_or_default(),
        target_id: row.try_get(3).unwrap_or_default(),
        target_name: row.try_get(4).unwrap_or_default(),
        metadata: row.try_get(5).unwrap_or_default(),
        actor_user_id: row.try_get(6).unwrap_or_default(),
        actor_email: row.try_get(7).unwrap_or_default(),
        actor_name: row.try_get(8).unwrap_or_default(),
        actor_token_id: row.try_get(9).unwrap_or_default(),
        actor_token_name: row.try_get(10).unwrap_or_default(),
        source_ip: row.try_get(11).unwrap_or_default(),
        user_agent: row.try_get(12).unwrap_or_default(),
        request_id: row.try_get(13).unwrap_or_default(),
        outcome: row.try_get(14).unwrap_or_default(),
        error_message: row.try_get(15).unwrap_or_default(),
        created_at: row.try_get(16).unwrap(),
        mcp_client: None,
        mcp_agent: None,
        from_cli: request_context::is_litepod_cli(row.get::<Option<&str>, _>(12)),
    };
    entry.mcp_client = mcp_client(&entry);
    entry.mcp_agent = entry
        .mcp_client
        .as_deref()
        .map(|client| agent_for(client, &[]).to_owned());
    entry
}

/// Keyset pagination on `id` (a time-ordered UUIDv7): `before` is the last id
/// seen on the previous page, or `None` for the first page. `filters` lets
/// callers narrow by action / target / actor / outcome / date; `None` for any
/// field means "no filter on this dimension".
pub async fn list_for_organization(
    state: &SharedState,
    organization_id: &str,
    limit: i64,
    before: Option<&str>,
    filters: &AuditLogFilters<'_>,
) -> Result<Vec<AuditLogDto>, String> {
    // An agent nobody knows matches nothing, like any other unknown filter value.
    let words = match filters.agent.map(name_words) {
        Some(None) => return Ok(Vec::new()),
        Some(Some(words)) => Some(words),
        None => None,
    };
    let json = |words: &Vec<&str>| serde_json::to_string(words).expect("strings serialize");
    let conn = crate::git::repositories::db::get_conn(state).await;
    // Build the query with `1=1` predicates plus optional `AND`s so the
    // branch logic lives in SQL bind parameters, not in string concatenation.
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT a.id, a.action, a.target_type, a.target_id, a.target_name, a.metadata, \
                a.actor_user_id, u.email, u.name, a.actor_token_id, a.actor_token_name, \
                a.source_ip, a.user_agent, a.request_id, a.outcome, a.error_message, a.created_at \
         FROM audit_logs a \
         LEFT JOIN users u ON u.id = a.actor_user_id \
         WHERE a.organization_id = ?1 \
           AND (?2 IS NULL OR a.id < ?2) \
           AND (?3 IS NULL OR a.action = ?3) \
           AND (?4 IS NULL OR a.target_type = ?4) \
           AND (?5 IS NULL OR a.target_id = ?5) \
           AND (?6 IS NULL OR a.actor_user_id = ?6) \
           AND (?7 IS NULL OR a.outcome = ?7) \
           AND (?8 IS NULL OR a.created_at >= ?8) \
           AND (?9 IS NULL OR a.created_at <= ?9) \
           AND (?11 IS NULL OR ({MCP_CLIENT_SQL} IS NOT NULL \
                AND (json_array_length(?11) = 0 OR EXISTS ( \
                     SELECT 1 FROM json_each(?11) w WHERE instr(lower({MCP_CLIENT_SQL}), w.value))) \
                AND NOT EXISTS ( \
                     SELECT 1 FROM json_each(?12) w WHERE instr(lower({MCP_CLIENT_SQL}), w.value)))) \
         ORDER BY a.id DESC \
         LIMIT ?10",
    )))
    .bind(organization_id)
    .bind(before)
    .bind(filters.action)
    .bind(filters.target_type)
    .bind(filters.target_id)
    .bind(filters.actor_user_id)
    .bind(filters.outcome)
    .bind(filters.from)
    .bind(filters.to)
    .bind(limit)
    .bind(words.as_ref().map(|(has, _)| json(has)))
    .bind(words.as_ref().map(|(_, lacks)| json(lacks)))
    .fetch_all(&conn)
    .await
    .map_err(|e| e.to_string())?;
    Ok(rows.iter().map(row_to_dto).collect())
}

/// Full window for CSV export rather than a page: `from`/`to` are inclusive
/// `YYYY-MM-DD HH:MM:SS` strings (SQLite's own `datetime()` format) or `None`
/// for an open end. Capped at 50k rows — a sane ceiling for a CSV response
/// held in memory, not a real pagination scheme; ask for a narrower range if
/// you hit it.
const EXPORT_ROW_LIMIT: i64 = 50_000;

pub async fn list_for_export(
    state: &SharedState,
    organization_id: &str,
    from: Option<&str>,
    to: Option<&str>,
) -> Result<Vec<AuditLogDto>, String> {
    let conn = crate::git::repositories::db::get_conn(state).await;
    let rows = sqlx::query(
        "SELECT a.id, a.action, a.target_type, a.target_id, a.target_name, a.metadata, a.actor_user_id, u.email, u.name, a.actor_token_id, a.actor_token_name, a.source_ip, a.user_agent, a.request_id, a.outcome, a.error_message, a.created_at
         FROM audit_logs a
         LEFT JOIN users u ON u.id = a.actor_user_id
         WHERE a.organization_id = ?1
           AND (?2 IS NULL OR a.created_at >= ?2)
           AND (?3 IS NULL OR a.created_at <= ?3)
         ORDER BY a.id DESC
         LIMIT ?4",
    )
    .bind(organization_id)
    .bind(from)
    .bind(to)
    .bind(EXPORT_ROW_LIMIT)
    .fetch_all(&conn)
    .await
    .map_err(|e| e.to_string())?;
    Ok(rows.iter().map(row_to_dto).collect())
}

/// Deletes every entry past its organization's own retention window, in one
/// query across all orgs — no per-org loop needed since the cutoff is a join
/// condition, not an application-side constant. `CROSS JOIN` keeps organizations as
/// the outer loop so each one reads `idx_audit_logs_organization_created_at`.
pub async fn purge_expired(state: &SharedState) -> Result<u64, String> {
    let conn = crate::git::repositories::db::get_conn(state).await;
    let result = sqlx::query(
        "DELETE FROM audit_logs WHERE id IN (
            SELECT a.id FROM organizations o
            CROSS JOIN audit_logs a
            WHERE a.organization_id = o.id
              AND a.created_at < datetime('now', '-' || o.audit_logs_retention_days || ' days')
        )",
    )
    .execute(&conn)
    .await
    .map_err(|e| e.to_string())?;
    Ok(result.rows_affected())
}

/// Same shape as `scheduled_tasks::scheduler::spawn` / `backup::scheduler::spawn`:
/// purge once at startup, then daily. Also purges long-expired sessions.
pub fn spawn(state: SharedState) {
    tokio::spawn(async move {
        // The first tick fires immediately: that is the purge at startup.
        let mut daily = tokio::time::interval(std::time::Duration::from_secs(24 * 60 * 60));
        loop {
            daily.tick().await;
            if let Err(error) = purge_expired(&state).await {
                tracing::warn!(%error, "audit log purge failed");
            }
            if let Err(error) = crate::git::repositories::session::purge_expired(&state).await {
                tracing::warn!(%error, "expired session purge failed");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{auth_user, cleanup_database, sysadmin_user, test_state_for};

    async fn audit(state: &SharedState, actor: &AuthUser, action: &str) {
        record(
            state,
            "organization-a",
            actor,
            action,
            Some("application"),
            Some("app"),
            Some("my-app"),
            None,
            None,
            None,
            None,
        )
        .await
        .unwrap();
    }

    async fn audit_rows(state: &SharedState) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM audit_logs")
            .fetch_one(&state.db)
            .await
            .unwrap()
    }

    async fn security_rows(state: &SharedState) -> Vec<(String, Option<String>)> {
        sqlx::query_as("SELECT action, metadata FROM security_events")
            .fetch_all(&state.db)
            .await
            .unwrap()
    }

    async fn enable_audit_logs(state: &SharedState) {
        sqlx::query("UPDATE organizations SET audit_logs_enabled = 1")
            .execute(&state.db)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn cloud_sysadmin_support_access_only_reaches_the_sysadmin_trail() {
        let (state, path) = test_state_for(true).await;
        enable_audit_logs(&state).await;
        audit(&state, &sysadmin_user("outsider"), "project.updated").await;
        assert_eq!(audit_rows(&state).await, 0);
        assert_eq!(
            security_rows(&state).await,
            [(
                "project.updated".to_string(),
                Some("organization-a · my-app".to_string())
            )]
        );
        cleanup_database(&path);
    }

    #[tokio::test]
    async fn a_sysadmin_in_their_own_organization_is_logged_as_usual() {
        let (state, path) = test_state_for(true).await;
        enable_audit_logs(&state).await;
        audit(&state, &sysadmin_user("editor"), "project.updated").await;
        assert_eq!(audit_rows(&state).await, 1);
        assert!(security_rows(&state).await.is_empty());
        cleanup_database(&path);
    }

    #[tokio::test]
    async fn self_hosted_keeps_logging_the_sysadmin_and_mirrors_nothing() {
        let (state, path) = test_state_for(false).await;
        enable_audit_logs(&state).await;
        audit(&state, &sysadmin_user("outsider"), "deployment.triggered").await;
        assert_eq!(audit_rows(&state).await, 1);
        assert!(security_rows(&state).await.is_empty());
        cleanup_database(&path);
    }

    #[tokio::test]
    async fn cloud_deployments_reach_the_trail_even_with_audit_logging_off() {
        let (state, path) = test_state_for(true).await;
        sqlx::query("UPDATE organizations SET audit_logs_enabled = 0")
            .execute(&state.db)
            .await
            .unwrap();
        audit(&state, &auth_user("editor"), "deployment.triggered").await;
        assert_eq!(audit_rows(&state).await, 0);
        assert_eq!(security_rows(&state).await.len(), 1);
        cleanup_database(&path);
    }

    #[tokio::test]
    async fn an_entry_names_the_agent_behind_it_only_when_it_came_over_mcp() {
        let (state, path) = test_state_for(false).await;
        enable_audit_logs(&state).await;
        let mut token = auth_user("editor");
        token.token_name = Some("MCP · Codex".into());
        let person = auth_user("editor");
        let rows = [
            // A direct start, a confirmed proposal, a new connection, a plain API token.
            (&token, "deployment.started", r#"{"source":"mcp"}"#),
            (
                &person,
                "domain.created",
                r#"{"source":"mcp","proposed_via":"Hermes"}"#,
            ),
            (&person, "mcp.connected", r#"{"source":"mcp"}"#),
            (&token, "project.updated", r#"{"source":"assistant"}"#),
            (
                &person,
                "application.created",
                r#"{"source":"mcp","proposed_via":"laptop"}"#,
            ),
            // Metadata is free text in old rows; the filter must not choke on it.
            (&person, "auth.login", "not json"),
        ];
        for (actor, action, metadata) in rows {
            record(
                &state,
                "organization-a",
                actor,
                action,
                None,
                None,
                Some("OpenClaw MCP"),
                Some(metadata),
                None,
                None,
                None,
            )
            .await
            .unwrap();
        }

        let entries = list_for_organization(
            &state,
            "organization-a",
            10,
            None,
            &AuditLogFilters::default(),
        )
        .await
        .unwrap();
        let agent = |action: &str| {
            let entry = entries.iter().find(|entry| entry.action == action).unwrap();
            (entry.mcp_client.as_deref(), entry.mcp_agent.as_deref())
        };
        assert_eq!(agent("deployment.started"), (Some("Codex"), Some("codex")));
        assert_eq!(agent("domain.created"), (Some("Hermes"), Some("hermes")));
        assert_eq!(
            agent("mcp.connected"),
            (Some("OpenClaw MCP"), Some("openclaw"))
        );
        assert_eq!(agent("project.updated"), (None, None));

        for (agent, expected) in [
            ("codex", vec!["deployment.started"]),
            ("hermes", vec!["domain.created"]),
            ("openclaw", vec!["mcp.connected"]),
            ("other", vec!["application.created"]),
            ("claude", vec![]),
            ("nobody", vec![]),
        ] {
            let filters = AuditLogFilters {
                agent: Some(agent),
                ..Default::default()
            };
            let found = list_for_organization(&state, "organization-a", 10, None, &filters)
                .await
                .unwrap();
            let actions: Vec<&str> = found.iter().map(|entry| entry.action.as_str()).collect();
            assert_eq!(actions, expected, "{agent}");
        }
        cleanup_database(&path);
    }

    #[tokio::test]
    async fn an_entry_carries_the_callers_address_without_being_handed_it() {
        use axum::{Router, body::Body, extract::ConnectInfo, http::Request, routing::get};
        use tower::ServiceExt;

        let (state, path) = test_state_for(false).await;
        enable_audit_logs(&state).await;
        let inner = state.clone();
        let app = Router::new()
            .route(
                "/",
                get(move || async move {
                    audit(&inner, &auth_user("editor"), "project.updated").await;
                }),
            )
            .layer(axum::middleware::from_fn(
                request_context::request_context_middleware,
            ));
        let mut request = Request::get("/")
            .header("user-agent", "codex/0.177")
            .body(Body::empty())
            .unwrap();
        request.extensions_mut().insert(ConnectInfo(
            "203.0.113.7:4000".parse::<std::net::SocketAddr>().unwrap(),
        ));
        app.oneshot(request).await.unwrap();

        let entries = list_for_organization(
            &state,
            "organization-a",
            10,
            None,
            &AuditLogFilters::default(),
        )
        .await
        .unwrap();
        assert_eq!(entries[0].source_ip.as_deref(), Some("203.0.113.7"));
        assert_eq!(entries[0].user_agent.as_deref(), Some("codex/0.177"));
        cleanup_database(&path);
    }
}
