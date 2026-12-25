use crate::{
    deployment::{self, compose::store::ComposeFileStore},
    dtos::response::AppError,
    security::middleware::auth::AuthUser,
    state::state::SharedState,
};

use super::lifecycle::*;
use super::types::*;

/// Validates the model's arguments and stores the change without applying it.
pub async fn propose_environment_variable(
    state: &SharedState,
    conversation_id: &str,
    actor: &AuthUser,
    target: &ActionTarget,
    arguments: SetEnvironmentVariable,
) -> Result<ActionDto, AppError> {
    if !deployment::is_environment_name(&arguments.name) {
        return Err(AppError::ValidationError(format!(
            "`{}` is not a valid environment variable name",
            arguments.name
        )));
    }
    if !matches!(arguments.scope.as_str(), "runtime" | "build") {
        return Err(AppError::ValidationError(
            "Environment scope must be runtime or build".into(),
        ));
    }
    if arguments.value.is_empty() {
        return Err(AppError::ValidationError(
            "An environment variable needs a value".into(),
        ));
    }
    if arguments.value.len() > MAX_VALUE_BYTES {
        return Err(AppError::ValidationError(format!(
            "Environment values are limited to {MAX_VALUE_BYTES} bytes"
        )));
    }

    // Existing names only, never values: the summary must not become a way to
    // read a secret back out through the assistant.
    let existing = deployment::environment(state, &target.application_id, &arguments.scope, false)
        .await?
        .into_iter()
        .any(|variable| variable.name == arguments.name);

    let title = if existing {
        format!("Update {} on {}", arguments.name, target.application_name)
    } else {
        format!("Add {} to {}", arguments.name, target.application_name)
    };
    let summary = if existing {
        format!(
            "Replaces the current {} value in the {} environment of {}. Nothing deploys yet.",
            arguments.name, arguments.scope, target.application_name
        )
    } else {
        format!(
            "Adds one variable to the {} environment of {}. Nothing deploys yet.",
            arguments.scope, target.application_name
        )
    };

    let encoded = serde_json::to_string(&arguments)
        .map_err(|error| AppError::InternalError(error.to_string()))?;

    let stored = store_action(
        state,
        conversation_id,
        actor,
        target,
        SET_ENVIRONMENT_VARIABLE,
        &encoded,
        title,
        summary,
    )
    .await?;

    Ok(ActionDto {
        added: Some(format!("{}={}", arguments.name, mask(&arguments.value))),
        replaces: existing.then(|| arguments.name.clone()),
        ..stored
    })
}

/// Stores a rename or a new description without applying either.
pub async fn propose_update_application(
    state: &SharedState,
    conversation_id: &str,
    actor: &AuthUser,
    target: &ActionTarget,
    arguments: UpdateApplication,
) -> Result<ActionDto, AppError> {
    let name = arguments
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty());
    let description = arguments.description.as_deref().map(str::trim);
    let icon = arguments.icon_url.is_some() || !arguments.upload_token_hash.is_empty();
    if name.is_none() && description.is_none() && !icon {
        return Err(AppError::ValidationError(
            "Nothing to change: pass a name, a description, or an icon".into(),
        ));
    }
    if name.is_some_and(|name| name.chars().count() > 64) {
        return Err(AppError::ValidationError(
            "An application name is limited to 64 characters".into(),
        ));
    }

    let title = match (name, description) {
        (Some(name), _) if icon => format!(
            "Rename {} to {name} and change its icon",
            target.application_name
        ),
        (Some(name), _) => format!("Rename {} to {name}", target.application_name),
        (None, None) => format!("Change the icon of {}", target.application_name),
        (None, Some(_)) if icon => format!(
            "Change the description and icon of {}",
            target.application_name
        ),
        (None, Some(_)) => format!("Change the description of {}", target.application_name),
    };
    let summary = arguments
        .reason
        .clone()
        .unwrap_or_else(|| match (name, description) {
            (None, None) => "Replaces the application's icon. Nothing is redeployed.".into(),
            (Some(_), Some(_)) => "Renames the application and replaces its description.".into(),
            (Some(_), None) => "Renames the application. Nothing is redeployed.".into(),
            _ => "Replaces the application's description. Nothing is redeployed.".into(),
        });

    let encoded = serde_json::to_string(&arguments)
        .map_err(|error| AppError::InternalError(error.to_string()))?;
    let stored = store_action(
        state,
        conversation_id,
        actor,
        target,
        UPDATE_APPLICATION,
        &encoded,
        title,
        summary,
    )
    .await?;

    Ok(ActionDto {
        added: name
            .map(|name| format!("name = {name}"))
            .or(icon.then(|| "icon".to_owned())),
        ..stored
    })
}

/// Stores a source change without applying it.
///
/// The current configuration is read here so the card can show the fields that
/// actually move, and so a change to an application with no source at all is
/// refused now rather than at confirm time.
pub async fn propose_source(
    state: &SharedState,
    conversation_id: &str,
    actor: &AuthUser,
    target: &ActionTarget,
    mut arguments: SetSource,
) -> Result<ActionDto, AppError> {
    let current = deployment::source::get(state, &target.application_id).await?;

    // A repository without a branch deploys from `main` unless the user picked
    // another one. Filled in here so the card states it rather than leaving it
    // to whatever the deploy step would have guessed.
    if arguments.git_url.is_some() && arguments.git_branch.is_none() && current.git_branch.is_none()
    {
        arguments.git_branch = Some(DEFAULT_BRANCH.to_owned());
    }
    if arguments.git_branch.as_deref().is_some_and(str::is_empty) {
        arguments.git_branch = Some(DEFAULT_BRANCH.to_owned());
    }
    if let Some(method) = arguments.build_method.as_deref()
        && !matches!(method, "railpack" | "docker" | "compose")
    {
        return Err(AppError::ValidationError(
            "`build_method` must be `railpack`, `docker` or `compose`".into(),
        ));
    }
    // A repository set for the first time, or a new build method, is a build
    // being configured: Railpack unless the user said otherwise, and the path
    // that method builds from has to come from the user, never a guess -
    // `.` is the repository root, which is often not where the app is.
    let configuring = (arguments.git_url.is_some() && current.git_url.is_none())
        || arguments
            .build_method
            .as_deref()
            .is_some_and(|method| method != current.build_method);
    if configuring {
        let method = arguments
            .build_method
            .get_or_insert_with(|| "railpack".to_owned())
            .clone();
        let ask = |field: &str, what: &str| {
            Err(AppError::ValidationError(format!(
                "Ask the user {what}, then send it as `{field}` (a path inside the repository; `.` is its root). \
                 Do not guess it."
            )))
        };
        match method.as_str() {
            "railpack" if arguments.railpack_project_path.is_none() => {
                return ask(
                    "railpack_project_path",
                    "which folder of the repository holds the app Railpack builds",
                );
            }
            "docker" if arguments.dockerfile_path.is_none() => {
                return ask(
                    "dockerfile_path",
                    "where the Dockerfile is, e.g. `./Dockerfile`",
                );
            }
            "compose" if arguments.compose_file_path.is_none() => {
                return ask(
                    "compose_file_path",
                    "where the compose file is, e.g. `./compose.yml`",
                );
            }
            "compose" if arguments.compose_public_service.is_none() => {
                return ask(
                    "compose_public_service",
                    "which compose service serves the web traffic",
                );
            }
            _ => {}
        }
        if arguments.container_port.is_none() && current.container_port.is_none() {
            return Err(AppError::ValidationError(
                "Ask the user which port the app listens on, then send it as `container_port`"
                    .into(),
            ));
        }
    }
    for (label, path) in [
        ("railpack_project_path", &arguments.railpack_project_path),
        ("dockerfile_path", &arguments.dockerfile_path),
        ("compose_file_path", &arguments.compose_file_path),
    ] {
        if let Some(path) = path.as_deref() {
            let path = path.trim();
            if path.is_empty()
                || path.starts_with('/')
                || path.starts_with('~')
                || path.split(['/', '\\']).any(|part| part == "..")
            {
                return Err(AppError::ValidationError(format!(
                    "`{label}` must be a path inside the repository, like `.` or `apps/web`"
                )));
            }
        }
    }
    if let Some(port) = arguments.container_port
        && !(1..=65535).contains(&port)
    {
        return Err(AppError::ValidationError(
            "`container_port` must be between 1 and 65535".into(),
        ));
    }

    // The first repository redeploys on push unless the user said otherwise.
    // Later changes keep whatever is saved.
    if arguments.auto_deploy.is_none()
        && arguments.git_url.is_some()
        && current.git_url.is_none()
        && deployment::source::can_auto_deploy(
            state,
            arguments
                .git_provider_id
                .as_deref()
                .or(current.git_provider_id.as_deref()),
        )
        .await?
    {
        arguments.auto_deploy = Some(true);
    }

    let mut changes = Vec::new();
    let mut note = |label: &str, before: Option<&str>, after: Option<&str>| {
        if let Some(after) = after
            && before != Some(after)
        {
            changes.push(format!("{label} = {after}"));
        }
    };
    note(
        "provider",
        current.git_provider_id.as_deref(),
        arguments.git_provider_id.as_deref(),
    );
    note(
        "repo",
        current.git_url.as_deref(),
        arguments.git_url.as_deref(),
    );
    note(
        "branch",
        current.git_branch.as_deref(),
        arguments.git_branch.as_deref(),
    );
    note(
        "build",
        Some(current.build_method.as_str()),
        arguments.build_method.as_deref(),
    );
    note(
        "root path",
        Some(current.railpack_project_path.as_str()),
        arguments.railpack_project_path.as_deref(),
    );
    note(
        "Dockerfile",
        current.dockerfile_path.as_deref(),
        arguments.dockerfile_path.as_deref(),
    );
    note(
        "compose file",
        current.compose_file_path.as_deref(),
        arguments.compose_file_path.as_deref(),
    );
    note(
        "public service",
        current.compose_public_service.as_deref(),
        arguments.compose_public_service.as_deref(),
    );
    note(
        "watch paths",
        current.watch_paths.as_deref(),
        arguments.watch_paths.as_deref(),
    );
    if let Some(port) = arguments.container_port
        && current.container_port != Some(port)
    {
        changes.push(format!("port = {port}"));
    }
    if let Some(auto_deploy) = arguments.auto_deploy
        && auto_deploy != current.auto_deploy
    {
        changes.push(format!("auto deploy = {auto_deploy}"));
    }

    if changes.is_empty() {
        return Err(AppError::ValidationError(
            "That is the source configuration it already has".into(),
        ));
    }

    let title = format!("Update the source of {}", target.application_name);
    let summary = arguments.reason.clone().unwrap_or_else(|| {
        format!(
            "Changes how {} is fetched and built. It takes effect on the next deployment.",
            target.application_name
        )
    });
    let encoded = serde_json::to_string(&arguments)
        .map_err(|error| AppError::InternalError(error.to_string()))?;

    let stored = store_action(
        state,
        conversation_id,
        actor,
        target,
        SET_SOURCE,
        &encoded,
        title,
        summary,
    )
    .await?;

    Ok(ActionDto {
        added: Some(changes.join(", ")),
        ..stored
    })
}

