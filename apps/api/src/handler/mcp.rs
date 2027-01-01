//! `POST /api/v1/organizations/{organization_id}/mcp` - the MCP endpoint.
//!
//! One route, stateless, JSON in and JSON out. The organization is in the
//! path, so `RequireOrg<perm::AssistantUse>` does membership, org-wide Editor
//! and token capping before any JSON-RPC is read. Transport-level refusals
//! (off, not a member, wrong role) are HTTP statuses; everything after that is
//! a JSON-RPC answer, and a tool's own failure is a result with `isError`.

use axum::{
    Json,
    body::Bytes,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use crate::{
    assistant::{actions, capabilities, tools},
    dtos::response::AppError,
    handler::oauth::ui_url,
    mcp::{self as server, catalog_check, direct, protocol, session},
    security::{
        authz::extract::{RequireOrg, perm},
        middleware::org_scope::OrgScope,
    },
    state::state::SharedState,
};

pub(crate) async fn mcp_on(state: &SharedState, organization_id: &str) -> Result<(), AppError> {
    // Off for the whole install: the route should look like it does not exist.
    if !server::instance_enabled() {
        return Err(AppError::ResourceNotFound);
    }
    let organization =
        crate::git::repositories::organization::get_organization_by_id(state, organization_id)
            .await
            .ok_or(AppError::OrganizationNotFound)?;
    if !organization.mcp_enabled {
        return Err(AppError::ValidationError(
            "The MCP server is turned off for this organization. An admin can turn it on in organization settings.".into(),
        ));
    }
    Ok(())
}

#[utoipa::path(
    post,
    path = "/api/v1/organizations/{organization_id}/mcp",
    tag = "assistant",
    params(("organization_id" = String, Path, description = "Organization scope")),
    request_body(content = String, description = "One JSON-RPC 2.0 request or notification", content_type = "application/json"),
    responses(
        (status = 200, description = "A JSON-RPC response"),
        (status = 202, description = "A notification was accepted")
    )
)]
pub async fn mcp_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::AssistantUse>,
    body: Bytes,
) -> Result<Response, AppError> {
    mcp_on(&state, &org.organization_id).await?;

    let request: protocol::Request = match serde_json::from_slice(&body) {
        Ok(request) => request,
        Err(error) => {
            let reply = protocol::error(
                &Value::Null,
                protocol::PARSE_ERROR,
                &error.to_string(),
                None,
            );
            return Ok(Json(reply).into_response());
        }
    };
    let Some(id) = request.id.clone() else {
        return Ok(StatusCode::ACCEPTED.into_response());
    };
    if let Some(requested) = protocol::declared_version(&request.params)
        && !protocol::supported().contains(&requested)
    {
        return Ok(Json(protocol::unsupported_version(&id, requested)).into_response());
    }

    let reply = match request.method.as_str() {
        "server/discover" => protocol::success(
            &id,
            protocol::discover(&state.version, &ui_url(&state).await),
        ),
        "initialize" => protocol::success(
            &id,
            protocol::initialize(
                request
                    .params
                    .get("protocolVersion")
                    .and_then(Value::as_str),
                &state.version,
                &ui_url(&state).await,
            ),
        ),
        "ping" => protocol::success(&id, json!({})),
        "tools/list" => {
            let web_search = crate::assistant::search::get(&state, &org.organization_id)
                .await
                .ok()
                .flatten()
                .is_some_and(|setting| setting.enabled);
            protocol::success(&id, protocol::tools_list(web_search))
        }
        "tools/call" => match call(&state, &org, &request.params).await {
            Ok(result) => protocol::success(&id, result),
            Err(message) => protocol::error(&id, protocol::INVALID_PARAMS, &message, None),
        },
        other => protocol::error(
            &id,
            protocol::METHOD_NOT_FOUND,
            &format!("`{other}` is not a method this server has"),
            None,
        ),
    };
    Ok(Json(reply).into_response())
}

