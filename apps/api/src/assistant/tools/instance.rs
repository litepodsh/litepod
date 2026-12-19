//! `get instance_update` and `exec update_instance`: the Litepod install itself.
//!
//! Instance-wide, not organization-scoped, so both are for sysadmins only, the
//! same rule as `/api/v1/system/update/*`. The check is the updater's own
//! `detect_once`; the install goes through `handler::system::start_update`, so
//! the System info button and an agent share validation, the backup before
//! update and the security event.

use serde_json::{Value, json};

use crate::{
    handler::system::{StartUpdateError, UpdateApplyRequest, start_update},
    security::middleware::auth::AuthUser,
    state::state::{PANEL_ONLY, SharedState},
    updater,
};

use super::ToolOutcome;

const SYSADMIN_ONLY: &str =
    "Only a sysadmin of this Litepod instance can check or install its updates.";

/// Checks the release manifest now and says what it found.
pub(super) async fn status(state: &SharedState, actor: &AuthUser) -> ToolOutcome {
    if !actor.is_sysadmin {
        return ToolOutcome::failure(SYSADMIN_ONLY);
    }
    let enabled = state.update_interval_secs > 0;
    if enabled {
        updater::detect_once(state).await;
    }
    let snapshot = state.update_state.read().await.clone();
    let backup_before_update = crate::backup::config::backup_before_update(state)
        .await
        .unwrap_or(false);
    let can_install = enabled
        && snapshot.update_available
        && snapshot.last_check_succeeded
        && snapshot.core_services.supported;

    let next = if !enabled {
        "The updater is turned off on this instance (LITEPOD_UPDATE_INTERVAL=0): it cannot be updated from here."
            .to_owned()
    } else if PANEL_ONLY && snapshot.update_available {
        "This install has no containers: update it by re-running the Litepod installer on its host."
            .to_owned()
    } else if can_install {
        format!(
            "Tell the user {} -> {} is available and, if they want it, call `exec` `update_instance` with `version: {}`. \
            The panel restarts during the install, so this connection drops for a moment.",
            snapshot.current_version, snapshot.latest_version, snapshot.latest_version
        )
    } else if !snapshot.last_check_succeeded {
        "The check failed: see `note`.".to_owned()
    } else {
        "Up to date.".to_owned()
    };

    let service = |service: &updater::CoreServiceUpdateState| {
        json!({
            "current": service.current_tag,
            "target": service.target_tag,
            "update_available": service.update_available,
        })
    };
    ToolOutcome::data(json!({
        "channel": snapshot.channel.as_str(),
        "current_version": snapshot.current_version,
        "latest_version": snapshot.latest_version,
        "update_available": snapshot.update_available,
        "can_install": can_install,
        "checked_at": snapshot.last_check_at,
        "check_succeeded": snapshot.last_check_succeeded,
        "note": snapshot.last_check_note,
        "core_services": {
            "caddy": service(&snapshot.core_services.caddy),
            "dragonfly": service(&snapshot.core_services.dragonfly),
        },
        "backup_before_update": backup_before_update,
        "next": next,
    }))
}

/// Starts installing `version`, which has to be the `latest_version` the last
/// check found: an agent cannot install something the user was not told about.
pub async fn update(
    state: &SharedState,
    actor: &AuthUser,
    version: Option<&str>,
) -> Result<Value, String> {
    if !actor.is_sysadmin {
        return Err(SYSADMIN_ONLY.into());
    }
    let Some(version) = version.map(str::trim).filter(|version| !version.is_empty()) else {
        return Err(
            "`version` is required: the `latest_version` from `get instance_update`".into(),
        );
    };
    let snapshot = state.update_state.read().await.clone();
    let request = UpdateApplyRequest {
        target_version: version.to_owned(),
        channel: snapshot.channel,
        core_services: updater::check::CoreServiceTargets {
            caddy: snapshot.core_services.caddy.target_tag.clone(),
            dragonfly: snapshot.core_services.dragonfly.target_tag.clone(),
        },
    };
    match start_update(state, actor, request).await {
        Ok(started) => Ok(json!({
            "done": true,
            "action": "update_instance",
            "from": snapshot.current_version,
            "to": version,
            "channel": snapshot.channel.as_str(),
            "backup_started": started.backup_started,
            "note": started.note,
            "next": "It installs in the background and the panel restarts, so this connection may drop for a moment. \
                Read `get instance_update` after a minute: `current_version` shows the new version once it is done.",
        })),
        Err(StartUpdateError::Conflict(_)) if snapshot.update_available => Err(format!(
            "`{version}` is not the update this instance found ({}). Read `get instance_update` again and confirm that version with the user.",
            snapshot.latest_version
        )),
        Err(StartUpdateError::Conflict(_)) => {
            Err("No update is pending. Read `get instance_update` first: it checks for one.".into())
        }
        Err(StartUpdateError::Disabled(note) | StartUpdateError::Backup(note)) => Err(note),
    }
}