/// Stores the removal of one variable without removing it.
///
/// The variable has to exist now: proposing to delete something that is not
/// there produces a card the user cannot make sense of.
pub async fn propose_delete_environment_variable(
    state: &SharedState,
    conversation_id: &str,
    actor: &AuthUser,
    target: &ActionTarget,
    arguments: SetEnvironmentVariable,
) -> Result<ActionDto, AppError> {
    if !matches!(arguments.scope.as_str(), "runtime" | "build") {
        return Err(AppError::ValidationError(
            "Environment scope must be runtime or build".into(),
        ));
    }
    let exists = deployment::environment(state, &target.application_id, &arguments.scope, false)
        .await?
        .into_iter()
        .any(|variable| variable.name == arguments.name);
    if !exists {
        return Err(AppError::ValidationError(format!(
            "`{}` does not set `{}` in its {} environment",
            target.application_name, arguments.name, arguments.scope
        )));
    }

    let title = format!("Remove {} from {}", arguments.name, target.application_name);
    let summary = match &arguments.reason {
        Some(reason) => reason.clone(),
        None => format!(
            "Removes {} from the {} environment of {}. It stops reaching the container on the next deployment.",
            arguments.name, arguments.scope, target.application_name
        ),
    };
    let encoded = serde_json::to_string(&arguments)
        .map_err(|error| AppError::InternalError(error.to_string()))?;

    let stored = store_action(
        state,
        conversation_id,
        actor,
        target,
        DELETE_ENVIRONMENT_VARIABLE,
        &encoded,
        title,
        summary,
    )
    .await?;

    Ok(ActionDto {
        removed: Some(arguments.name.clone()),
        ..stored
    })
}

/// Stores a redeploy without running it.
///
/// There is nothing to validate beyond the application existing, which
/// resolving it already proved, so this is only the confirm gate. Queueing is
/// the whole effect, and it happens on confirm.
pub async fn propose_redeploy(
    state: &SharedState,
    conversation_id: &str,
    actor: &AuthUser,
    target: &ActionTarget,
    reason: Option<String>,
) -> Result<ActionDto, AppError> {
    let title = format!("Redeploy {}", target.application_name);
    let summary = match reason {
        Some(reason) => format!(
            "Queues a new deployment of {} from its current source and environment. {reason}",
            target.application_name
        ),
        None => format!(
            "Queues a new deployment of {} from its current source and environment.",
            target.application_name
        ),
    };
    store_action(
        state,
        conversation_id,
        actor,
        target,
        REDEPLOY_APPLICATION,
        "{}",
        title,
        summary,
    )
    .await
    .map(|action| ActionDto {
        added: None,
        ..action
    })
}

/// Stores a start or a stop without running it. Like a redeploy there is
/// nothing to validate beyond the application existing; the effect happens on
/// confirm.
pub async fn propose_lifecycle(
    state: &SharedState,
    conversation_id: &str,
    actor: &AuthUser,
    target: &ActionTarget,
    tool: &'static str,
    reason: Option<String>,
) -> Result<ActionDto, AppError> {
    let (verb, effect) = match tool {
        START_APPLICATION => ("Start", "Starts the containers of"),
        STOP_APPLICATION => ("Stop", "Stops the containers of"),
        other => {
            return Err(AppError::ValidationError(format!(
                "`{other}` is not a start or a stop"
            )));
        }
    };
    let title = format!("{verb} {}", target.application_name);
    let summary = match reason {
        Some(reason) => format!("{effect} {}. {reason}", target.application_name),
        None => format!("{effect} {}.", target.application_name),
    };
    store_action(
        state,
        conversation_id,
        actor,
        target,
        tool,
        "{}",
        title,
        summary,
    )
    .await
    .map(|action| ActionDto {
        added: None,
        ..action
    })
}

/// Stores a change to the preview deployments without applying it. The card
/// names what changes, never the password or a variable's value.
pub async fn propose_previews(
    state: &SharedState,
    conversation_id: &str,
    actor: &AuthUser,
    target: &ActionTarget,
    change: deployment::previews::PreviewChange,
    reason: Option<String>,
) -> Result<ActionDto, AppError> {
    if change == Default::default() {
        return Err(AppError::ValidationError(
            "Nothing to change: send `enabled`, `max_previews`, `auth_username`, `auth_password`, `runtime_variables` or `build_variables`".into(),
        ));
    }
    let open = deployment::previews::get(state, &target.application_id)
        .await?
        .previews
        .len();
    let request =
        deployment::previews::merged(state, &target.application_id, change.clone()).await?;

    let name = &target.application_name;
    let mut effect = if request.enabled {
        format!(
            "Each pull request into the branch of {name} gets its own temporary deployment behind basic auth, up to {} at a time.",
            request.max_previews
        )
    } else if open > 0 {
        format!("{name} stops creating previews, and its {open} open previews are removed.")
    } else {
        format!("{name} creates no previews for pull requests.")
    };
    let changed: Vec<&str> = [
        ("username", change.auth_username.is_some()),
        ("password", change.auth_password.is_some()),
        ("runtime variables", change.runtime_variables.is_some()),
        ("build variables", change.build_variables.is_some()),
    ]
    .into_iter()
    .filter_map(|(label, sent)| sent.then_some(label))
    .collect();
    if !changed.is_empty() {
        effect = format!("{effect} Replaces the preview {}.", changed.join(", "));
    }
    let summary = match reason {
        Some(reason) => format!("{effect} {reason}"),
        None => effect,
    };
    let title = match change.enabled {
        Some(true) => format!("Turn on preview deployments for {name}"),
        Some(false) => format!("Turn off preview deployments for {name}"),
        None => format!("Update the preview deployments of {name}"),
    };

    let change = serde_json::to_string(&change)
        .map_err(|error| AppError::InternalError(error.to_string()))?;
    let sealed = crate::utils::security::encrypt_data(
        &change,
        &crate::utils::security::get_encryption_key(),
    )
    .map_err(AppError::InternalError)?;
    let stored = serde_json::to_string(&SetPreviews { sealed })
        .map_err(|error| AppError::InternalError(error.to_string()))?;
    store_action(
        state,
        conversation_id,
        actor,
        target,
        SET_PREVIEWS,
        &stored,
        title,
        summary,
    )
    .await
}

/// Stores a maintenance-mode change without applying it. A page that would be
/// refused at confirm time (too large, not text) is refused now, so the card
/// never promises something that cannot happen.
pub async fn propose_maintenance(
    state: &SharedState,
    conversation_id: &str,
    actor: &AuthUser,
    target: &ActionTarget,
    arguments: SetMaintenance,
) -> Result<ActionDto, AppError> {
    if let Some(page) = arguments.page_html.as_deref() {
        deployment::maintenance::normalize_page(Some(page))?;
    }
    let name = &target.application_name;
    let (title, effect) = if arguments.enabled {
        (
            format!("Turn on maintenance for {name}"),
            format!(
                "Visitors of every domain of {name} will see a maintenance page (HTTP 503) instead of the application. The containers keep running."
            ),
        )
    } else {
        (
            format!("Turn off maintenance for {name}"),
            format!("Visitors of {name} reach the application again."),
        )
    };
    let effect = if arguments.page_html.is_some() {
        format!("{effect} The maintenance page is replaced.")
    } else {
        effect
    };
    let summary = match arguments.reason.as_deref() {
        Some(reason) => format!("{effect} {reason}"),
        None => effect,
    };
    let stored = serde_json::to_string(&arguments)
        .map_err(|error| AppError::InternalError(error.to_string()))?;
    store_action(
        state,
        conversation_id,
        actor,
        target,
        SET_MAINTENANCE,
        &stored,
        title,
        summary,
    )
    .await
    .map(|action| ActionDto {
        added: None,
        ..action
    })
}

