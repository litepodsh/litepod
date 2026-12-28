use crate::dtos::response::AppError;
use crate::dtos::user::{McpConnectionDto, UserDto, UserOrganizationDto, UserWithOrgsDto};
use crate::git::repositories::{oauth, organization, organization_member, user};
use crate::state::state::SharedState;

pub async fn mcp_connections(
    state: &SharedState,
    user_id: &str,
) -> Result<Vec<McpConnectionDto>, AppError> {
    Ok(oauth::list_sessions(state, user_id)
        .await?
        .into_iter()
        .map(|row| McpConnectionDto {
            id: row.id,
            client_name: row.client_name,
            agent: row.agent,
            organization_name: row.organization_name,
            created_at: row.created_at,
            expires_at: row.expires_at,
            closed_at: row.closed_at,
            last_used_at: row.last_used_at,
        })
        .collect())
}

pub async fn list_users(state: &SharedState) -> Result<Vec<UserWithOrgsDto>, AppError> {
    let rows = user::list_all_users(state)
        .await
        .map_err(|e| AppError::DatabaseError(e))?;
    let mut usage = user::list_usage(state).await?;
    let mut running = user::list_running_work(state).await?;
    let mut open_connections = oauth::count_open_sessions(state).await?;
    let mut reactivation_requests = user::list_reactivation_requests(state).await?;

    let mut users = Vec::new();
    for row in rows {
        let organizations = organization::list_organizations_for_user(state, &row.id).await?;
        let memberships = organization_member::list_memberships_for_user(state, &row.id).await?;
        let mut by_org: std::collections::HashMap<String, (i64, String, String)> =
            std::collections::HashMap::new();
        for m in memberships {
            by_org.insert(m.organization_id, (m.role_id, m.role_name, m.joined_at));
        }
        let orgs: Vec<UserOrganizationDto> = organizations
            .into_iter()
            .map(|o| {
                let (role_id, role_name, joined_at) =
                    by_org
                        .get(&o.id)
                        .cloned()
                        .unwrap_or((0, String::new(), String::new()));
                UserOrganizationDto {
                    id: o.id,
                    name: o.name,
                    slug: o.slug,
                    is_root: o.is_root,
                    role_id,
                    role_name,
                    joined_at,
                }
            })
            .collect();
        let is_sysadmin = user::is_sysadmin(state, &row.id).await;
        let disabled = user::is_disabled(&row);
        let (reactivation_requested_at, reactivation_message) =
            reactivation_requests.remove(&row.id).unzip();
        let activity = running
            .remove(&row.id)
            .map(|(action, target)| (action, Some(target)))
            .or_else(|| {
                crate::users::presence::status(&row.id).map(|recent| (recent.action, recent.target))
            })
            .filter(|_| !disabled);
        let online = activity.is_some();
        let (recent_action, recent_action_target) = activity.unzip();
        let recent_action_target = recent_action_target.flatten();
        let usage = usage.remove(&row.id).unwrap_or_default();
        let mcp_connections = open_connections.remove(&row.id).unwrap_or(0);
        users.push(UserWithOrgsDto {
            id: row.id,
            email: row.email,
            name: row.name,
            created_at: row.created_at,
            disabled,
            reactivation_requested_at,
            reactivation_message: reactivation_message.flatten(),
            is_sysadmin,
            online,
            recent_action,
            recent_action_target,
            last_login_at: usage.last_login_at,
            remote_servers: usage.remote_servers,
            remote_servers_ready: usage.remote_servers_ready,
            mcp_connections,
            applications: usage.applications,
            applications_running: usage.applications_running,
            organizations: orgs,
        });
    }
    Ok(users)
}

pub async fn get_user(state: &SharedState, user_id: &str) -> Result<UserDto, AppError> {
    let row = user::get_user_by_id(state, user_id)
        .await
        .ok_or(AppError::UserNotFound)?;

    let is_sysadmin = user::is_sysadmin(state, &row.id).await;
    Ok(UserDto {
        id: row.id,
        email: row.email,
        name: row.name,
        is_sysadmin,
        created_at: row.created_at,
    })
}
