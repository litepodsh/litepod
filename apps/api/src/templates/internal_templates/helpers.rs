use crate::dtos::response::AppError;
use crate::state::state::SharedState;

/// The resource-detail card shows this next to the image name, so it must track the
/// actual container - not `application_deployments.status`, which only moves when a
/// deploy/start/stop runs or the 45s monitor reconciler catches up. Falls back to that
/// DB status when the live Podman check itself fails (host unreachable), same as the
/// Overview tab's live-status widgets do.
pub(crate) async fn live_deployment_status(
    state: &SharedState,
    application_id: &str,
    fallback: String,
) -> String {
    match crate::deployment::compose_standalone::status(state, application_id).await {
        Ok(services) if !services.is_empty() => {
            let running = services.iter().any(|service| {
                let status = service.status.to_ascii_lowercase();
                status.starts_with("running") || status.starts_with("up")
            });
            if running {
                "running".into()
            } else {
                "stopped".into()
            }
        }
        _ => fallback,
    }
}

/// The top-level `networks:` block for a generated internal database template.
///
/// A database resource sits on one network of its own, which only explicitly
/// linked applications join. It is deliberately NOT on the host-wide
/// `litepod-network`: Compose registers the short service name (`postgres`,
/// `mariadb`, ...) as a DNS alias on every network it joins, so two resources
/// of the same kind both answered to that name there and resolution between
/// them was a coin flip.
///
/// Attaching a domain to a resource still works without this declaring
/// `litepod_proxy`: `generate_standalone_override` always declares that network
/// and joins the routed service to it.
///
/// The logical key and physical name must match what
/// [`crate::deployment::resource_networks::compose_override`] generates. Both
/// declare the same network with the same values, so Compose merges them into a
/// single attachment instead of trying to join the container twice.
pub(crate) fn resource_network_compose(application_id: &str) -> String {
    format!(
        "networks:\n  {key}:\n    external: true\n    name: {name}\n",
        key = crate::deployment::resource_networks::network_key(application_id),
        name = crate::deployment::resource_networks::network_name(application_id),
    )
}

/// The per-service `networks:` block that goes with it, indented for a service
/// under `services:`.
pub(crate) fn resource_service_networks(application_id: &str) -> String {
    format!(
        "    networks:\n      {}: {{}}\n",
        crate::deployment::resource_networks::network_key(application_id)
    )
}

pub(super) async fn save_rotated_runtime_variable(
    state: &SharedState,
    application_id: &str,
    name: &str,
    value: &str,
) -> Result<(), AppError> {
    let encrypted =
        crate::utils::security::encrypt_data(value, &crate::utils::security::get_encryption_key())
            .map_err(AppError::InternalError)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| AppError::InternalError(error.to_string()))?
        .as_millis() as i64;
    let conn = crate::git::repositories::db::get_conn(state).await;
    sqlx::query(
        "INSERT INTO application_environment_variables
            (application_id, scope, name, encrypted_value, updated_at)
         VALUES (?1, 'runtime', ?2, ?3, ?4)
         ON CONFLICT(application_id, scope, name) DO UPDATE SET
            encrypted_value = excluded.encrypted_value, updated_at = excluded.updated_at",
    )
    .bind(application_id)
    .bind(name)
    .bind(encrypted)
    .bind(now)
    .execute(&conn)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{cleanup_database, seed_application, test_state};
    use crate::utils::security::{decrypt_data, get_encryption_key};

    #[tokio::test]
    async fn rotation_replaces_the_encrypted_runtime_value() {
        let (state, path) = test_state().await;
        let (_, _, id) = seed_application(&state, "organization-a").await;
        for value in ["first", "second"] {
            save_rotated_runtime_variable(&state, &id, "PASSWORD", value)
                .await
                .unwrap();
        }
        let values: Vec<String> = sqlx::query_scalar(
            "SELECT encrypted_value FROM application_environment_variables
             WHERE application_id = ? AND scope = 'runtime' AND name = 'PASSWORD'",
        )
        .bind(id)
        .fetch_all(&state.db)
        .await
        .unwrap();
        cleanup_database(&path);
        assert_eq!(values.len(), 1);
        assert_ne!(values[0], "second");
        assert_eq!(
            decrypt_data(&values[0], &get_encryption_key()).unwrap(),
            "second"
        );
    }

    /// The template's own Compose file and the override generated at deploy time
    /// both declare this network. If the logical key or the physical name ever
    /// drifted apart, Compose would see two networks instead of one and try to
    /// attach the container twice.
    #[test]
    fn the_template_and_the_deploy_override_name_the_same_network() {
        let application_id = "mariadb1-ab12";
        let key = crate::deployment::resource_networks::network_key(application_id);
        let name = crate::deployment::resource_networks::network_name(application_id);
        assert!(resource_service_networks(application_id).contains(&format!("      {key}: {{}}")));
        assert_eq!(
            resource_network_compose(application_id),
            format!("networks:\n  {key}:\n    external: true\n    name: {name}\n")
        );
    }

    /// The whole point of the resource network: a database is not on the network
    /// every application on the host shares.
    #[test]
    fn a_resource_is_not_put_on_the_shared_network() {
        assert!(!resource_network_compose("db-ab12").contains("litepod-network"));
        assert!(!resource_service_networks("db-ab12").contains("litepod_proxy"));
    }
}