/// Stores a rollback without running it.
///
/// The run is resolved here, not at confirm time: with no `run` it is the
/// successful deploy before the current one, and either way it must be a
/// successful run of this application. The card then names exactly what comes
/// back, even if another deploy lands before someone confirms.
pub async fn propose_rollback(
    state: &SharedState,
    conversation_id: &str,
    actor: &AuthUser,
    target: &ActionTarget,
    run: Option<String>,
    reason: Option<String>,
) -> Result<ActionDto, AppError> {
    let run_id = match run
        .map(|run| run.trim().to_owned())
        .filter(|run| !run.is_empty())
    {
        Some(run) => run,
        None => deployment::history::list(state, &target.application_id)
            .await?
            .into_iter()
            .filter(|run| run.status == "succeeded")
            .nth(1)
            .map(|run| run.id)
            .ok_or_else(|| {
                AppError::ValidationError(
                    "There is no earlier successful deploy to roll back to".into(),
                )
            })?,
    };
    let previous = deployment::history::rollback_source(state, &target.application_id, &run_id)
        .await
        .map_err(|_| {
            AppError::ValidationError(format!(
                "`{run_id}` is not a deploy of {}. Use `get deployments` for the run ids.",
                target.application_name
            ))
        })?;
    if previous.status != "succeeded" {
        return Err(AppError::ValidationError(
            "Only a successful deploy can be rolled back to".into(),
        ));
    }

    let what = match previous.commit_sha.as_deref() {
        Some(sha) => format!("run {run_id} (commit {})", &sha[..sha.len().min(8)]),
        None => format!("run {run_id}"),
    };
    let title = format!("Roll back {}", target.application_name);
    let summary = match reason {
        Some(reason) => format!(
            "Redeploys {} as it was in {what}. {reason}",
            target.application_name
        ),
        None => format!("Redeploys {} as it was in {what}.", target.application_name),
    };
    let arguments = serde_json::to_string(&Rollback { run: run_id })
        .map_err(|error| AppError::InternalError(error.to_string()))?;
    store_action(
        state,
        conversation_id,
        actor,
        target,
        ROLLBACK_APPLICATION,
        &arguments,
        title,
        summary,
    )
    .await
    .map(|action| ActionDto {
        added: None,
        ..action
    })
}

/// Stores a restart without running it. With a `container` it is that one,
/// which has to belong to the application; without, the whole application, and
/// confirming redeploys it instead when nothing is running.
pub async fn propose_restart(
    state: &SharedState,
    conversation_id: &str,
    actor: &AuthUser,
    target: &ActionTarget,
    container: Option<String>,
    reason: Option<String>,
) -> Result<ActionDto, AppError> {
    let container = container
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty());
    if let Some(name) = &container {
        let names =
            crate::handler::deployments::container_names(state, &target.application_id).await?;
        if !names.iter().any(|candidate| candidate == name) {
            return Err(AppError::ValidationError(format!(
                "`{name}` is not a container of {}. Use `get containers` for the names.",
                target.application_name
            )));
        }
    }

    let (title, effect) = match &container {
        Some(name) => (
            format!("Restart {name}"),
            format!(
                "Restarts the container {name} of {}.",
                target.application_name
            ),
        ),
        None => (
            format!("Restart {}", target.application_name),
            format!(
                "Restarts the containers of {}, or redeploys it if none is running.",
                target.application_name
            ),
        ),
    };
    let summary = match reason {
        Some(reason) => format!("{effect} {reason}"),
        None => effect,
    };
    let arguments = serde_json::to_string(&Restart { container })
        .map_err(|error| AppError::InternalError(error.to_string()))?;
    store_action(
        state,
        conversation_id,
        actor,
        target,
        RESTART_APPLICATION,
        &arguments,
        title,
        summary,
    )
    .await
    .map(|action| ActionDto {
        added: None,
        ..action
    })
}

/// Stores a replacement compose file without writing it.
///
/// The current file is read here so the card can say how the shape changes,
/// and so an application with no compose file is refused now rather than at
/// confirm time.
pub async fn propose_compose_file(
    state: &SharedState,
    conversation_id: &str,
    actor: &AuthUser,
    target: &ActionTarget,
    arguments: SetComposeFile,
) -> Result<ActionDto, AppError> {
    if arguments.compose.trim().is_empty() {
        return Err(AppError::ValidationError(
            "An empty compose file would take the application down".into(),
        ));
    }
    if arguments.compose.len() > MAX_COMPOSE_BYTES {
        return Err(AppError::ValidationError(format!(
            "Compose files are limited to {MAX_COMPOSE_BYTES} bytes"
        )));
    }

    // Only a compose deploy reads this file; anywhere else it would be stored
    // and silently ignored.
    let source = deployment::source::get(state, &target.application_id).await?;
    if source.deploy_type != "compose" {
        return Err(AppError::ValidationError(format!(
            "`{}` is a {} application, so it would never use a compose file. \
             To serve a static site under this name use `deploy_static_site`.",
            target.application_name, source.deploy_type
        )));
    }

    let store = ComposeFileStore::new(&state.data_dir, &target.application_id);
    let current = store.read_content().await.map_err(|error| {
        AppError::ValidationError(format!(
            "`{}` has no compose file to replace: {error}",
            target.application_name
        ))
    })?;
    if current.trim() == arguments.compose.trim() {
        return Err(AppError::ValidationError(
            "That is the file it already has".into(),
        ));
    }
    crate::deployment::compose::validate_tenant_compose(&arguments.compose, false)
        .map_err(AppError::ValidationError)?;

    let title = format!("Replace the compose file of {}", target.application_name);
    let summary = match &arguments.reason {
        Some(reason) => reason.clone(),
        None => format!(
            "Rewrites the compose file of {}. It takes effect on the next deployment.",
            target.application_name
        ),
    };
    let encoded = serde_json::to_string(&arguments)
        .map_err(|error| AppError::InternalError(error.to_string()))?;

    let stored = store_action(
        state,
        conversation_id,
        actor,
        target,
        SET_COMPOSE_FILE,
        &encoded,
        title,
        summary,
    )
    .await?;

    Ok(ActionDto {
        // The whole file is far too much for a card; the shape of the change is
        // what the user needs before opening it.
        added: Some(format!(
            "compose file, {} lines -> {} lines",
            current.lines().count(),
            arguments.compose.lines().count()
        )),
        ..stored
    })
}

/// Stores a new application without creating it.
///
/// The compose file is parsed here rather than at confirm time: a `port` that
/// no service publishes means the application would come up with no public
/// URL, and that is worth refusing while it is still a proposal.
/// The checks every compose file the assistant creates an application from
/// goes through, and the service `port` routes to when one is given.
fn checked_compose(compose: &str, port: Option<i64>) -> Result<Option<String>, AppError> {
    if compose.trim().is_empty() {
        return Err(AppError::ValidationError(
            "An empty compose file creates nothing".into(),
        ));
    }
    if compose.len() > MAX_COMPOSE_BYTES {
        return Err(AppError::ValidationError(format!(
            "Compose files are limited to {MAX_COMPOSE_BYTES} bytes"
        )));
    }
    let document: serde_yaml::Value = serde_yaml::from_str(compose).map_err(|error| {
        AppError::ValidationError(format!("The compose file is not valid YAML: {error}"))
    })?;
    if !document
        .get("services")
        .is_some_and(serde_yaml::Value::is_mapping)
    {
        return Err(AppError::ValidationError(
            "A compose file needs a `services:` mapping".into(),
        ));
    }
    // The assistant acts at Editor level and can never author `privileged`.
    crate::deployment::compose::validate_tenant_compose(compose, false)
        .map_err(AppError::ValidationError)?;
    let Some(port) = port else {
        return Ok(None);
    };
    let port = u16::try_from(port)
        .ok()
        .filter(|port| *port > 0)
        .ok_or_else(|| AppError::ValidationError("Port must be between 1 and 65535".into()))?;
    crate::deployment::compose_standalone::service_for_port(compose, port)
        .map(Some)
        .ok_or_else(|| {
            AppError::ValidationError(format!(
                "No compose service publishes port {port}, so nothing could be routed to it; add it under `expose:`"
            ))
        })
}

