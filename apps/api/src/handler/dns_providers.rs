use axum::{
    Json,
    extract::{Path, State},
    response::IntoResponse,
};
use serde::{Deserialize, Serialize};

use crate::{
    dtos::response::{AppError, created, ok},
    git::repositories::db::get_conn,
    security::authz::extract::{RequireOrg, perm},
    state::state::SharedState,
    utils::{
        http,
        security::{encrypt_data, get_encryption_key},
    },
};

#[derive(Deserialize)]
pub struct CloudflareInput {
    zone_id: String,
    api_token: String,
}

#[derive(Deserialize, Serialize)]
struct CloudflareZone {
    #[serde(rename(deserialize = "id"))]
    zone_id: String,
    #[serde(rename(deserialize = "name"))]
    zone_name: String,
}

#[derive(Deserialize)]
struct ZoneResponse {
    success: bool,
    result: Option<CloudflareZone>,
}

impl ZoneResponse {
    fn verified_zone(self, expected_id: &str) -> Result<CloudflareZone, AppError> {
        self.result
            .filter(|zone| {
                self.success && zone.zone_id == expected_id && !zone.zone_name.is_empty()
            })
            .ok_or_else(|| AppError::ValidationError("Cloudflare did not verify this zone".into()))
    }
}

fn valid_zone_id(value: &str) -> bool {
    value.len() == 32 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

impl CloudflareInput {
    async fn check_zone(&self) -> Result<CloudflareZone, AppError> {
        let zone_id = self.zone_id.trim().to_ascii_lowercase();
        if !valid_zone_id(&zone_id) {
            return Err(AppError::ValidationError(
                "Cloudflare Zone ID must contain 32 hexadecimal characters".into(),
            ));
        }
        let token = self.api_token.trim();
        if token.is_empty()
            || token.len() > 512
            || !token.bytes().all(|byte| byte.is_ascii_graphic())
        {
            return Err(AppError::ValidationError(
                "Invalid Cloudflare API token".into(),
            ));
        }

        let response = http::client()
            .get(format!(
                "https://api.cloudflare.com/client/v4/zones/{zone_id}"
            ))
            .bearer_auth(token)
            .send()
            .await
            .map_err(|_| AppError::ValidationError("Could not reach Cloudflare".into()))?;
        if !response.status().is_success() {
            return Err(AppError::ValidationError(format!(
                "Cloudflare zone lookup failed (HTTP {}). Check the Zone ID and grant Zone Read for this zone",
                response.status().as_u16()
            )));
        }
        response
            .json::<ZoneResponse>()
            .await
            .map_err(|_| AppError::ValidationError("Invalid Cloudflare zone response".into()))?
            .verified_zone(&zone_id)
    }
}

pub async fn list_cloudflare(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::OrgRead>,
) -> Result<impl IntoResponse, AppError> {
    let pool = get_conn(&state).await;
    let zones = sqlx::query_as::<_, (String, String)>(
        "SELECT zone_id, zone_name FROM cloudflare_dns_zones WHERE organization_id = ? ORDER BY zone_name, zone_id",
    )
    .bind(org.organization_id)
    .fetch_all(&pool)
    .await
    .map_err(db_error)?;
    Ok(ok(zones
        .into_iter()
        .map(|(zone_id, zone_name)| CloudflareZone { zone_id, zone_name })
        .collect::<Vec<_>>()))
}

pub async fn test_cloudflare(
    RequireOrg(_, _): RequireOrg<perm::OrgUpdate>,
    Json(input): Json<CloudflareInput>,
) -> Result<impl IntoResponse, AppError> {
    Ok(ok(input.check_zone().await?))
}

pub async fn create_cloudflare(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::OrgUpdate>,
    Json(input): Json<CloudflareInput>,
) -> Result<impl IntoResponse, AppError> {
    let zone = input.check_zone().await?;
    let encrypted_token = encrypt_data(input.api_token.trim(), &get_encryption_key())
        .map_err(AppError::InternalError)?;
    let pool = get_conn(&state).await;
    sqlx::query(
        "INSERT INTO cloudflare_dns_zones (organization_id, zone_id, zone_name, encrypted_api_token)
         VALUES (?, ?, ?, ?)",
    )
    .bind(org.organization_id)
    .bind(&zone.zone_id)
    .bind(&zone.zone_name)
    .bind(encrypted_token)
    .execute(&pool)
    .await
    .map_err(db_error)?;
    Ok(created(zone))
}

pub async fn remove_cloudflare(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::OrgUpdate>,
    Path((_, zone_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, AppError> {
    let pool = get_conn(&state).await;
    let result =
        sqlx::query("DELETE FROM cloudflare_dns_zones WHERE organization_id = ? AND zone_id = ?")
            .bind(org.organization_id)
            .bind(zone_id)
            .execute(&pool)
            .await
            .map_err(db_error)?;
    if result.rows_affected() == 0 {
        return Err(AppError::ProviderNotFound);
    }
    Ok(ok(true))
}

fn db_error(error: sqlx::Error) -> AppError {
    if error
        .as_database_error()
        .is_some_and(|error| error.is_unique_violation())
    {
        AppError::AlreadyExists
    } else {
        AppError::DatabaseError("Could not save or load the Cloudflare zone".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_cloudflare_zone_ids() {
        assert!(valid_zone_id("0123456789abcdef0123456789abcdef"));
        assert!(!valid_zone_id("../0123456789abcdef0123456789abc"));
        assert!(!valid_zone_id("0123456789abcdef0123456789abcdeg"));
    }

    #[test]
    fn requires_a_successful_response_for_the_requested_zone() {
        let zone_id = "0123456789abcdef0123456789abcdef";
        let response = |success| {
            serde_json::from_value::<ZoneResponse>(serde_json::json!({
                "success": success,
                "result": { "id": zone_id, "name": "example.com" },
            }))
            .unwrap()
        };
        let zone = response(true).verified_zone(zone_id).unwrap();
        assert_eq!(
            serde_json::to_value(zone).unwrap(),
            serde_json::json!({
                "zone_id": zone_id,
                "zone_name": "example.com",
            })
        );
        assert!(response(false).verified_zone(zone_id).is_err());
        assert!(
            response(true)
                .verified_zone("ffffffffffffffffffffffffffffffff")
                .is_err()
        );
    }
}
