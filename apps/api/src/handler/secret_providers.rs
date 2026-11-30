use axum::{
    Json,
    extract::{Path, State},
    response::IntoResponse,
};
use serde::{Deserialize, Serialize};

use crate::deployment::secret_providers::{ProviderConfig, infisical, valid_alias};
use crate::{
    dtos::response::{AppError, created, ok},
    git::repositories::db::get_conn,
    security::authz::extract::{RequireOrg, perm},
    state::state::SharedState,
    utils::security::{encrypt_data, get_encryption_key},
};

#[derive(Deserialize)]
pub struct InfisicalInput {
    base_url: String,
    client_id: String,
    client_secret: String,
    project_id: String,
    environment_slug: String,
    base_path: Option<String>,
    test_selector: String,
}

impl InfisicalInput {
    async fn tested_config(self) -> Result<ProviderConfig, AppError> {
        let config = ProviderConfig::Infisical(infisical::Config {
            base_url: self.base_url,
            client_id: self.client_id,
            encrypted_client_secret: encrypt_data(&self.client_secret, &get_encryption_key())
                .map_err(AppError::InternalError)?,
            project_id: self.project_id,
            environment_slug: self.environment_slug,
            base_path: self.base_path,
        });
        let map_error = |error| {
            AppError::ValidationError(format!("Infisical connection test failed: {error:?}"))
        };
        let session = config.connect().await.map_err(map_error)?;
        session.read(&self.test_selector).await.map_err(map_error)?;
        Ok(config)
    }
}

#[derive(Deserialize)]
pub struct CreateProvider {
    alias: String,
    #[serde(flatten)]
    infisical: InfisicalInput,
    grants: Vec<Grant>,
}

#[derive(Deserialize)]
struct Grant {
    project_id: String,
    environment_id: Option<String>,
}

#[derive(Serialize)]
struct Summary {
    id: String,
    alias: String,
    kind: String,
}

pub async fn list(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::OrgRead>,
) -> Result<impl IntoResponse, AppError> {
    let pool = get_conn(&state).await;
    let providers = sqlx::query_as::<_, (String, String, String)>(
        "SELECT id, alias, json_extract(config, '$.kind') AS kind FROM secret_providers WHERE organization_id = ? ORDER BY alias",
    )
    .bind(org.organization_id)
    .fetch_all(&pool)
    .await
    .map_err(db_error)?;
    Ok(ok(providers
        .into_iter()
        .map(|(id, alias, kind)| Summary { id, alias, kind })
        .collect::<Vec<_>>()))
}

pub async fn test(
    RequireOrg(_, _): RequireOrg<perm::OrgUpdate>,
    Json(input): Json<InfisicalInput>,
) -> Result<impl IntoResponse, AppError> {
    input.tested_config().await?;
    Ok(ok(true))
}

pub async fn create(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::OrgUpdate>,
    Json(input): Json<CreateProvider>,
) -> Result<impl IntoResponse, AppError> {
    if !valid_alias(&input.alias) || input.grants.is_empty() {
        return Err(AppError::ValidationError(
            "A valid provider alias and at least one project grant are required".into(),
        ));
    }
    let config = input.infisical.tested_config().await?;
    let encoded = serde_json::to_string(&config)
        .map_err(|_| AppError::InternalError("Could not encode provider configuration".into()))?;
    let pool = get_conn(&state).await;
    let mut tx = pool.begin().await.map_err(db_error)?;
    let id = uuid::Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO secret_providers (id, organization_id, alias, config) VALUES (?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&org.organization_id)
    .bind(&input.alias)
    .bind(encoded)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    for grant in input.grants {
        let result = sqlx::query(
            "INSERT INTO secret_provider_grants (provider_id, project_id, environment_id)
             SELECT ?, p.id, ? FROM projects p WHERE p.id = ? AND p.organization_id = ?
             AND (? IS NULL OR EXISTS (SELECT 1 FROM environments e WHERE e.id = ? AND e.project_id = p.id))",
        )
        .bind(&id)
        .bind(&grant.environment_id)
        .bind(&grant.project_id)
        .bind(&org.organization_id)
        .bind(&grant.environment_id)
        .bind(&grant.environment_id)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        if result.rows_affected() == 0 {
            return Err(AppError::ValidationError(
                "Provider grant is outside the organization or project".into(),
            ));
        }
    }
    tx.commit().await.map_err(db_error)?;
    Ok(created(Summary {
        id,
        alias: input.alias,
        kind: "infisical".into(),
    }))
}

pub async fn remove(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::OrgUpdate>,
    Path((_organization_id, provider_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, AppError> {
    let pool = get_conn(&state).await;
    let result = sqlx::query("DELETE FROM secret_providers WHERE organization_id = ? AND id = ?")
        .bind(org.organization_id)
        .bind(provider_id)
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
        AppError::DatabaseError("Could not save or load secret provider configuration".into())
    }
}