pub async fn propose_create_application(
    state: &SharedState,
    conversation_id: &str,
    actor: &AuthUser,
    target: &ActionTarget,
    arguments: CreateApplication,
) -> Result<ActionDto, AppError> {
    let name = arguments.name.trim().to_owned();
    if name.is_empty() {
        return Err(AppError::ValidationError(
            "An application needs a name".into(),
        ));
    }
    if name.chars().count() > 64 {
        return Err(AppError::ValidationError(
            "An application name is limited to 64 characters".into(),
        ));
    }

    let detail = crate::cqrs::queries::project::get_project(
        state,
        &target.organization_id,
        &target.project_id,
    )
    .await?;
    let environment = detail
        .environments
        .iter()
        .find(|environment| environment.id == target.environment_id)
        .ok_or(AppError::EnvironmentNotFound)?;
    if environment
        .applications
        .iter()
        .any(|application| application.name.eq_ignore_ascii_case(&name))
    {
        return Err(AppError::ValidationError(format!(
            "`{}` already has an application called `{name}`",
            environment.name
        )));
    }

    let service = match &arguments.compose {
        None => None,
        Some(compose) => checked_compose(compose, arguments.port)?,
    };

    let title = format!(
        "Create {name} in {}/{}",
        detail.project.name, environment.name
    );
    let summary = arguments.reason.clone().unwrap_or_else(|| match &service {
        Some(service) => format!(
            "Creates a compose application in {}/{}, routed to the `{service}` service. Nothing is deployed yet.",
            detail.project.name, environment.name
        ),
        None if arguments.compose.is_some() => format!(
            "Creates a compose application in {}/{}. Nothing is deployed yet.",
            detail.project.name, environment.name
        ),
        None => format!(
            "Creates an empty application in {}/{}. Its source still has to be configured.",
            detail.project.name, environment.name
        ),
    });

    let encoded = serde_json::to_string(&CreateApplication {
        name: name.clone(),
        ..arguments.clone()
    })
    .map_err(|error| AppError::InternalError(error.to_string()))?;
    let stored = store_action(
        state,
        conversation_id,
        actor,
        target,
        CREATE_APPLICATION,
        &encoded,
        title,
        summary,
    )
    .await?;

    Ok(ActionDto {
        added: Some(match (&arguments.compose, &service) {
            (Some(compose), Some(service)) => format!(
                "{name}, compose ({} lines), routed to {service}",
                compose.lines().count()
            ),
            (Some(compose), None) => {
                format!("{name}, compose ({} lines)", compose.lines().count())
            }
            _ => name.clone(),
        }),
        ..stored
    })
}

/// Stores a new project without creating it.
///
/// Only the name is required: a project is created with a `prod` environment
/// and nothing else, so there is no source or deployment to get wrong here.
pub async fn propose_create_project(
    state: &SharedState,
    conversation_id: &str,
    actor: &AuthUser,
    target: &ActionTarget,
    arguments: ProjectFields,
) -> Result<ActionDto, AppError> {
    let name = project_name(arguments.name.as_deref())?;

    // A second project with the same name is legal but almost never meant, so
    // the card says it rather than letting the user find out afterwards.
    let taken = crate::cqrs::queries::project::list_projects(state, &target.organization_id)
        .await?
        .into_iter()
        .any(|project| project.name.eq_ignore_ascii_case(&name));

    let title = format!("Create the project {name}");
    let summary = arguments.reason.clone().unwrap_or_else(|| {
        if taken {
            format!("Creates a second project called {name}, with a `prod` environment. Nothing is deployed.")
        } else {
            format!("Creates the project {name} with a `prod` environment. Nothing is deployed.")
        }
    });

    let encoded = serde_json::to_string(&ProjectFields {
        name: Some(name.clone()),
        ..arguments
    })
    .map_err(|error| AppError::InternalError(error.to_string()))?;
    let stored = store_action(
        state,
        conversation_id,
        actor,
        target,
        CREATE_PROJECT,
        &encoded,
        title,
        summary,
    )
    .await?;

    Ok(ActionDto {
        added: Some(format!("project {name}")),
        ..stored
    })
}

/// Stores a rename or a new description of an existing project.
pub async fn propose_update_project(
    state: &SharedState,
    conversation_id: &str,
    actor: &AuthUser,
    target: &ActionTarget,
    arguments: ProjectFields,
) -> Result<ActionDto, AppError> {
    let name = match arguments.name.as_deref() {
        Some(name) => Some(project_name(Some(name))?),
        None => None,
    };
    let description = arguments.description.as_deref().map(str::trim);
    let icon = arguments.icon_url.is_some() || !arguments.upload_token_hash.is_empty();
    if name.is_none() && description.is_none() && !icon {
        return Err(AppError::ValidationError(
            "Nothing to change: pass a name, a description, or an icon".into(),
        ));
    }

    let title = match (&name, description) {
        (Some(name), _) if icon => format!(
            "Rename {} to {name} and change its icon",
            target.project_name
        ),
        (Some(name), _) => format!("Rename {} to {name}", target.project_name),
        (None, None) => format!("Change the icon of {}", target.project_name),
        (None, Some(_)) if icon => {
            format!("Change the description and icon of {}", target.project_name)
        }
        (None, Some(_)) => format!("Change the description of {}", target.project_name),
    };
    let summary = arguments
        .reason
        .clone()
        .unwrap_or_else(|| match (&name, description) {
            (None, None) => "Replaces the project's icon. Nothing is redeployed.".into(),
            (Some(_), Some(_)) => "Renames the project and replaces its description.".into(),
            (Some(_), None) => "Renames the project. Nothing is redeployed.".into(),
            _ => "Replaces the project's description. Nothing is redeployed.".into(),
        });

    let encoded = serde_json::to_string(&ProjectFields {
        name: name.clone(),
        ..arguments
    })
    .map_err(|error| AppError::InternalError(error.to_string()))?;
    let stored = store_action(
        state,
        conversation_id,
        actor,
        target,
        UPDATE_PROJECT,
        &encoded,
        title,
        summary,
    )
    .await?;

    Ok(ActionDto {
        added: name
            .map(|name| format!("name = {name}"))
            .or(icon.then(|| "icon".to_owned())),
        ..stored
    })
}

/// Stores the removal of a project without removing it.
///
/// What the project holds is counted now, so the card says how much goes with
/// it. This is the one action whose confirm is not recoverable.
pub async fn propose_delete_project(
    state: &SharedState,
    conversation_id: &str,
    actor: &AuthUser,
    target: &ActionTarget,
    arguments: ProjectFields,
) -> Result<ActionDto, AppError> {
    let detail = crate::cqrs::queries::project::get_project(
        state,
        &target.organization_id,
        &target.project_id,
    )
    .await?;
    let applications: usize = detail
        .environments
        .iter()
        .map(|environment| environment.applications.len())
        .sum();

    let title = format!("Delete the project {}", target.project_name);
    let summary = format!(
        "Deletes {} with its {} environment(s) and {} application(s), including their containers, \
domains and deployment history. This cannot be undone.{}",
        target.project_name,
        detail.environments.len(),
        applications,
        match &arguments.reason {
            Some(reason) => format!(" {reason}"),
            None => String::new(),
        }
    );

    let encoded = serde_json::to_string(&arguments)
        .map_err(|error| AppError::InternalError(error.to_string()))?;
    let stored = store_action(
        state,
        conversation_id,
        actor,
        target,
        DELETE_PROJECT,
        &encoded,
        title,
        summary,
    )
    .await?;

    Ok(ActionDto {
        removed: Some(format!(
            "{} ({applications} application(s))",
            target.project_name
        )),
        ..stored
    })
}

/// Stores the removal of one application without removing it.
///
/// Like a project delete, the confirm is not recoverable. Over MCP it is never
/// confirmed by the agent's call: a person confirms it in Litepod.
pub async fn propose_delete_application(
    state: &SharedState,
    conversation_id: &str,
    actor: &AuthUser,
    target: &ActionTarget,
    reason: Option<String>,
) -> Result<ActionDto, AppError> {
    let title = format!("Delete the application {}", target.application_name);
    let summary = format!(
        "Deletes {} from {}, including its containers, domains, variables and deployment history. \
This cannot be undone.{}",
        target.application_name,
        target.project_name,
        reason
            .map(|reason| format!(" {reason}"))
            .unwrap_or_default()
    );
    let stored = store_action(
        state,
        conversation_id,
        actor,
        target,
        DELETE_APPLICATION,
        "{}",
        title,
        summary,
    )
    .await?;
    Ok(ActionDto {
        removed: Some(target.application_name.clone()),
        ..stored
    })
}

/// A project name, trimmed and bounded. Same ceiling as an application name.
pub(super) fn project_name(name: Option<&str>) -> Result<String, AppError> {
    let name = name.map(str::trim).unwrap_or_default();
    if name.is_empty() {
        return Err(AppError::ValidationError("A project needs a name".into()));
    }
    if name.chars().count() > 64 {
        return Err(AppError::ValidationError(
            "A project name is limited to 64 characters".into(),
        ));
    }
    Ok(name.to_owned())
}

/// The domain the model named, by id or by host. Resolved at propose time so
/// the confirm replays an id rather than a name that may have moved.
pub(super) async fn find_domain(
    state: &SharedState,
    target: &ActionTarget,
    wanted: Option<&str>,
) -> Result<crate::dtos::deployment::DomainDto, AppError> {
    let wanted = wanted.map(str::trim).unwrap_or_default();
    if wanted.is_empty() {
        return Err(AppError::ValidationError(
            "Which domain? Pass the host or its id".into(),
        ));
    }
    let domains = deployment::domains::list(state, &target.application_id).await?;
    domains
        .into_iter()
        .find(|domain| domain.id == wanted || domain.host.eq_ignore_ascii_case(wanted))
        .ok_or_else(|| {
            AppError::ValidationError(format!(
                "`{}` has no domain called `{wanted}`",
                target.application_name
            ))
        })
}