/// `tools/call`. `Err` is a malformed call (JSON-RPC invalid params); anything
/// the tool itself has to say comes back as `Ok` with `isError`.
async fn call(state: &SharedState, org: &OrgScope, params: &Value) -> Result<Value, String> {
    let Some(name) = params.get("name").and_then(Value::as_str) else {
        return Err("`name` is required".into());
    };
    let arguments = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));

    if name == tools::EXEC
        && let Some(action) = arguments.get("action").and_then(Value::as_str)
        && capabilities::mcp_direct(action)
    {
        let outcome = direct::run(state, org, action, &arguments).await;
        return Ok(protocol::tool_result(outcome.text, outcome.is_error));
    }

    // A compose the agent wrote waits until its human has heard what the
    // catalog already has - whichever action carries it.
    let writes_compose = match arguments.get("action").and_then(Value::as_str) {
        Some("deploy_compose" | "set_compose_file") => true,
        Some("create_application") => arguments
            .get("compose")
            .and_then(Value::as_str)
            .is_some_and(|compose| !compose.trim().is_empty()),
        _ => false,
    };
    if name == tools::EXEC
        && writes_compose
        && let Some(found) = catalog_check::templates_first(
            &format!("{}:{}", org.organization_id, org.user.user_id),
            &arguments,
        )
        .await
    {
        return Ok(protocol::tool_result(found.to_string(), false));
    }

    // Only a proposal needs a conversation to hang off; a read creates none.
    let conversation_id = if name == tools::EXEC {
        session::conversation_for(state, &org.organization_id, &org.user)
            .await
            .map_err(|error| error.to_string())?
    } else {
        String::new()
    };
    let outcome = tools::run(
        state,
        &org.organization_id,
        &conversation_id,
        &org.user,
        name,
        &arguments.to_string(),
    )
    .await;

    // Confirmed here, as the token's user, instead of waiting in the panel. A
    // proposal that failed to store has no action and falls through, and so does
    // anything still waiting for its upload.
    let waiting_for_upload = serde_json::from_str::<Value>(&outcome.result)
        .ok()
        .is_some_and(|result| result.get("upload_url").is_some());
    if name == tools::EXEC
        && let Some(action) = arguments.get("action").and_then(Value::as_str)
        && capabilities::mcp_auto_confirm(action)
        && !waiting_for_upload
        && let Some(proposed) = outcome.action.as_ref()
    {
        let (result, is_error) =
            match actions::confirm(state, &org.organization_id, &org.user, &proposed.id).await {
                Ok(applied) => (
                    json!({
                        "done": true,
                        "action": action,
                        "action_id": applied.id,
                        "title": applied.title,
                        "status": applied.status,
                    }),
                    false,
                ),
                Err(error) => (
                    json!({ "error": error.to_string(), "action_id": proposed.id }),
                    true,
                ),
            };
        return Ok(protocol::tool_result(result.to_string(), is_error));
    }

    let is_error = serde_json::from_str::<Value>(&outcome.result)
        .ok()
        .is_some_and(|result| !result["error"].is_null());
    Ok(protocol::tool_result(
        tools::truncate(outcome.result),
        is_error,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        Extension, Router,
        body::Body,
        http::{Request, StatusCode},
        routing::post,
    };
    use serde_json::{Value, json};
    use tower::ServiceExt;

    async fn router(user: &str, enabled: bool) -> (Router, std::path::PathBuf) {
        router_as(crate::testing::auth_user(user), enabled).await
    }

    async fn router_as(
        user: crate::security::middleware::auth::AuthUser,
        enabled: bool,
    ) -> (Router, std::path::PathBuf) {
        let (state, path) = crate::testing::test_state().await;
        crate::testing::seed_application(&state, "organization-a").await;
        sqlx::query("UPDATE organizations SET mcp_enabled = ?1 WHERE id = 'organization-a'")
            .bind(i64::from(enabled))
            .execute(&state.db)
            .await
            .unwrap();
        let router = Router::new()
            .route("/organizations/{organization_id}/mcp", post(mcp_handler))
            .layer(Extension(user))
            .with_state(state);
        (router, path)
    }

    async fn send(router: &Router, organization: &str, body: Value) -> (StatusCode, Value) {
        let response = router
            .clone()
            .oneshot(
                Request::post(format!("/organizations/{organization}/mcp"))
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, value)
    }

    fn call(id: i64, method: &str, params: Value) -> Value {
        json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
    }

    #[tokio::test]
    async fn an_editor_lists_the_two_tools() {
        let (router, path) = router("editor", true).await;
        let (status, reply) =
            send(&router, "organization-a", call(1, "tools/list", json!({}))).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(reply["id"], 1);
        assert_eq!(reply["result"]["tools"][0]["name"], "get");
        assert_eq!(reply["result"]["tools"][1]["name"], "exec");
        crate::testing::cleanup_database(&path);
    }

    #[tokio::test]
    async fn off_means_refused() {
        let (router, path) = router("editor", false).await;
        let (status, _) = send(&router, "organization-a", call(1, "tools/list", json!({}))).await;
        // Same status as the assistant's own off switch (`ValidationError`).
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        crate::testing::cleanup_database(&path);
    }

    #[tokio::test]
    async fn a_viewer_cannot_drive_the_organization() {
        let (router, path) = router("viewer", true).await;
        let (status, _) = send(&router, "organization-a", call(1, "tools/list", json!({}))).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        crate::testing::cleanup_database(&path);
    }

    #[tokio::test]
    async fn another_organization_is_not_reachable() {
        let (router, path) = router("viewer", true).await;
        let (status, _) = send(&router, "organization-b", call(1, "tools/list", json!({}))).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        crate::testing::cleanup_database(&path);
    }

    #[tokio::test]
    async fn a_notification_gets_accepted_and_no_body() {
        let (router, path) = router("editor", true).await;
        let (status, _) = send(
            &router,
            "organization-a",
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        )
        .await;
        assert_eq!(status, StatusCode::ACCEPTED);
        crate::testing::cleanup_database(&path);
    }

    #[tokio::test]
    async fn an_unknown_modern_version_is_refused_in_json_rpc() {
        let (router, path) = router("editor", true).await;
        let params =
            json!({ "_meta": { "io.modelcontextprotocol/protocolVersion": "1900-01-01" } });
        let (_, reply) = send(&router, "organization-a", call(2, "tools/list", params)).await;
        assert_eq!(reply["error"]["code"], -32022);
        crate::testing::cleanup_database(&path);
    }

    #[tokio::test]
    async fn get_reads_through_the_assistant() {
        let (router, path) = router("editor", true).await;
        let params = json!({ "name": "get", "arguments": { "resource": "projects" } });
        let (_, reply) = send(&router, "organization-a", call(3, "tools/call", params)).await;
        assert_eq!(reply["result"]["isError"], false, "{reply}");
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("organization-a-project"), "{text}");
        crate::testing::cleanup_database(&path);
    }

    #[tokio::test]
    async fn fixed_wait_requires_a_bounded_duration_and_needs_no_application() {
        let (router, path) = router("editor", true).await;
        let wait = async |seconds: Value| {
            let params = json!({ "name": "get", "arguments": { "resource": "wait", "timeout_seconds": seconds } });
            let (_, reply) = send(&router, "organization-a", call(1, "tools/call", params)).await;
            reply["result"].clone()
        };
        for invalid in [Value::Null, json!(0), json!(1.5), json!(61)] {
            assert_eq!(wait(invalid).await["isError"], true);
        }
        let start = std::time::Instant::now();
        assert_eq!(wait(json!(1)).await["isError"], false);
        assert!(start.elapsed() >= std::time::Duration::from_secs(1));
        crate::testing::cleanup_database(&path);
    }

    #[tokio::test]
    async fn deployment_wait_uses_the_apps_successful_runs_unless_overridden() {
        let (state, path) = crate::testing::test_state().await;
        let org = crate::testing::granted("organization-a", "editor", 2);
        let (project, environment, app) =
            crate::testing::seed_application(&state, "organization-a").await;
        let read = async |resource: &str, timeout: Option<u64>| {
            let mut arguments = json!({ "resource": resource, "application": app });
            if let Some(seconds) = timeout {
                arguments["timeout_seconds"] = json!(seconds);
            }
            let params = json!({ "name": "get", "arguments": arguments });
            let result = super::call(&state, &org, &params).await.unwrap();
            assert_eq!(result["isError"], false, "{result}");
            serde_json::from_str::<Value>(result["content"][0]["text"].as_str().unwrap()).unwrap()
        };
        assert_eq!(read("wait_deployment", None).await["timeout_seconds"], 45);
        sqlx::query(
            "INSERT INTO application_deployment_runs (id, application_id, source_type, build_method, status, started_at, finished_at, triggered_by) VALUES
             ('a', ?1, 'git', 'docker', 'succeeded', 0, 32000, 'manual_deploy'),
             ('b', ?1, 'git', 'docker', 'succeeded', 0, 41001, 'manual_deploy'),
             ('c', ?1, 'git', 'docker', 'succeeded', 0, 190000, 'manual_deploy'),
             ('d', ?1, 'git', 'docker', 'failed', 0, 500, 'manual_deploy'),
             ('e', ?1, 'git', 'docker', 'succeeded', 0, 100, 'manual_stop'),
             ('f', ?1, 'git', 'docker', 'building', 1, NULL, 'manual_deploy')",
        ).bind(&app).execute(&state.db).await.unwrap();
        assert_eq!(
            read("deployments", None).await["recommended_wait_seconds"],
            42
        );
        assert_eq!(read("wait_deployment", None).await["timeout_seconds"], 42);
        let idle = read("wait_deployment", Some(60)).await;
        assert_eq!(idle["timeout_seconds"], 60);
        assert_eq!(idle["finished"], true);

        sqlx::query("UPDATE application_deployment_runs SET status = 'canceled' WHERE id = 'c'")
            .execute(&state.db)
            .await
            .unwrap();
        assert_eq!(read("wait_deployment", None).await["timeout_seconds"], 37);

        sqlx::query(
            "INSERT INTO deployment_jobs (id, application_id, project_id, environment_id, organization_id, run_id, source_type, source_snapshot, build_method, build_snapshot, status, queued_at)
             VALUES ('job', ?1, ?2, ?3, 'organization-a', 'f', 'git', '{}', 'docker', '{}', 'queued', 1)",
        ).bind(&app).bind(project).bind(environment).execute(&state.db).await.unwrap();
        assert_eq!(read("wait_deployment", Some(1)).await["finished"], false);
        crate::testing::cleanup_database(&path);
    }

    #[tokio::test]
    async fn a_zip_application_offers_its_source_and_says_how_to_rebuild_it() {
        use std::io::Write;

        let (state, path) = crate::testing::test_state().await;
        let (_, _, application_id) =
            crate::testing::seed_application(&state, "organization-a").await;
        sqlx::query("UPDATE organizations SET mcp_enabled = 1 WHERE id = 'organization-a'")
            .execute(&state.db)
            .await
            .unwrap();
        sqlx::query("UPDATE applications SET container_port = 4321 WHERE id = ?1")
            .bind(&application_id)
            .execute(&state.db)
            .await
            .unwrap();
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        zip.start_file("package.json", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"{}").unwrap();
        crate::deployment::source_archive::store(
            &state,
            &application_id,
            &zip.finish().unwrap().into_inner(),
        )
        .await
        .unwrap();
        crate::testing::seed_mcp_connection(&state, "organization-a", "editor", "connection").await;
        let mut connected = crate::testing::auth_user("editor");
        connected.token_id = Some("connection".to_owned());
        let router = Router::new()
            .route("/organizations/{organization_id}/mcp", post(mcp_handler))
            .layer(Extension(connected))
            .with_state(state);

        let params = json!({
            "name": "get",
            "arguments": { "resource": "source_archive", "application": application_id }
        });
        let (_, reply) = send(&router, "organization-a", call(3, "tools/call", params)).await;
        assert_eq!(reply["result"]["isError"], false, "{reply}");
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("/api/v1/assistant/downloads/"), "{text}");

        let params = json!({
            "name": "get",
            "arguments": { "resource": "source", "application": application_id }
        });
        let (_, reply) = send(&router, "organization-a", call(4, "tools/call", params)).await;
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        let source: Value = serde_json::from_str(text).unwrap();
        assert_eq!(source["source_upload"], true, "{text}");
        assert_eq!(source["container_port"], 4321, "{text}");
        crate::testing::cleanup_database(&path);
    }

    #[tokio::test]
    async fn an_application_not_built_from_a_zip_has_no_source_to_download() {
        let (router, path) = router("editor", true).await;
        let params = json!({
            "name": "get",
            "arguments": { "resource": "source_archive", "application": "organization-a-app" }
        });
        let (_, reply) = send(&router, "organization-a", call(3, "tools/call", params)).await;
        assert_eq!(reply["result"]["isError"], true, "{reply}");
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("no uploaded source ZIP"), "{text}");
        assert!(!text.contains("download_url"), "{text}");
        crate::testing::cleanup_database(&path);
    }

    #[tokio::test]
    async fn a_direct_stop_of_something_that_does_not_exist_says_so() {
        let (router, path) = router("editor", true).await;
        let params = json!({
            "name": "exec",
            "arguments": { "action": "stop", "application": "no-such-app" }
        });
        let (_, reply) = send(&router, "organization-a", call(4, "tools/call", params)).await;
        assert_eq!(reply["result"]["isError"], true, "{reply}");
        crate::testing::cleanup_database(&path);
    }

    #[tokio::test]
    async fn only_a_sysadmin_checks_or_installs_instance_updates() {
        let (router, path) = router("editor", true).await;
        for (id, arguments) in [
            (
                1,
                json!({ "name": "get", "arguments": { "resource": "instance_update" } }),
            ),
            (
                2,
                json!({ "name": "exec", "arguments": { "action": "update_instance", "version": "v9.9.9" } }),
            ),
        ] {
            let (_, reply) =
                send(&router, "organization-a", call(id, "tools/call", arguments)).await;
            assert_eq!(reply["result"]["isError"], true, "{reply}");
            let text = reply["result"]["content"][0]["text"].as_str().unwrap();
            assert!(text.contains("Only a sysadmin"), "{text}");
        }
        crate::testing::cleanup_database(&path);
    }

    #[tokio::test]
    async fn a_sysadmin_reads_instance_updates_and_cannot_install_what_was_not_found() {
        let (router, path) = router_as(crate::testing::sysadmin_user("editor"), true).await;
        let params = json!({ "name": "get", "arguments": { "resource": "instance_update" } });
        let (_, reply) = send(&router, "organization-a", call(1, "tools/call", params)).await;
        assert_eq!(reply["result"]["isError"], false, "{reply}");
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        let status: Value = serde_json::from_str(text).unwrap();
        // The test instance runs with the updater off, so nothing is installable.
        assert_eq!(status["can_install"], false, "{status}");
        assert!(status.get("current_version").is_some(), "{status}");

        let params = json!({
            "name": "exec",
            "arguments": { "action": "update_instance", "version": "v9.9.9" }
        });
        let (_, reply) = send(&router, "organization-a", call(2, "tools/call", params)).await;
        assert_eq!(reply["result"]["isError"], true, "{reply}");
        crate::testing::cleanup_database(&path);
    }

    #[tokio::test]
    async fn any_other_exec_is_confirmed_in_the_same_call() {
        let (router, path) = router("editor", true).await;
        let params = json!({
            "name": "exec",
            "arguments": { "action": "create_project", "name": "fresh", "reason": "test" }
        });
        let (_, reply) = send(&router, "organization-a", call(5, "tools/call", params)).await;
        assert_eq!(reply["result"]["isError"], false, "{reply}");
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("\"done\":true"), "{text}");
        assert!(text.contains("\"status\":\"applied\""), "{text}");
        crate::testing::cleanup_database(&path);
    }

    #[tokio::test]
    async fn an_outsider_cannot_reach_the_organization() {
        let (router, path) = router("outsider", true).await;
        let (status, _) = send(&router, "organization-a", call(1, "tools/list", json!({}))).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        crate::testing::cleanup_database(&path);
    }

    /// `editor` is Editor in both organizations: what organization-b has must
    /// still be out of reach through organization-a's MCP.
    #[tokio::test]
    async fn a_new_application_lands_on_a_group_of_this_organization_only() {
        let (state, path) = crate::testing::test_state().await;
        for organization in ["organization-a", "organization-b"] {
            crate::testing::seed_application(&state, organization).await;
            sqlx::query(
                "INSERT INTO server_groups (id, organization_id, name, description, created_at, updated_at) VALUES (?1 || '-group', ?1, 'web-' || ?1, '', 1, 1)",
            )
            .bind(organization)
            .execute(&state.db)
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO server_group_members (group_id, server_id, created_at) VALUES (?1 || '-group', ?1 || '-server', 1)",
            )
            .bind(organization)
            .execute(&state.db)
            .await
            .unwrap();
        }
        sqlx::query("UPDATE organizations SET mcp_enabled = 1 WHERE id = 'organization-a'")
            .execute(&state.db)
            .await
            .unwrap();
        let router = Router::new()
            .route("/organizations/{organization_id}/mcp", post(mcp_handler))
            .layer(Extension(crate::testing::auth_user("editor")))
            .with_state(state.clone());
        let create = |placement: Value| {
            let mut arguments = json!({
                "action": "create_application",
                "project": "organization-a-project",
                "name": "grouped",
                "reason": "test",
            });
            arguments
                .as_object_mut()
                .unwrap()
                .extend(placement.as_object().unwrap().clone());
            call(
                7,
                "tools/call",
                json!({ "name": "exec", "arguments": arguments }),
            )
        };
        let placed = || async {
            sqlx::query_as::<_, (Option<String>, Option<String>)>(
                "SELECT server_id, server_group_id FROM applications WHERE name = 'grouped'",
            )
            .fetch_optional(&state.db)
            .await
            .unwrap()
        };

        for foreign in [
            json!({ "server_group": "web-organization-b" }),
            json!({ "server_group": "organization-b-group" }),
            json!({ "server": "organization-b-server" }),
        ] {
            let (_, reply) = send(&router, "organization-a", create(foreign.clone())).await;
            assert_eq!(reply["result"]["isError"], true, "{foreign}: {reply}");
            assert_eq!(placed().await, None, "{foreign}");
        }

        let (_, reply) = send(
            &router,
            "organization-a",
            create(json!({ "server_group": "WEB-organization-a" })),
        )
        .await;
        assert_eq!(reply["result"]["isError"], false, "{reply}");
        assert_eq!(
            placed().await,
            Some((None, Some("organization-a-group".to_string())))
        );

        let (_, reply) = send(&router, "organization-a", call(8, "tools/call", json!({
            "name": "get",
            "arguments": { "resource": "applications", "project": "organization-a-project", "environment": "all" },
        })))
        .await;
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        assert!(
            text.contains("\"server_group\":\"web-organization-a\""),
            "{text}"
        );
        assert!(!text.contains("organization-b"), "{text}");

        crate::testing::cleanup_database(&path);
    }

    #[tokio::test]
    async fn get_reads_several_applications_in_one_call() {
        let (router, path) = router("editor", true).await;
        let params = json!({
            "name": "get",
            "arguments": { "resource": "source", "applications": ["organization-a-app", "no-such-app"] }
        });
        let (_, reply) = send(&router, "organization-a", call(3, "tools/call", params)).await;
        assert_eq!(reply["result"]["isError"], false, "{reply}");
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        let value: Value = serde_json::from_str(text).unwrap();
        let results = value["results"].as_array().unwrap();
        assert_eq!(results.len(), 2, "{text}");
        assert_eq!(results[0]["application"], "organization-a-app");
        assert!(results[0]["result"].get("error").is_none(), "{text}");
        assert_eq!(results[1]["application"], "no-such-app");
        assert!(results[1]["result"].get("error").is_some(), "{text}");

        let params = json!({
            "name": "get",
            "arguments": { "resource": "source", "application": "a", "applications": ["b"] }
        });
        let (_, reply) = send(&router, "organization-a", call(4, "tools/call", params)).await;
        assert_eq!(reply["result"]["isError"], true, "{reply}");
        crate::testing::cleanup_database(&path);
    }

    #[tokio::test]
    async fn deleting_an_application_is_applied_by_the_call() {
        let (router, path) = router("editor", true).await;
        let params = json!({
            "name": "exec",
            "arguments": { "action": "delete_application", "application": "organization-a-app", "reason": "test" }
        });
        let (_, reply) = send(&router, "organization-a", call(5, "tools/call", params)).await;
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("\"done\":true"), "{text}");
        assert!(text.contains("\"status\":\"applied\""), "{text}");

        let params = json!({ "name": "get", "arguments": { "resource": "applications", "environment": "all" } });
        let (_, reply) = send(&router, "organization-a", call(6, "tools/call", params)).await;
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        assert!(!text.contains("organization-a-app"), "{text}");
        crate::testing::cleanup_database(&path);
    }

    #[tokio::test]
    async fn an_mcp_upload_applies_its_proposal_without_a_person() {
        let (state, path) = crate::testing::test_state().await;
        crate::testing::seed_application(&state, "organization-a").await;
        sqlx::query("UPDATE organizations SET mcp_enabled = 1 WHERE id = 'organization-a'")
            .execute(&state.db)
            .await
            .unwrap();
        let router = Router::new()
            .route("/organizations/{organization_id}/mcp", post(mcp_handler))
            .layer(Extension(crate::testing::auth_user("editor")))
            .with_state(state.clone());
        let params = json!({
            "name": "exec",
            "arguments": { "action": "create_project", "name": "uploaded", "icon_upload": true, "reason": "test" }
        });
        let (_, reply) = send(&router, "organization-a", call(5, "tools/call", params)).await;
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        let result: Value = serde_json::from_str(text).unwrap();
        let upload_url = result["upload_url"].as_str().unwrap();
        let mut parts = upload_url.rsplit('/');
        let token = parts.next().unwrap();
        let action_id = parts.next().unwrap();

        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="10"/></svg>"#;
        crate::assistant::actions::stage_upload(&state, action_id, token, svg)
            .await
            .unwrap();
        let applied = crate::assistant::actions::confirm_mcp_upload(&state, action_id)
            .await
            .unwrap()
            .expect("an MCP proposal applies with its upload");
        assert_eq!(applied.status, "applied");
        let projects: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM projects WHERE organization_id = 'organization-a' AND name = 'uploaded'",
        )
        .fetch_one(&state.db)
        .await
        .unwrap();
        assert_eq!(projects, 1);
        crate::testing::cleanup_database(&path);
    }

    #[tokio::test]
    async fn a_static_site_without_its_upload_still_waits() {
        let (router, path) = router("editor", true).await;
        let params = json!({
            "name": "exec",
            "arguments": { "action": "deploy_static_site", "project": "fresh", "name": "site", "server": "organization-a-server", "reason": "test" }
        });
        let (_, reply) = send(&router, "organization-a", call(5, "tools/call", params)).await;
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("\"proposed\":true"), "{text}");
        assert!(text.contains("upload_url"), "{text}");
        crate::testing::cleanup_database(&path);
    }

    #[tokio::test]
    async fn an_icon_upload_waits_and_a_named_icon_does_not() {
        let (router, path) = router("editor", true).await;
        let waits = json!({
            "name": "exec",
            "arguments": { "action": "create_project", "name": "uploaded", "icon_upload": true, "reason": "test" }
        });
        let (_, reply) = send(&router, "organization-a", call(5, "tools/call", waits)).await;
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("\"proposed\":true"), "{text}");
        assert!(text.contains("upload_url"), "{text}");

        let now = json!({
            "name": "exec",
            "arguments": { "action": "create_project", "name": "named", "icon": "rocket", "reason": "test" }
        });
        let (_, reply) = send(&router, "organization-a", call(5, "tools/call", now)).await;
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("\"status\":\"applied\""), "{text}");
        crate::testing::cleanup_database(&path);
    }

    #[tokio::test]
    async fn an_unknown_method_is_a_json_rpc_error() {
        let (router, path) = router("editor", true).await;
        let (_, reply) = send(
            &router,
            "organization-a",
            call(6, "resources/list", json!({})),
        )
        .await;
        assert_eq!(reply["error"]["code"], -32601);
        crate::testing::cleanup_database(&path);
    }

    #[tokio::test]
    async fn get_templates_always_offers_the_internal_databases() {
        let (router, path) = router("editor", true).await;
        let params = json!({ "name": "get", "arguments": { "resource": "templates" } });
        let (_, reply) = send(&router, "organization-a", call(7, "tools/call", params)).await;
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("postgres"), "{text}");
        crate::testing::cleanup_database(&path);
    }

    /// The real catalog, when the network is there.
    #[tokio::test]
    #[ignore = "needs the network"]
    async fn get_templates_searches_the_catalog_and_asks_when_it_is_ambiguous() {
        let (router, path) = router("editor", true).await;
        let params = json!({
            "name": "get",
            "arguments": { "resource": "templates", "query": "uptime" }
        });
        let (_, reply) = send(&router, "organization-a", call(8, "tools/call", params)).await;
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("uptime-kuma"), "{text}");
        assert!(text.contains("Ask the user"), "{text}");
        crate::testing::cleanup_database(&path);
    }
}
