use axum::{
    Extension, Json,
    extract::{Query, State},
    response::IntoResponse,
};
use serde::{Deserialize, Serialize};
use sqlx::Row;

use crate::dtos::response::{AppError, ok};
use crate::security::middleware::auth::AuthUser;
use crate::security::security_events;
use crate::state::state::SharedState;

const MAX_LIMIT: i64 = 200;

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct SecurityEventsQuery {
    /// Events about or performed by this user.
    pub user_id: Option<String>,
    pub ip: Option<String>,
    pub action: Option<String>,
    /// Only rows the anomaly detector flagged.
    #[serde(default)]
    pub flagged: bool,
    #[serde(default)]
    pub sign_ins_and_outs: bool,
    /// Keyset cursor: the last `id` of the previous page.
    pub before: Option<String>,
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct SecurityEventDto {
    pub id: String,
    pub action: String,
    pub user_id: Option<String>,
    pub user_email: Option<String>,
    pub user_name: Option<String>,
    pub actor_user_id: Option<String>,
    pub actor_email: Option<String>,
    pub actor_token_name: Option<String>,
    pub metadata: Option<String>,
    pub source_ip: Option<String>,
    pub user_agent: Option<String>,
    pub country: Option<String>,
    pub city: Option<String>,
    pub asn: Option<String>,
    pub flag: Option<String>,
    pub created_at: String,
}

async fn require_cloud_sysadmin(state: &SharedState, user: &AuthUser) -> Result<(), AppError> {
    crate::handler::common::require_cloud_sysadmin(state, user).await
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/security-events",
    params(
        ("user_id" = Option<String>, Query, description = "Events about or by this user"),
        ("ip" = Option<String>, Query, description = "Exact source IP"),
        ("action" = Option<String>, Query, description = "Exact action, e.g. auth.login"),
        ("flagged" = Option<bool>, Query, description = "Only suspicious events"),
        ("sign_ins_and_outs" = Option<bool>, Query, description = "Only sign-ins and sign-outs"),
        ("before" = Option<String>, Query, description = "Return events older than this id"),
        ("limit" = Option<i64>, Query, description = "Page size, at most 200"),
    ),
    responses(
        (status = 200, description = "Security events, newest first (cloud SysAdmin only)", body = [SecurityEventDto]),
    ),
    tag = "users"
)]
pub async fn list_security_events_handler(
    State(state): State<SharedState>,
    Extension(user): Extension<AuthUser>,
    Query(query): Query<SecurityEventsQuery>,
) -> Result<impl IntoResponse, AppError> {
    require_cloud_sysadmin(&state, &user).await?;
    let blank = |value: Option<String>| value.filter(|value| !value.trim().is_empty());
    let conn = crate::git::repositories::db::get_conn(&state).await;
    let rows = sqlx::query(
        "SELECT e.id, e.action, e.user_id, u.email, u.name, e.actor_user_id, a.email, e.actor_token_name,
                e.metadata, e.source_ip, e.user_agent, e.country, e.city, e.asn, e.flag, e.created_at
         FROM security_events e
         LEFT JOIN users u ON u.id = e.user_id
         LEFT JOIN users a ON a.id = e.actor_user_id
         WHERE (?1 IS NULL OR e.user_id = ?1 OR e.actor_user_id = ?1)
           AND (?2 IS NULL OR e.source_ip = ?2)
           AND (?3 IS NULL OR e.action = ?3)
           AND (?4 = 0 OR e.flag IS NOT NULL)
           AND (?5 IS NULL OR e.id < ?5)
           AND (?7 = 0 OR e.action IN ('auth.login', 'auth.login_sso', 'auth.logout'))
         ORDER BY e.id DESC
         LIMIT ?6",
    )
    .bind(blank(query.user_id))
    .bind(blank(query.ip))
    .bind(blank(query.action))
    .bind(query.flagged)
    .bind(blank(query.before))
    .bind(query.limit.unwrap_or(100).clamp(1, MAX_LIMIT))
    .bind(query.sign_ins_and_outs)
    .fetch_all(&conn)
    .await
    .map_err(|e| AppError::DatabaseError(e.to_string()))?;
    let events = rows
        .iter()
        .map(|row| {
            Ok(SecurityEventDto {
                id: row.try_get(0)?,
                action: row.try_get(1)?,
                user_id: row.try_get(2)?,
                user_email: row.try_get(3)?,
                user_name: row.try_get(4)?,
                actor_user_id: row.try_get(5)?,
                actor_email: row.try_get(6)?,
                actor_token_name: row.try_get(7)?,
                metadata: row.try_get(8)?,
                source_ip: row.try_get(9)?,
                user_agent: row.try_get(10)?,
                country: row.try_get(11)?,
                city: row.try_get(12)?,
                asn: row.try_get(13)?,
                flag: row.try_get(14)?,
                created_at: row.try_get(15)?,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(|e| AppError::DatabaseError(e.to_string()))?;
    Ok(ok(events))
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct SecurityEventRetentionDto {
    pub retention_days: i64,
    pub default_days: i64,
    pub max_days: i64,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct UpdateSecurityEventRetentionRequest {
    pub retention_days: i64,
}

async fn retention_dto(state: &SharedState) -> Result<SecurityEventRetentionDto, AppError> {
    Ok(SecurityEventRetentionDto {
        retention_days: security_events::retention_days(state)
            .await
            .map_err(AppError::DatabaseError)?,
        default_days: security_events::DEFAULT_RETENTION_DAYS,
        max_days: security_events::MAX_RETENTION_DAYS,
    })
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/security-events/retention",
    responses(
        (status = 200, description = "How long security events are kept (cloud SysAdmin only)", body = SecurityEventRetentionDto),
    ),
    tag = "users"
)]
pub async fn get_retention_handler(
    State(state): State<SharedState>,
    Extension(user): Extension<AuthUser>,
) -> Result<impl IntoResponse, AppError> {
    require_cloud_sysadmin(&state, &user).await?;
    Ok(ok(retention_dto(&state).await?))
}

#[utoipa::path(
    put,
    path = "/api/v1/admin/security-events/retention",
    request_body = UpdateSecurityEventRetentionRequest,
    responses(
        (status = 200, description = "Updated retention", body = SecurityEventRetentionDto),
        (status = 400, description = "Outside the allowed range"),
    ),
    tag = "users"
)]
pub async fn update_retention_handler(
    State(state): State<SharedState>,
    Extension(user): Extension<AuthUser>,
    Json(request): Json<UpdateSecurityEventRetentionRequest>,
) -> Result<impl IntoResponse, AppError> {
    require_cloud_sysadmin(&state, &user).await?;
    let (min, max) = (
        security_events::DEFAULT_RETENTION_DAYS,
        security_events::MAX_RETENTION_DAYS,
    );
    if !(min..=max).contains(&request.retention_days) {
        return Err(AppError::ValidationError(format!(
            "Retention must be between {min} and {max} days"
        )));
    }
    security_events::set_retention_days(&state, request.retention_days)
        .await
        .map_err(AppError::DatabaseError)?;
    let _ = security_events::record(
        &state,
        None,
        &user,
        "settings.security_event_retention_updated",
        Some(&request.retention_days.to_string()),
    )
    .await;
    Ok(ok(retention_dto(&state).await?))
}