/// Stores a new domain without routing anything to it.
pub async fn propose_add_domain(
    state: &SharedState,
    conversation_id: &str,
    actor: &AuthUser,
    target: &ActionTarget,
    arguments: DomainFields,
) -> Result<ActionDto, AppError> {
    let host = arguments
        .host
        .as_deref()
        .map(|host| host.trim().to_ascii_lowercase())
        .unwrap_or_default();
    if host.is_empty() {
        return Err(AppError::ValidationError("A domain needs a host".into()));
    }
    let Some(port) = arguments.port else {
        return Err(AppError::ValidationError(
            "A domain needs a port: the container port it fronts".into(),
        ));
    };
    let https = arguments
        .https
        .unwrap_or(!deployment::domains::is_local(&host));
    // The same validation the dialog runs, so a bad host or a reserved port is
    // refused while it is still a proposal.
    deployment::domains::validate(state, &host, port, https)?;

    let existing = deployment::domains::list(state, &target.application_id).await?;
    if existing
        .iter()
        .any(|domain| domain.host.eq_ignore_ascii_case(&host) && domain.port == port)
    {
        return Err(AppError::ValidationError(format!(
            "`{}` already serves {host} on port {port}",
            target.application_name
        )));
    }
    // The first domain is primary whether or not anyone asks, which is what
    // `domains::create` does; saying so keeps the card honest.
    let is_primary = arguments.is_primary.unwrap_or(false) || existing.is_empty();

    let title = format!("Add {host} to {}", target.application_name);
    let summary = arguments.reason.clone().unwrap_or_else(|| {
        format!(
            "Routes {host} to port {port} of {}. It takes effect as soon as it is confirmed.",
            target.application_name
        )
    });

    let encoded = serde_json::to_string(&DomainFields {
        host: Some(host.clone()),
        port: Some(port),
        https: Some(https),
        is_primary: Some(is_primary),
        ..arguments
    })
    .map_err(|error| AppError::InternalError(error.to_string()))?;
    let stored = store_action(
        state,
        conversation_id,
        actor,
        target,
        ADD_DOMAIN,
        &encoded,
        title,
        summary,
    )
    .await?;

    Ok(ActionDto {
        added: Some(format!(
            "{}://{host} -> port {port}{}",
            if https { "https" } else { "http" },
            if is_primary { ", primary" } else { "" }
        )),
        ..stored
    })
}

/// Stores a change to an existing domain. Only the fields present move; the
/// rest are read back at confirm time from the row as it is then.
pub async fn propose_update_domain(
    state: &SharedState,
    conversation_id: &str,
    actor: &AuthUser,
    target: &ActionTarget,
    mut arguments: DomainFields,
) -> Result<ActionDto, AppError> {
    let current = find_domain(state, target, arguments.domain_id.as_deref()).await?;
    arguments.domain_id = Some(current.id.clone());

    let host = arguments
        .host
        .as_deref()
        .map(|host| host.trim().to_ascii_lowercase());
    let port = arguments.port.unwrap_or(current.port);
    let https = arguments.https.unwrap_or(current.https);
    deployment::domains::validate(state, host.as_deref().unwrap_or(&current.host), port, https)?;

    let mut changes = Vec::new();
    if let Some(host) = &host
        && *host != current.host
    {
        changes.push(format!("host = {host}"));
    }
    if port != current.port {
        changes.push(format!("port = {port}"));
    }
    if https != current.https {
        changes.push(format!("https = {https}"));
    }
    if arguments.is_primary == Some(true) && !current.is_primary {
        changes.push("primary".into());
    }
    if changes.is_empty() {
        return Err(AppError::ValidationError(
            "That is the domain it already has".into(),
        ));
    }

    let title = format!("Update {} on {}", current.host, target.application_name);
    let summary = arguments.reason.clone().unwrap_or_else(|| {
        format!(
            "Changes how {} is served for {}. It takes effect as soon as it is confirmed.",
            current.host, target.application_name
        )
    });

    let encoded = serde_json::to_string(&DomainFields {
        host,
        port: Some(port),
        https: Some(https),
        ..arguments
    })
    .map_err(|error| AppError::InternalError(error.to_string()))?;
    let stored = store_action(
        state,
        conversation_id,
        actor,
        target,
        UPDATE_DOMAIN,
        &encoded,
        title,
        summary,
    )
    .await?;

    Ok(ActionDto {
        added: Some(changes.join(", ")),
        ..stored
    })
}

/// Stores the removal of a domain without removing its route.
pub async fn propose_delete_domain(
    state: &SharedState,
    conversation_id: &str,
    actor: &AuthUser,
    target: &ActionTarget,
    mut arguments: DomainFields,
) -> Result<ActionDto, AppError> {
    let current = find_domain(state, target, arguments.domain_id.as_deref()).await?;
    arguments.domain_id = Some(current.id.clone());

    let title = format!("Remove {} from {}", current.host, target.application_name);
    let summary = arguments.reason.clone().unwrap_or_else(|| {
        format!(
            "Stops serving {} for {}. Anything pointing at it stops resolving to this application.{}",
            current.host,
            target.application_name,
            if current.is_primary {
                " It is the primary domain, so another one takes over."
            } else {
                ""
            }
        )
    });

    let encoded = serde_json::to_string(&arguments)
        .map_err(|error| AppError::InternalError(error.to_string()))?;
    let stored = store_action(
        state,
        conversation_id,
        actor,
        target,
        DELETE_DOMAIN,
        &encoded,
        title,
        summary,
    )
    .await?;

    Ok(ActionDto {
        removed: Some(current.url.clone()),
        ..stored
    })
}

/// The port the static runtime (Caddy serving the upload) listens on.
pub(super) const STATIC_PORT: i64 = 80;

/// Stores a whole static site as one card: project (existing or new),
/// application, upload, deploy and optional domain.
///
/// Returns the upload token alongside the card. It is shown once, to the
/// proposer, and only its hash is stored.
pub async fn propose_static_site(
    state: &SharedState,
    conversation_id: &str,
    actor: &AuthUser,
    target: &ActionTarget,
    arguments: StaticSite,
) -> Result<(ActionDto, String), AppError> {
    let name = arguments.name.trim().to_owned();
    if name.is_empty() {
        return Err(AppError::ValidationError("The site needs a `name`".into()));
    }
    if name.chars().count() > 64 {
        return Err(AppError::ValidationError(
            "An application name is limited to 64 characters".into(),
        ));
    }
    let project_name = project_name(Some(&arguments.project_name))?;
    let host = arguments
        .host
        .as_deref()
        .map(|host| host.trim().to_ascii_lowercase())
        .filter(|host| !host.is_empty());
    let https = host.as_deref().map(|host| {
        arguments
            .https
            .unwrap_or(!deployment::domains::is_local(host))
    });
    if let (Some(host), Some(https)) = (&host, https) {
        deployment::domains::validate(state, host, STATIC_PORT, https)?;
    }
    let existing = existing_static_target(state, target, &name).await?;

    let token = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let new_project = target.project_id.is_empty();
    let title = format!("Deploy the static site {name} in {project_name}");
    let summary = arguments.reason.clone().unwrap_or_else(|| {
        let mut steps = Vec::new();
        if new_project {
            steps.push(format!("creates the project {project_name}"));
        }
        match &existing {
            Some((_, true)) => steps.push(format!("replaces the site of {name}")),
            Some((_, false)) => steps.push(format!(
                "turns the empty application {name} into a static site"
            )),
            None => steps.push(format!("creates the static application {name}")),
        }
        steps.push("deploys the uploaded site".into());
        if let Some(host) = &host {
            let scheme = if https == Some(true) { "https" } else { "http" };
            steps.push(format!("serves it on {scheme}://{host}"));
        }
        let mut text = steps.join(", ");
        text[..1].make_ascii_uppercase();
        format!("{text}.")
    });

    let encoded = serde_json::to_string(&StaticSite {
        project_name: project_name.clone(),
        name: name.clone(),
        host: host.clone(),
        https,
        upload_token_hash: super::upload::hash_token(&token),
        application_id: existing.map(|(id, _)| id),
        ..arguments
    })
    .map_err(|error| AppError::InternalError(error.to_string()))?;
    let stored = store_action(
        state,
        conversation_id,
        actor,
        target,
        DEPLOY_STATIC_SITE,
        &encoded,
        title,
        summary,
    )
    .await?;

    Ok((
        ActionDto {
            added: Some(match &host {
                Some(host) => format!("{project_name}/{name} on {host}"),
                None => format!("{project_name}/{name}"),
            }),
            ..stored
        },
        token,
    ))
}

/// The application called `name` in the target environment, when a static
/// site may go into it: an existing static site (its site is replaced), or one
/// that was never deployed and has no repository or image (it becomes static).
/// The flag says which. Anything else under that name is refused, since
/// overwriting it would lose a working configuration.
pub(super) async fn existing_static_target(
    state: &SharedState,
    target: &ActionTarget,
    name: &str,
) -> Result<Option<(String, bool)>, AppError> {
    if target.project_id.is_empty() {
        return Ok(None);
    }
    let detail = crate::cqrs::queries::project::get_project(
        state,
        &target.organization_id,
        &target.project_id,
    )
    .await?;
    let environment = detail
        .environments
        .iter()
        .find(|environment| environment.id == target.environment_id)
        .ok_or(AppError::EnvironmentNotFound)?;
    let Some(application) = environment
        .applications
        .iter()
        .find(|application| application.name.eq_ignore_ascii_case(name))
    else {
        return Ok(None);
    };

    let source = deployment::source::get(state, &application.id).await?;
    if source.deploy_type == "static" {
        return Ok(Some((application.id.clone(), true)));
    }
    let empty = source.git_url.is_none()
        && source.image_url.is_none()
        && deployment::history::list(state, &application.id)
            .await?
            .is_empty();
    if empty {
        return Ok(Some((application.id.clone(), false)));
    }
    Err(AppError::ValidationError(format!(
        "`{}` already has an application called `{name}`, set up as a {} deploy. \
         Pick another name, or remove it in Litepod first.",
        environment.name, source.deploy_type
    )))
}

