use axum::{
    extract::{MatchedPath, Request, State},
    http::{HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::Response,
};
use axum_extra::extract::cookie::CookieJar;
use chrono::Utc;

use crate::git::repositories::{personal_access_token, session, user};
use crate::state::state::SharedState;

#[derive(Clone, Debug)]
pub struct AuthUser {
    pub user_id: String,
    pub email: String,
    pub name: String,
    pub is_sysadmin: bool,
    /// Set when this request authenticated via `Authorization: Bearer` (a
    /// personal access token) instead of the session cookie. `None` for a
    /// normal browser session. Carried on `AuthUser` — rather than looked up
    /// separately — so every existing caller that already has an `AuthUser`
    /// (e.g. for an audit log entry) gets token attribution for free.
    pub token_id: Option<String>,
    pub token_name: Option<String>,
}

/// The scopes of the personal access token that authenticated this request.
/// `org_scope.rs` reads this to cap the role a token can act with; absent
/// entirely for a cookie-authenticated request.
#[derive(Clone, Debug)]
pub struct TokenScopes(pub Vec<String>);

#[derive(Clone)]
pub struct SupportView {
    pub user_id: String,
    pub active: bool,
}

pub const SUPPORT_VIEW_PATH: &str = "/api/v1/admin/support-view";

// Only these reads can run as the customer. Account secrets, downloads,
// terminal upgrades and routes added later stay outside the support view.
fn support_read(route: &str) -> bool {
    matches!(
        route,
        "/api/v1/auth/me"
            | "/api/v1/system/version"
            | "/api/v1/runtime"
            | "/api/v1/organizations/{organization_id}/onboarding"
            | "/api/v1/organizations"
            | "/api/v1/organizations/{organization_id}"
            | "/api/v1/organizations/{organization_id}/icon/{filename}"
            | "/api/v1/organizations/{organization_id}/me/permissions"
            | "/api/v1/organizations/{organization_id}/members"
            | "/api/v1/organizations/{organization_id}/dashboard"
            | "/api/v1/organizations/{organization_id}/apps/summary"
            | "/api/v1/organizations/{organization_id}/applications-stats"
            | "/api/v1/organizations/{organization_id}/deployment-queue"
            | "/api/v1/organizations/{organization_id}/servers"
            | "/api/v1/organizations/{organization_id}/projects"
            | "/api/v1/organizations/{organization_id}/projects/{project_id}"
            | "/api/v1/organizations/{organization_id}/projects/{project_id}/icon/{filename}"
            | "/api/v1/organizations/{organization_id}/analytics/sparklines"
            | "/api/v1/organizations/{organization_id}/projects/{project_id}/environments/{environment_id}/applications/{application_id}/deployment"
    )
}

pub async fn auth_middleware(
    State(state): State<SharedState>,
    jar: CookieJar,
    mut request: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    let token = crate::utils::cookie::session_token(&jar);

    let (auth_user, token_scopes) = if let Some(token) = token {
        // The lookup can fail with a database error if maintenance makes the local
        // file briefly unavailable (the window of a backup snapshot). Map that to 503
        // so the client doesn't mistake it for a missing/invalid session and log the
        // user out.
        let identity = session::get_session_identity_result(&state, &token)
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
            .ok_or(StatusCode::UNAUTHORIZED)?;

        let now = Utc::now().naive_utc();
        let expires =
            chrono::NaiveDateTime::parse_from_str(&identity.expires_at, "%Y-%m-%d %H:%M:%S")
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        if now > expires {
            let _ = session::revoke_session(&state, &token).await;
            return Err(StatusCode::UNAUTHORIZED);
        }

        let user_row = identity.user;
        if !user_row.is_active {
            return Err(StatusCode::UNAUTHORIZED);
        }

        let mut actor = AuthUser {
            user_id: user_row.id,
            email: user_row.email,
            name: user_row.name,
            is_sysadmin: user_row.is_sysadmin,
            token_id: None,
            token_name: None,
        };
        let mut scopes = None;
        if let Some(target_id) = identity.support_user_id {
            let route = request
                .extensions()
                .get::<MatchedPath>()
                .map_or("", MatchedPath::as_str);
            let ending = request.method() == Method::DELETE && route == SUPPORT_VIEW_PATH;
            if ending {
                request.extensions_mut().insert(SupportView {
                    user_id: target_id,
                    active: false,
                });
            } else {
                if request.method() != Method::GET || !support_read(route) {
                    return Err(StatusCode::FORBIDDEN);
                }
                let can_view = state.is_cloud && actor.is_sysadmin && identity.support_active;
                let target = if can_view {
                    user::get_user_by_id(&state, &target_id)
                        .await
                        .filter(user::is_active)
                } else {
                    None
                };
                actor.is_sysadmin = false;
                let active = if let Some(target) = target
                    && !user::is_sysadmin(&state, &target.id).await
                {
                    actor.user_id = target.id;
                    actor.name = target.name;
                    actor.email = target.email;
                    scopes = Some(TokenScopes(vec!["read".to_owned()]));
                    true
                } else {
                    if route != "/api/v1/auth/me" && route != "/api/v1/system/version" {
                        return Err(StatusCode::FORBIDDEN);
                    }
                    false
                };
                request.extensions_mut().insert(SupportView {
                    user_id: target_id,
                    active,
                });
            }
        }
        (actor, scopes)
    } else if let Some(bearer) = bearer_token(&request) {
        let (token_row, user_row) =
            personal_access_token::find_active_identity_by_digest(&state, &bearer)
                .await
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
                .ok_or(StatusCode::UNAUTHORIZED)?;

        if let Some(expires_at) = &token_row.expires_at {
            let now = Utc::now().naive_utc();
            let expires = chrono::NaiveDateTime::parse_from_str(expires_at, "%Y-%m-%d %H:%M:%S")
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
            if now >= expires {
                let _ = personal_access_token::revoke(&state, &token_row.id).await;
                return Err(StatusCode::UNAUTHORIZED);
            }
        }

        let scopes: Vec<String> = serde_json::from_str(&token_row.scopes).unwrap_or_default();
        let shell = scopes.iter().any(|scope| scope == "cli.app.exec");
        if shell && !bearer.starts_with("lp_cli_") {
            return Err(StatusCode::FORBIDDEN);
        }
        // Device grants require explicit consent even for a SysAdmin.
        if bearer.starts_with("lp_cli_") {
            let route = request
                .extensions()
                .get::<MatchedPath>()
                .map_or("", MatchedPath::as_str);
            let allowed = match route {
                "/api/v1/auth/me"
                | "/api/v1/organizations"
                | "/api/v1/organizations/{organization_id}/apps/summary"
                | "/api/v1/organizations/{organization_id}/applications-stats"
                | "/api/v1/organizations/{organization_id}/projects/{project_id}/environments/{environment_id}/applications/{application_id}/deployment-runs" => {
                    request.method() == Method::GET
                }
                "/api/v1/organizations/{organization_id}/projects/{project_id}/environments/{environment_id}/applications/{application_id}/containers/{container_id}/exec" => {
                    shell && request.method() == Method::POST
                }
                "/api/v1/organizations/{organization_id}/projects/{project_id}/environments/{environment_id}/applications/{application_id}/containers/{container_id}/exec/{exec_id}/ws" => {
                    shell && request.method() == Method::GET
                }
                "/api/v1/organizations/{organization_id}/projects/{project_id}/environments/{environment_id}/applications/{application_id}/log-targets"
                | "/api/v1/organizations/{organization_id}/projects/{project_id}/environments/{environment_id}/applications/{application_id}/deployment-runs/{run_id}"
                | "/api/v1/organizations/{organization_id}/projects/{project_id}/environments/{environment_id}/applications/{application_id}/logs" => {
                    request.method() == Method::GET
                        && scopes.iter().any(|scope| scope == "app.logs.read")
                }
                "/api/v1/organizations/{organization_id}/projects/{project_id}/environments/{environment_id}/applications/{application_id}/deploy"
                | "/api/v1/organizations/{organization_id}/projects/{project_id}/environments/{environment_id}/applications/{application_id}/start"
                | "/api/v1/organizations/{organization_id}/projects/{project_id}/environments/{environment_id}/applications/{application_id}/stop"
                | "/api/v1/organizations/{organization_id}/projects/{project_id}/environments/{environment_id}/applications/{application_id}/deployment-runs/{run_id}/rollback" => {
                    request.method() == Method::POST
                        && scopes.iter().any(|scope| scope == "app.deploy")
                }
                _ => false,
            };
            if !allowed {
                return Err(StatusCode::FORBIDDEN);
            }
        }

        // An OAuth access token is not an API key: off its MCP route it is no token at all.
        if let Some(organization) = &token_row.mcp_organization_id
            && crate::security::middleware::csrf::mcp_path_organization(request.uri().path())
                != Some(organization.as_str())
        {
            return Err(StatusCode::UNAUTHORIZED);
        }

        if !user_row.is_active {
            return Err(StatusCode::UNAUTHORIZED);
        }

        personal_access_token::touch_last_used(&state, &token_row.id).await;

        (
            AuthUser {
                user_id: user_row.id,
                email: user_row.email,
                name: user_row.name,
                is_sysadmin: user_row.is_sysadmin,
                token_id: Some(token_row.id),
                token_name: Some(token_row.name),
            },
            Some(TokenScopes(scopes)),
        )
    } else {
        return Err(StatusCode::UNAUTHORIZED);
    };

    request.extensions_mut().insert(auth_user);
    if let Some(scopes) = token_scopes {
        request.extensions_mut().insert(scopes);
    }
    let changes_identity = request.extensions().get::<SupportView>().is_some()
        || matches!(
            request.uri().path(),
            "/api/v1/auth/me" | "/api/v1/organizations"
        );
    let mut response = next.run(request).await;
    if state.is_cloud && changes_identity {
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    Ok(response)
}

fn bearer_token(request: &Request) -> Option<String> {
    let value = request
        .headers()
        .get(axum::http::header::AUTHORIZATION)?
        .to_str()
        .ok()?;
    value.strip_prefix("Bearer ").map(|s| s.trim().to_string())
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::{StatusCode, header};
    use axum::routing::get;
    use axum::{Extension, Router, middleware};
    use tower::ServiceExt;

    use super::*;
    use crate::git::repositories::personal_access_token;
    use crate::testing::{cleanup_database, test_state};
    use crate::utils::security::generate_token;

    fn probe_router(state: SharedState) -> Router {
        async fn whoami(Extension(user): Extension<AuthUser>) -> String {
            user.token_id.unwrap_or_default()
        }
        Router::new()
            .route("/probe", get(whoami))
            .route("/api/v1/organizations", get(whoami).post(whoami))
            .route("/api/v1/organizations/{organization_id}/projects/{project_id}/environments/{environment_id}/applications/{application_id}/containers/{container_id}/exec",get(whoami).post(whoami))
            .route("/api/v1/organizations/{organization_id}/projects/{project_id}/environments/{environment_id}/applications/{application_id}/logs", get(whoami))
            .route("/api/v1/organizations/{organization_id}/projects/{project_id}/environments/{environment_id}/applications/{application_id}/deploy", get(whoami).post(whoami))
            .route("/api/v1/organizations/{organization_id}/mcp", get(whoami))
            .route("/api/v1/account/tokens", get(whoami))
            .layer(middleware::from_fn_with_state(
                state.clone(),
                auth_middleware,
            ))
            .with_state(state)
    }

    fn bearer_request(token: &str) -> Request<Body> {
        bearer_request_to("/probe", token)
    }

    fn bearer_request_to(uri: &str, token: &str) -> Request<Body> {
        Request::builder()
            .uri(uri)
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::empty())
            .unwrap()
    }

    #[tokio::test]
    async fn a_valid_bearer_token_authenticates_and_carries_its_own_id() {
        let (state, path) = test_state().await;
        let token = generate_token();
        personal_access_token::create(
            &state,
            "token-1",
            "editor",
            "ci",
            &token,
            "lp_abc",
            "[\"read\"]",
            None,
            None,
        )
        .await
        .unwrap();

        let response = probe_router(state.clone())
            .oneshot(bearer_request(&token))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(std::str::from_utf8(&body).unwrap(), "token-1");

        cleanup_database(&path);
    }

    #[tokio::test]
    async fn a_garbage_bearer_token_is_rejected() {
        let (state, path) = test_state().await;
        let response = probe_router(state)
            .oneshot(bearer_request("not-a-real-token"))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        cleanup_database(&path);
    }

    #[tokio::test]
    async fn an_expired_bearer_token_is_rejected_and_revoked() {
        let (state, path) = test_state().await;
        let token = generate_token();
        personal_access_token::create(
            &state,
            "token-1",
            "editor",
            "ci",
            &token,
            "lp_abc",
            "[\"read\"]",
            Some("2000-01-01 00:00:00"),
            None,
        )
        .await
        .unwrap();

        let response = probe_router(state.clone())
            .oneshot(bearer_request(&token))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert!(
            personal_access_token::find_active_by_digest(&state, &token)
                .await
                .unwrap()
                .is_none(),
            "an expired token should be revoked on use, same as an expired session"
        );

        cleanup_database(&path);
    }

    #[tokio::test]
    async fn cli_device_token_requires_explicit_log_and_deploy_scopes() {
        let (state, path) = test_state().await;
        let exec =
            "/api/v1/organizations/o/projects/p/environments/e/applications/a/containers/c/exec";
        let deploy = "/api/v1/organizations/o/projects/p/environments/e/applications/a/deploy";
        let logs = "/api/v1/organizations/o/projects/p/environments/e/applications/a/logs";
        let token = format!("lp_cli_{}", generate_token());
        personal_access_token::create(
            &state,
            "token-1",
            "editor",
            "Litepod CLI",
            &token,
            &token[..17],
            "[\"org.read\"]",
            None,
            None,
        )
        .await
        .unwrap();
        for (method, uri, expected) in [
            (Method::GET, "/api/v1/organizations", StatusCode::OK),
            (Method::GET, logs, StatusCode::FORBIDDEN),
            (Method::POST, deploy, StatusCode::FORBIDDEN),
            (Method::POST, exec, StatusCode::FORBIDDEN),
            (Method::POST, "/api/v1/organizations", StatusCode::FORBIDDEN),
            (Method::GET, "/api/v1/account/tokens", StatusCode::FORBIDDEN),
        ] {
            let mut request = bearer_request_to(uri, &token);
            *request.method_mut() = method;
            assert_eq!(
                probe_router(state.clone())
                    .oneshot(request)
                    .await
                    .unwrap()
                    .status(),
                expected
            );
        }
        let scoped = format!("lp_cli_{}", generate_token());
        personal_access_token::create(
            &state,
            "token-2",
            "editor",
            "Litepod CLI",
            &scoped,
            &scoped[..17],
            r#"["org.read","app.logs.read","app.deploy","cli.app.exec"]"#,
            None,
            None,
        )
        .await
        .unwrap();
        for (method, uri, expected) in [
            (Method::POST, deploy, StatusCode::OK),
            (Method::POST, exec, StatusCode::OK),
            (Method::GET, exec, StatusCode::FORBIDDEN),
            (Method::GET, deploy, StatusCode::FORBIDDEN),
            (Method::POST, "/api/v1/organizations", StatusCode::FORBIDDEN),
        ] {
            let mut request = bearer_request_to(uri, &scoped);
            *request.method_mut() = method;
            assert_eq!(
                probe_router(state.clone())
                    .oneshot(request)
                    .await
                    .unwrap()
                    .status(),
                expected
            );
        }
        let response = probe_router(state.clone())
            .oneshot(bearer_request_to(logs, &scoped))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        cleanup_database(&path);
    }

    #[tokio::test]
    async fn an_mcp_pinned_token_is_refused_off_its_route() {
        let (state, path) = test_state().await;
        let token = generate_token();
        personal_access_token::create(
            &state,
            "token-1",
            "editor",
            "MCP · Claude",
            &token,
            "lp_abc",
            "[\"write\"]",
            None,
            Some("organization-a"),
        )
        .await
        .unwrap();

        for (uri, expected) in [
            ("/api/v1/organizations/organization-a/mcp", StatusCode::OK),
            (
                "/api/v1/organizations/organization-b/mcp",
                StatusCode::UNAUTHORIZED,
            ),
            ("/api/v1/account/tokens", StatusCode::UNAUTHORIZED),
        ] {
            let response = probe_router(state.clone())
                .oneshot(bearer_request_to(uri, &token))
                .await
                .unwrap();
            assert_eq!(response.status(), expected, "{uri}");
        }

        cleanup_database(&path);
    }
}