/// Stores a whole application from a template as one card: project (existing
/// or new), the template, the user's variable values, an optional domain, and
/// a deploy.
///
/// Returns the catalog variables that are still empty after the values the
/// user gave, so the agent can say what was left unset.
pub async fn propose_from_template(
    state: &SharedState,
    conversation_id: &str,
    actor: &AuthUser,
    target: &ActionTarget,
    arguments: FromTemplate,
) -> Result<(ActionDto, Vec<String>), AppError> {
    let template = arguments.template.trim().to_ascii_lowercase();
    let project_name = project_name(Some(&arguments.project_name))?;
    let name = arguments
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned);
    if name.as_ref().is_some_and(|name| name.chars().count() > 64) {
        return Err(AppError::ValidationError(
            "An application name is limited to 64 characters".into(),
        ));
    }
    for (variable, value) in &arguments.values {
        if !deployment::is_environment_name(variable) {
            return Err(AppError::ValidationError(format!(
                "`{variable}` is not a valid environment variable name"
            )));
        }
        if value.len() > MAX_VALUE_BYTES {
            return Err(AppError::ValidationError(format!(
                "Environment values are limited to {MAX_VALUE_BYTES} bytes"
            )));
        }
    }
    let host = arguments
        .host
        .as_deref()
        .map(|host| host.trim().to_ascii_lowercase())
        .filter(|host| !host.is_empty());

    let internal = INTERNAL_TEMPLATES.contains(&template.as_str());
    let (label, port, unset) = if internal {
        if !arguments.values.is_empty() || host.is_some() {
            return Err(AppError::ValidationError(format!(
                "`{template}` generates its own credentials and is reached over the private network: pass no `values` and no `host`"
            )));
        }
        (template.clone(), None, Vec::new())
    } else {
        let decoded = crate::templates::catalog_templates::decode(
            crate::templates::catalog_templates::CatalogClient::new()?
                .get(&template)
                .await?,
        )?;
        let known: Vec<(String, String)> =
            deployment::parse_environment_content(&decoded.environment)?;
        if let Some(stray) = arguments
            .values
            .keys()
            .find(|variable| !known.iter().any(|(name, _)| name == *variable))
        {
            return Err(AppError::ValidationError(format!(
                "`{template}` has no variable `{stray}`; read `get template` for the ones it takes"
            )));
        }
        let unset = known
            .iter()
            .filter(|(name, value)| value.trim().is_empty() && !arguments.values.contains_key(name))
            .map(|(name, _)| name.clone())
            .collect();
        let port = decoded
            .template
            .ports
            .iter()
            .find(|port| port.primary)
            .or(decoded.template.ports.first())
            .map(|port| i64::from(port.container));
        if host.is_some() && port.is_none() {
            return Err(AppError::ValidationError(format!(
                "`{template}` publishes no port, so a domain has nothing to route to"
            )));
        }
        (decoded.template.name.clone(), port, unset)
    };
    let https = host.as_deref().map(|host| {
        arguments
            .https
            .unwrap_or(!deployment::domains::is_local(host))
    });
    if let (Some(host), Some(port), Some(https)) = (&host, port, https) {
        deployment::domains::validate(state, host, port, https)?;
    }

    let shown = name.clone().unwrap_or_else(|| template.clone());
    let title = format!("Deploy {label} as {shown} in {project_name}");
    let summary = arguments.reason.clone().unwrap_or_else(|| {
        let mut steps = Vec::new();
        if target.project_id.is_empty() {
            steps.push(format!("creates the project {project_name}"));
        }
        steps.push(format!("creates {shown} from the {label} template"));
        if !arguments.values.is_empty() {
            steps.push(format!("sets {} variables", arguments.values.len()));
        }
        if let Some(host) = &host {
            let scheme = if https == Some(true) { "https" } else { "http" };
            steps.push(format!("serves it on {scheme}://{host}"));
        }
        steps.push("deploys it".into());
        let mut text = steps.join(", ");
        text[..1].make_ascii_uppercase();
        format!("{text}.")
    });

    let encoded = serde_json::to_string(&FromTemplate {
        project_name: project_name.clone(),
        template,
        name,
        host: host.clone(),
        https,
        port,
        ..arguments.clone()
    })
    .map_err(|error| AppError::InternalError(error.to_string()))?;
    let stored = store_action(
        state,
        conversation_id,
        actor,
        target,
        CREATE_FROM_TEMPLATE,
        &encoded,
        title,
        summary,
    )
    .await?;

    // Names only: a value the user typed may be a secret.
    let names: Vec<&str> = arguments.values.keys().map(String::as_str).collect();
    Ok((
        ActionDto {
            added: Some(if names.is_empty() {
                format!("{project_name}/{shown}")
            } else {
                format!("{project_name}/{shown}, sets {}", names.join(", "))
            }),
            ..stored
        },
        unset,
    ))
}

/// Validates a compose application written like a catalog template and stores
/// it as one card. The `.env` is checked as the editor would check it, with the
/// port given standing in for the template's primary port, so `{{url}}` works.
pub async fn propose_deploy_compose(
    state: &SharedState,
    conversation_id: &str,
    actor: &AuthUser,
    target: &ActionTarget,
    arguments: ComposeApp,
) -> Result<ActionDto, AppError> {
    let project_name = project_name(Some(&arguments.project_name))?;
    let name = arguments.name.trim().to_owned();
    if name.is_empty() {
        return Err(AppError::ValidationError(
            "An application needs a name".into(),
        ));
    }
    if name.chars().count() > 64 {
        return Err(AppError::ValidationError(
            "An application name is limited to 64 characters".into(),
        ));
    }
    if !target.project_id.is_empty() {
        let detail = crate::cqrs::queries::project::get_project(
            state,
            &target.organization_id,
            &target.project_id,
        )
        .await?;
        let taken = detail
            .environments
            .iter()
            .filter(|environment| environment.id == target.environment_id)
            .flat_map(|environment| environment.applications.iter())
            .any(|application| application.name.eq_ignore_ascii_case(&name));
        if taken {
            return Err(AppError::ValidationError(format!(
                "`{project_name}` already has an application called `{name}`; change it with `set_compose_file` and `set_environment_variable`"
            )));
        }
    }

    let service = checked_compose(&arguments.compose, arguments.port)?;
    let env = deployment::parse_environment_content(&arguments.env)?;
    if env.iter().any(|(_, value)| value.len() > MAX_VALUE_BYTES) {
        return Err(AppError::ValidationError(format!(
            "Environment values are limited to {MAX_VALUE_BYTES} bytes"
        )));
    }
    let ports = primary_port(arguments.port, service.as_deref());
    crate::deployment::compose::domain_markers::required_routes(&env, &ports, &arguments.compose)
        .map_err(|error| AppError::ValidationError(format!("Domain marker: {error}")))?;

    let host = arguments
        .host
        .as_deref()
        .map(|host| host.trim().to_ascii_lowercase())
        .filter(|host| !host.is_empty());
    let port = arguments.port;
    if host.is_some() && port.is_none() {
        return Err(AppError::ValidationError(
            "A domain needs `port`, the container port it routes to".into(),
        ));
    }
    let https = host.as_deref().map(|host| {
        arguments
            .https
            .unwrap_or(!deployment::domains::is_local(host))
    });
    if let (Some(host), Some(port), Some(https)) = (&host, port, https) {
        deployment::domains::validate(state, host, port, https)?;
    }

    let title = format!("Deploy {name} in {project_name}");
    let summary = arguments.reason.clone().unwrap_or_else(|| {
        let mut steps = Vec::new();
        if target.project_id.is_empty() {
            steps.push(format!("creates the project {project_name}"));
        }
        steps.push(format!(
            "creates {name} from a compose file ({} lines)",
            arguments.compose.lines().count()
        ));
        if !env.is_empty() {
            steps.push(format!("sets {} variables", env.len()));
        }
        if let Some(host) = &host {
            let scheme = if https == Some(true) { "https" } else { "http" };
            steps.push(format!("serves it on {scheme}://{host}"));
        }
        steps.push("deploys it".into());
        let mut text = steps.join(", ");
        text[..1].make_ascii_uppercase();
        format!("{text}.")
    });

    let encoded = serde_json::to_string(&ComposeApp {
        project_name: project_name.clone(),
        name: name.clone(),
        host: host.clone(),
        https,
        ..arguments.clone()
    })
    .map_err(|error| AppError::InternalError(error.to_string()))?;
    let stored = store_action(
        state,
        conversation_id,
        actor,
        target,
        DEPLOY_COMPOSE,
        &encoded,
        title,
        summary,
    )
    .await?;

    // Names only: a value may be a secret.
    let names: Vec<&str> = env.iter().map(|(name, _)| name.as_str()).collect();
    Ok(ActionDto {
        added: Some(if names.is_empty() {
            format!("{project_name}/{name}")
        } else {
            format!("{project_name}/{name}, sets {}", names.join(", "))
        }),
        ..stored
    })
}

/// The port a compose application was created with, in the shape domain
/// markers read a catalog template's ports in.
pub(super) fn primary_port(
    port: Option<i64>,
    service: Option<&str>,
) -> Vec<crate::deployment::compose::domain_markers::CatalogPort> {
    port.and_then(|port| u16::try_from(port).ok())
        .map(
            |container| crate::deployment::compose::domain_markers::CatalogPort {
                container,
                service: service.map(str::to_owned),
                primary: true,
            },
        )
        .into_iter()
        .collect()
}

/// Stores an application built from source as one card: project (existing or
/// new), application, the source - a ZIP uploaded to the card's own URL, or a
/// Git repository - an optional domain, and a deploy.
///
/// `tool` is [`DEPLOY_ZIP`] or [`DEPLOY_REPOSITORY`]. For a ZIP the upload token
/// comes back alongside the card, shown once to the proposer; only its hash is
/// stored. A repository needs no token and the returned one is empty.
pub async fn propose_source_app(
    state: &SharedState,
    conversation_id: &str,
    actor: &AuthUser,
    target: &ActionTarget,
    tool: &str,
    arguments: SourceApp,
) -> Result<(ActionDto, String), AppError> {
    let zip = tool == DEPLOY_ZIP;
    let name = arguments.name.trim().to_owned();
    if name.is_empty() {
        return Err(AppError::ValidationError(
            "The application needs a `name`".into(),
        ));
    }
    if name.chars().count() > 64 {
        return Err(AppError::ValidationError(
            "An application name is limited to 64 characters".into(),
        ));
    }
    let project_name = project_name(Some(&arguments.project_name))?;
    if !(1..=65_535).contains(&arguments.container_port) {
        return Err(AppError::ValidationError(
            "`container_port` is required: the port the app listens on (1-65535). Ask the user."
                .into(),
        ));
    }
    let build_method = match arguments.build_method.trim() {
        "" | "railpack" => "railpack",
        "docker" => "docker",
        other => {
            return Err(AppError::ValidationError(format!(
                "`build_method` is `railpack` or `docker`, not `{other}`"
            )));
        }
    }
    .to_owned();
    let project_path = arguments
        .project_path
        .as_deref()
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .unwrap_or(".")
        .to_owned();
    let relative = |value: &str, what: &str| {
        let path = std::path::Path::new(value);
        if path.is_absolute()
            || path
                .components()
                .any(|part| matches!(part, std::path::Component::ParentDir))
        {
            return Err(AppError::ValidationError(format!(
                "{what} must be a relative path inside the project"
            )));
        }
        Ok(())
    };
    relative(&project_path, "`railpack_project_path`")?;
    let dockerfile_path = arguments
        .dockerfile_path
        .as_deref()
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(str::to_owned);
    if build_method == "docker" {
        let Some(path) = &dockerfile_path else {
            return Err(AppError::ValidationError(
                "A `docker` build needs `dockerfile_path`. Ask the user.".into(),
            ));
        };
        relative(path, "`dockerfile_path`")?;
    }

    let (git_url, git_branch) = if zip {
        (None, None)
    } else {
        let raw = arguments.git_url.as_deref().unwrap_or_default();
        let (clean, embedded) = crate::git::git_providers::split_embedded_credentials(raw)
            .map_err(AppError::ValidationError)?;
        if embedded.is_some() {
            return Err(AppError::ValidationError(
                "Do not put credentials in `git_url`: use a public repository, or a `git_provider_id` from `get git_providers`".into(),
            ));
        }
        if arguments.git_provider_id.is_none() {
            crate::security::ssrf::parse_https_url(&clean).map_err(AppError::ValidationError)?;
        }
        let branch = arguments
            .git_branch
            .as_deref()
            .map(str::trim)
            .filter(|branch| !branch.is_empty())
            .unwrap_or("main")
            .to_owned();
        (Some(clean), Some(branch))
    };
    // On unless the user said otherwise, wherever pushes can reach Litepod. A
    // ZIP has none to follow.
    let can_auto_deploy = !zip
        && deployment::source::can_auto_deploy(state, arguments.git_provider_id.as_deref()).await?;
    if !zip && arguments.auto_deploy == Some(true) && !can_auto_deploy {
        return Err(AppError::ValidationError(
            "`auto_deploy` needs a `git_provider_id` from `get git_providers` that sends push events (GitHub, GitLab, Gitea or Forgejo): a public `git_url` alone sends none".into(),
        ));
    }
    let auto_deploy = can_auto_deploy && arguments.auto_deploy.unwrap_or(true);
    let watch_paths = arguments
        .watch_paths
        .as_deref()
        .map(str::trim)
        .filter(|paths| !zip && !paths.is_empty())
        .map(str::to_owned);

    let host = arguments
        .host
        .as_deref()
        .map(|host| host.trim().to_ascii_lowercase())
        .filter(|host| !host.is_empty());
    let https = host.as_deref().map(|host| {
        arguments
            .https
            .unwrap_or(!deployment::domains::is_local(host))
    });
    if let (Some(host), Some(https)) = (&host, https) {
        deployment::domains::validate(state, host, arguments.container_port, https)?;
    }
    let existing = existing_source_target(state, target, &name).await?;
    // `build_server` arrives as a name or id; stored resolved, like every other target.
    let builder = match arguments.build_server_id.as_deref().map(str::trim) {
        Some(wanted) if !wanted.is_empty() => {
            Some(resolve_build_server(state, &target.organization_id, wanted).await?)
        }
        _ => None,
    };
    let build_delivery = arguments
        .build_delivery
        .as_deref()
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "transfer".into());
    let build_image_repository = arguments
        .build_image_repository
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    if builder.is_some() {
        if !matches!(build_delivery.as_str(), "transfer" | "registry") {
            return Err(AppError::ValidationError(
                "`delivery` must be `transfer` or `registry`".into(),
            ));
        }
        if build_delivery == "registry" && build_image_repository.is_none() {
            return Err(AppError::ValidationError(
                "`registry` delivery needs `image_repository`, e.g. `ghcr.io/team/app`".into(),
            ));
        }
    }

    let token = if zip {
        format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        )
    } else {
        String::new()
    };
    let what = if zip {
        "the uploaded ZIP".to_owned()
    } else {
        format!("the repository {}", git_url.as_deref().unwrap_or_default())
    };
    let title = format!("Deploy {name} from {what} in {project_name}");
    let summary = arguments.reason.clone().unwrap_or_else(|| {
        let mut steps = Vec::new();
        if target.project_id.is_empty() {
            steps.push(format!("creates the project {project_name}"));
        }
        match &existing {
            Some(_) => steps.push(format!("sets the source of {name} to {what}")),
            None => steps.push(format!("creates the application {name} from {what}")),
        }
        steps.push(format!(
            "builds it with {build_method} on port {}",
            arguments.container_port
        ));
        if let Some(builder) = &builder {
            steps.push(format!("on the build server {}", builder.name));
        }
        if auto_deploy {
            steps.push(match &watch_paths {
                Some(paths) => format!("redeploys it on every push that touches {paths}"),
                None => "redeploys it on every push".to_owned(),
            });
        }
        if let Some(host) = &host {
            let scheme = if https == Some(true) { "https" } else { "http" };
            steps.push(format!("serves it on {scheme}://{host}"));
        }
        let mut text = steps.join(", ");
        text[..1].make_ascii_uppercase();
        format!("{text}.")
    });

    let encoded = serde_json::to_string(&SourceApp {
        project_name: project_name.clone(),
        name: name.clone(),
        build_method,
        project_path: Some(project_path),
        dockerfile_path,
        git_url,
        git_branch,
        auto_deploy: Some(auto_deploy),
        watch_paths,
        host: host.clone(),
        https,
        upload_token_hash: if zip {
            super::upload::hash_token(&token)
        } else {
            String::new()
        },
        application_id: existing,
        build_server_id: builder.as_ref().map(|server| server.id.clone()),
        build_delivery: builder.as_ref().map(|_| build_delivery.clone()),
        build_image_repository: build_image_repository
            .filter(|_| builder.is_some() && build_delivery == "registry"),
        ..arguments
    })
    .map_err(|error| AppError::InternalError(error.to_string()))?;
    let stored = store_action(
        state,
        conversation_id,
        actor,
        target,
        tool,
        &encoded,
        title,
        summary,
    )
    .await?;

    Ok((
        ActionDto {
            added: Some(match &host {
                Some(host) => format!("{project_name}/{name} on {host}"),
                None => format!("{project_name}/{name}"),
            }),
            ..stored
        },
        token,
    ))
}

/// The id of the application called `name` in the target environment when a
/// source may go into it: one never deployed with no repository or image, or
/// one already built from an uploaded ZIP. Anything else under that name is
/// refused, since overwriting it would lose a working configuration.
pub(super) async fn existing_source_target(
    state: &SharedState,
    target: &ActionTarget,
    name: &str,
) -> Result<Option<String>, AppError> {
    if target.project_id.is_empty() {
        return Ok(None);
    }
    let detail = crate::cqrs::queries::project::get_project(
        state,
        &target.organization_id,
        &target.project_id,
    )
    .await?;
    let environment = detail
        .environments
        .iter()
        .find(|environment| environment.id == target.environment_id)
        .ok_or(AppError::EnvironmentNotFound)?;
    let Some(application) = environment
        .applications
        .iter()
        .find(|application| application.name.eq_ignore_ascii_case(name))
    else {
        return Ok(None);
    };

    let source = deployment::source::get(state, &application.id).await?;
    if source.source_upload {
        return Ok(Some(application.id.clone()));
    }
    let empty = source.git_url.is_none()
        && source.image_url.is_none()
        && deployment::history::list(state, &application.id)
            .await?
            .is_empty();
    if empty {
        return Ok(Some(application.id.clone()));
    }
    Err(AppError::ValidationError(format!(
        "`{}` already has an application called `{name}`, set up as a {} deploy. \
         Change it with `set_source`, pick another name, or remove it in Litepod first.",
        environment.name, source.deploy_type
    )))
}

/// Stores "join this application to a database's private network and put its
/// connection string in a variable". The password is read when this is applied,
/// on the server: it never passes through the model or the stored arguments.
#[allow(clippy::too_many_arguments)]
pub async fn propose_link_database(
    state: &SharedState,
    conversation_id: &str,
    actor: &AuthUser,
    target: &ActionTarget,
    database: &str,
    variable: Option<String>,
    scope: String,
    reason: Option<String>,
) -> Result<ActionDto, AppError> {
    let variable = variable.unwrap_or_else(|| "DATABASE_URL".into());
    if !deployment::is_environment_name(&variable) {
        return Err(AppError::ValidationError(format!(
            "`{variable}` is not a valid environment variable name"
        )));
    }
    if !matches!(scope.as_str(), "runtime" | "build") {
        return Err(AppError::ValidationError(
            "Environment scope must be runtime or build".into(),
        ));
    }
    let linkable =
        crate::deployment::resource_networks::list_linkable(state, &target.application_id).await?;
    let wanted = database.trim();
    let found = linkable.iter().find(|link| {
        link.resource_application_id == wanted || link.name.eq_ignore_ascii_case(wanted)
    });
    let Some(found) = found else {
        let names: Vec<&str> = linkable.iter().map(|link| link.name.as_str()).collect();
        return Err(AppError::ValidationError(format!(
            "No database `{wanted}` in this application's environment and server. Databases there: {}",
            if names.is_empty() {
                "none".into()
            } else {
                names.join(", ")
            }
        )));
    };

    let arguments = LinkDatabase {
        database_id: found.resource_application_id.clone(),
        database_kind: found.template_kind.clone().unwrap_or_default(),
        variable: variable.clone(),
        scope,
        reason: reason.clone(),
    };
    let encoded = serde_json::to_string(&arguments)
        .map_err(|error| AppError::InternalError(error.to_string()))?;
    let title = format!("Connect {} to {}", target.application_name, found.name);
    let summary = reason.unwrap_or_else(|| {
        format!(
            "Joins {} to {}'s private network and sets {variable} to its connection string. Redeploy {} to apply.",
            target.application_name, found.name, target.application_name
        )
    });
    let stored = store_action(
        state,
        conversation_id,
        actor,
        target,
        LINK_DATABASE,
        &encoded,
        title,
        summary,
    )
    .await?;
    Ok(ActionDto {
        added: Some(format!("{variable}=••••")),
        ..stored
    })
}

/// Stores "build this application on that build server" (or "build it where it
/// runs" when `build_server` is blank). The full checks - a Git source, the
/// builder's CPU against the deploy servers' - run again when it is applied.
#[allow(clippy::too_many_arguments)]
pub async fn propose_build_server(
    state: &SharedState,
    conversation_id: &str,
    actor: &AuthUser,
    target: &ActionTarget,
    build_server: Option<String>,
    delivery: Option<String>,
    image_repository: Option<String>,
    reason: Option<String>,
) -> Result<ActionDto, AppError> {
    let delivery = delivery
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "transfer".into());
    if !matches!(delivery.as_str(), "transfer" | "registry") {
        return Err(AppError::ValidationError(
            "`delivery` must be `transfer` or `registry`".into(),
        ));
    }
    let image_repository = image_repository
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let wanted = build_server
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let builder = match &wanted {
        None => None,
        Some(wanted) => Some(resolve_build_server(state, &target.organization_id, wanted).await?),
    };
    if builder.is_some() {
        if deployment::source::get(state, &target.application_id)
            .await?
            .deploy_type
            != "git"
        {
            return Err(AppError::ValidationError(
                "Build servers build Git and ZIP applications; this one only pulls a ready-made image"
                    .into(),
            ));
        }
        if delivery == "registry" && image_repository.is_none() {
            return Err(AppError::ValidationError(
                "`registry` delivery needs `image_repository`, e.g. `ghcr.io/team/app`".into(),
            ));
        }
    }
    let arguments = SetBuildServer {
        build_server_id: builder.as_ref().map(|server| server.id.clone()),
        build_server_name: builder.as_ref().map(|server| server.name.clone()),
        delivery: delivery.clone(),
        image_repository: image_repository.filter(|_| delivery == "registry"),
        reason: reason.clone(),
    };
    let encoded = serde_json::to_string(&arguments)
        .map_err(|error| AppError::InternalError(error.to_string()))?;
    let (title, default_summary) = match &arguments.build_server_name {
        Some(name) => (
            format!("Build {} on {name}", target.application_name),
            format!(
                "The next deploys of {} build on {name} and reach their server by {}.",
                target.application_name,
                if delivery == "registry" {
                    "registry"
                } else {
                    "direct transfer"
                }
            ),
        ),
        None => (
            format!("Build {} where it runs", target.application_name),
            format!(
                "{} stops using a build server and builds on the server that runs it.",
                target.application_name
            ),
        ),
    };
    store_action(
        state,
        conversation_id,
        actor,
        target,
        SET_BUILD_SERVER,
        &encoded,
        title,
        reason.unwrap_or(default_summary),
    )
    .await
}

/// A ready build-role server of the organization, by name or id.
pub(super) async fn resolve_build_server(
    state: &SharedState,
    organization_id: &str,
    wanted: &str,
) -> Result<crate::servers::repository::ServerRecord, AppError> {
    let builders: Vec<_> =
        crate::servers::repository::list_for_organization(state, organization_id, false)
            .await?
            .into_iter()
            .filter(|server| server.role == "build")
            .collect();
    let found = builders
        .iter()
        .find(|server| server.name.eq_ignore_ascii_case(wanted) || server.id == wanted);
    match found {
        Some(server) if server.state == crate::servers::model::ServerState::Ready => {
            Ok(server.clone())
        }
        Some(server) => Err(AppError::ValidationError(format!(
            "The build server {} is not ready yet",
            server.name
        ))),
        None => Err(AppError::ValidationError(format!(
            "No build server called `{wanted}`. Build servers: {}",
            if builders.is_empty() {
                "none - connect a server with the build role first".into()
            } else {
                builders
                    .iter()
                    .map(|server| server.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            }
        ))),
    }
}

/// Stores "move this application to that server". The move itself validates
/// again when applied and runs in the background; the source keeps serving
/// until the target is up.
#[allow(clippy::too_many_arguments)]
pub async fn propose_move_application(
    state: &SharedState,
    conversation_id: &str,
    actor: &AuthUser,
    target: &ActionTarget,
    server_id: &str,
    server_name: &str,
    copy_volumes: bool,
    reason: Option<String>,
) -> Result<ActionDto, AppError> {
    let placement: Option<(Option<String>, Option<String>)> =
        sqlx::query_as("SELECT server_id, server_group_id FROM applications WHERE id = ?1")
            .bind(&target.application_id)
            .fetch_optional(&state.db)
            .await?;
    match placement.ok_or(AppError::ApplicationNotFound)? {
        (None, _) => {
            return Err(AppError::ValidationError(
                "This application runs on every server of a group; change the group's members instead"
                    .into(),
            ));
        }
        (Some(current), _) if current == server_id => {
            return Err(AppError::ValidationError(format!(
                "{} already runs on {server_name}",
                target.application_name
            )));
        }
        _ => {}
    }
    let arguments = MoveApplication {
        server_id: server_id.to_owned(),
        server_name: server_name.to_owned(),
        application_name: target.application_name.clone(),
        copy_volumes,
        reason: reason.clone(),
    };
    let encoded = serde_json::to_string(&arguments)
        .map_err(|error| AppError::InternalError(error.to_string()))?;
    let summary = reason.unwrap_or_else(|| {
        if copy_volumes {
            format!(
                "Stops {}, copies its volumes to {server_name}, deploys it there and retires the old copy.",
                target.application_name
            )
        } else {
            format!(
                "Deploys {} on {server_name} without its volume data and retires the old copy once it is up.",
                target.application_name
            )
        }
    });
    store_action(
        state,
        conversation_id,
        actor,
        target,
        MOVE_APPLICATION,
        &encoded,
        format!("Move {} to {server_name}", target.application_name),
        summary,
    )
    .await
}
