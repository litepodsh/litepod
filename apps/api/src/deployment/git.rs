use std::{
    ffi::OsString,
    path::{Component, Path},
    sync::mpsc::Sender,
};

use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};

use crate::utils::now_ms;
use futures_util::StreamExt;
use podman_api::Podman;

use crate::{dtos::response::AppError, git::git_providers, state::state::SharedState};

use super::{
    BUILD_CPU_PERIOD_US, decrypted_environment, default_build_memory,
    default_build_memory_log_line, resource_limits, resource_log_line,
};

pub mod build_server;
pub mod compose;
mod containerfile;
pub mod railpack;

fn image_tag(application_id: &str) -> String {
    format!("litepod-app-{application_id}:latest")
}

pub(crate) fn repo_dir(state: &SharedState, application_id: &str) -> std::path::PathBuf {
    crate::servers::replica::scoped_path(state.data_dir.join("repos").join(application_id))
}

fn safe_repo_path(repo_root: &str, configured_path: &str) -> Result<String, String> {
    let path = Path::new(configured_path);
    if path.as_os_str().is_empty()
        || path
            .components()
            .any(|component| !matches!(component, Component::CurDir | Component::Normal(_)))
    {
        return Err("Dockerfile path must stay inside the repository".into());
    }
    Ok(format!("{repo_root}/{configured_path}"))
}

fn environment_file_contents(environment: &[(String, String)]) -> Result<String, String> {
    environment
        .iter()
        .map(|(name, value)| {
            if value.contains(['\n', '\r']) {
                Err(format!(
                    "Runtime variable {name} contains a newline and cannot be used in an env file"
                ))
            } else {
                Ok(format!("{name}={value}\n"))
            }
        })
        .collect()
}

fn railpack_container_context(project_path: &str) -> Result<String, String> {
    let path = Path::new(project_path);
    if path.as_os_str().is_empty()
        || path
            .components()
            .any(|component| !matches!(component, Component::CurDir | Component::Normal(_)))
    {
        return Err("Railpack project path must stay inside the repository".into());
    }
    let suffix = path
        .components()
        .filter_map(|component| match component {
            Component::Normal(value) => value.to_str(),
            Component::CurDir => None,
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/");
    Ok(if suffix.is_empty() {
        "/workspace/source".into()
    } else {
        format!("/workspace/source/{suffix}")
    })
}

/// Vets a submodule's fetch URL from inside the blocking clone task, where the
/// async SSRF guards (`ssrf::assert_host`) can't be awaited.
///
/// `.gitmodules` is attacker-controlled: a submodule URL can point at an
/// internal address (SSRF) or at a third-party host that would receive the
/// parent repo's credentials as HTTP basic auth (token leak). This mirrors
/// `ssrf::assert_host` with a blocking resolver, and decides credential reuse.
///
/// Returns whether the parent's credentials may be sent to this submodule:
/// only when its host matches the parent repo's. A relative submodule path
/// resolves against the parent's own remote (same host, already validated), so
/// it inherits the credentials; an scp/ssh-style URL carries no HTTP token.
fn vet_submodule_url(raw: &str, parent_host: &str, allow_private: bool) -> Result<bool, String> {
    use std::net::ToSocketAddrs;

    let raw = raw.trim();
    // Relative to the parent remote (`./sub`, `../sub`, `/sub`): same host as
    // the parent, which was validated before the clone.
    if raw.starts_with("./") || raw.starts_with("../") || raw.starts_with('/') {
        return Ok(true);
    }
    let Ok(url) = url::Url::parse(raw) else {
        // scp-style `git@host:path` or other non-URL: SSH auth, never the HTTP
        // token, so there is nothing to leak. Leave resolution to git.
        return Ok(false);
    };
    if !matches!(url.scheme(), "http" | "https" | "git") {
        return Ok(false);
    }
    let host = url
        .host_str()
        .ok_or_else(|| "Submodule URL has no host".to_string())?;
    let port = url.port_or_known_default().unwrap_or(443);
    let mut resolved = false;
    for address in (host, port)
        .to_socket_addrs()
        .map_err(|e| format!("Could not resolve submodule host {host}: {e}"))?
    {
        resolved = true;
        if !allow_private && !crate::security::ssrf::is_public(address.ip()) {
            return Err(format!(
                "Submodule host {host} resolves to a non-public address ({}) and will not be fetched",
                address.ip()
            ));
        }
    }
    if !resolved {
        return Err(format!(
            "Submodule host {host} did not resolve to any address"
        ));
    }
    Ok(host.eq_ignore_ascii_case(parent_host))
}

/// Initializes and fetches every submodule the checked-out tree declares,
/// recursively (a submodule can itself have submodules). Reuses the parent
/// repo's own credentials only for submodules on the parent's host (see
/// `vet_submodule_url`), and refuses any whose URL points at a non-public
/// address unless the provider is explicitly self-hosted (`allow_private`).
fn update_submodules(
    repo: &git2::Repository,
    credentials: Option<(&str, &str)>,
    parent_host: &str,
    allow_private: bool,
) -> Result<(), String> {
    let submodules = repo.submodules().map_err(|e| e.to_string())?;
    for mut submodule in submodules {
        submodule.init(true).map_err(|e| e.to_string())?;
        let name = submodule.name().unwrap_or("?").to_string();
        let submodule_url = submodule
            .url()
            .ok()
            .flatten()
            .unwrap_or_default()
            .to_string();
        let send_credentials = vet_submodule_url(&submodule_url, parent_host, allow_private)
            .map_err(|e| format!("Submodule '{name}': {e}"))?;
        let mut callbacks = git2::RemoteCallbacks::new();
        if send_credentials && let Some((username, password)) = credentials {
            let username = username.to_string();
            let password = password.to_string();
            callbacks.credentials(move |_url, username_from_url, _allowed| {
                git2::Cred::userpass_plaintext(username_from_url.unwrap_or(&username), &password)
            });
        }
        let mut fetch = git2::FetchOptions::new();
        fetch.remote_callbacks(callbacks);
        let mut update_opts = git2::SubmoduleUpdateOptions::new();
        update_opts.fetch(fetch);
        git_providers::retry_connect(|| submodule.update(true, Some(&mut update_opts)))
            .map_err(|e| format!("Submodule '{name}': {e}"))?;
        // Recurse: the submodule's own working tree may declare its own
        // submodules, only discoverable once `update` has checked it out. The
        // parent host carries down so credentials never cross to a new host.
        if let Ok(nested) = submodule.open() {
            update_submodules(&nested, credentials, parent_host, allow_private)?;
        }
    }
    Ok(())
}

/// Best-effort `git lfs pull`: skipped entirely (not an error) when the tree
/// has no `.gitattributes` LFS filter, or when the `git-lfs` binary is
/// missing (older/slimmer runtime images). Real LFS content only matters to
/// the app's own build, so a missing binary degrades to pointer files
/// checked out as plain text rather than failing the whole deploy.
///
/// ponytail: shells out instead of a native LFS client because libgit2 has
/// none; runs in a scratch clone of the credentials into the remote URL for
/// this one subprocess, never persisted to `.git/config`.
fn pull_lfs_if_needed(destination: &Path, credentials: Option<(&str, &str)>) -> Result<(), String> {
    let uses_lfs = std::fs::read_to_string(destination.join(".gitattributes"))
        .map(|content| content.contains("filter=lfs"))
        .unwrap_or(false);
    if !uses_lfs {
        return Ok(());
    }
    if std::process::Command::new("git-lfs")
        .arg("version")
        .output()
        .is_err()
    {
        tracing::warn!(
            destination = %destination.display(),
            "repository declares Git LFS filters but the git-lfs binary is unavailable; pointer files were checked out instead of real content"
        );
        return Ok(());
    }
    let original_url = std::process::Command::new("git")
        .args([
            "-C",
            &destination.to_string_lossy(),
            "remote",
            "get-url",
            "origin",
        ])
        .output()
        .map_err(|e| format!("Could not read the git remote for LFS: {e}"))
        .and_then(|output| {
            if output.status.success() {
                Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
            } else {
                Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
            }
        })?;
    if let Some((username, password)) = credentials {
        if let Ok(mut url) = url::Url::parse(&original_url) {
            let _ = url.set_username(username);
            let _ = url.set_password(Some(password));
            let _ = std::process::Command::new("git")
                .args([
                    "-C",
                    &destination.to_string_lossy(),
                    "remote",
                    "set-url",
                    "origin",
                    url.as_str(),
                ])
                .status();
        }
    }
    let result = std::process::Command::new("git")
        .args(["-C", &destination.to_string_lossy(), "lfs", "pull"])
        .output();
    // Always restore the plain URL, even on failure, so no credential lingers
    // in `.git/config` past this one subprocess call.
    let _ = std::process::Command::new("git")
        .args([
            "-C",
            &destination.to_string_lossy(),
            "remote",
            "set-url",
            "origin",
            &original_url,
        ])
        .status();
    match result {
        Ok(output) if output.status.success() => Ok(()),
        Ok(output) => Err(format!(
            "git lfs pull failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )),
        Err(e) => Err(format!("Could not run git lfs pull: {e}")),
    }
}

/// Blocking shallow clone; call inside `tokio::task::spawn_blocking`. Returns
/// the checked-out commit's full SHA and one-line summary - normally
/// `branch`'s tip, or `target_sha` once pinned to it below.
fn clone_repo(
    repo_url: &str,
    branch: &str,
    target_sha: Option<&str>,
    credentials: Option<(&str, &str)>,
    destination: &Path,
    progress_tx: Option<Sender<String>>,
    allow_private: bool,
) -> Result<(String, String, Option<String>, Option<String>), String> {
    // Credentials follow to a submodule only if it is on this same host.
    let parent_host = url::Url::parse(repo_url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_string))
        .unwrap_or_default();
    let password = credentials.map(|(_, p)| p).unwrap_or("");
    let username = credentials.map(|(u, _)| u.to_string());
    let password_owned = credentials.map(|(_, p)| p.to_string());
    let mut last_phase = "";
    let mut last_percent = -1;

    // Retry when the host does not accept the connection, and on macOS APFS race condition
    // where git2 tries to create lock files before the pack directory exists internally.
    let mut last_err: Option<git2::Error> = None;
    for attempt in 1..=git_providers::CONNECT_ATTEMPTS {
        if let Some(error) = &last_err {
            let _ = std::fs::remove_dir_all(destination);
            if git_providers::is_connect_failure(error) {
                if let Some(tx) = &progress_tx {
                    let _ = tx.send(format!(
                        "Could not connect to {parent_host}, trying again ({attempt}/{})",
                        git_providers::CONNECT_ATTEMPTS
                    ));
                }
                std::thread::sleep(git_providers::CONNECT_RETRY_DELAY);
            } else {
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
        }

        let username = username.clone();
        let password_owned = password_owned.clone();
        // The clone's own callbacks consume these below; the pin-fetch step
        // after a successful clone needs its own copy of the same credentials.
        let pin_username = username.clone();
        let pin_password = password_owned.clone();
        let checkout_tx = progress_tx.clone();
        let mut checkout_percent = -1;

        let mut callbacks = git2::RemoteCallbacks::new();
        if let (Some(username), Some(password_owned)) = (username, password_owned) {
            callbacks.credentials(move |_url, username_from_url, _allowed| {
                git2::Cred::userpass_plaintext(
                    username_from_url.unwrap_or(&username),
                    &password_owned,
                )
            });
        }

        let mut checkout = git2::build::CheckoutBuilder::new();
        checkout.progress(move |_path, current, total| {
            if let Some(tx) = &checkout_tx {
                if total > 0 {
                    let percent = (current * 100 / total) as i32;
                    if percent != checkout_percent
                        && (percent == 0 || percent == 100 || percent % 5 == 0)
                    {
                        checkout_percent = percent;
                        let _ = tx.send(format!(
                            "Checking out files: {percent}% ({current}/{total})"
                        ));
                    }
                }
            }
        });

        let progress_tx = progress_tx.clone();
        callbacks.transfer_progress(move |stats| {
            let total = stats.total_objects();
            if let Some(tx) = &progress_tx {
                if total > 0 {
                    let (phase, current, phase_total) = if stats.received_objects() < total {
                        ("Receiving objects", stats.received_objects(), total)
                    } else if stats.indexed_objects() < total {
                        ("Indexing objects", stats.indexed_objects(), total)
                    } else if stats.total_deltas() > 0
                        && stats.indexed_deltas() < stats.total_deltas()
                    {
                        (
                            "Resolving deltas",
                            stats.indexed_deltas(),
                            stats.total_deltas(),
                        )
                    } else {
                        ("Processing objects", total, total)
                    };
                    let percent = (current * 100 / phase_total) as i32;
                    if phase != last_phase {
                        last_phase = phase;
                        last_percent = -1;
                    }
                    if percent != last_percent
                        && (percent == 0 || percent == 100 || percent % 5 == 0)
                    {
                        last_percent = percent;
                        let _ = tx.send(format!("{phase}: {percent}% ({current}/{phase_total})"));
                    }
                }
            } else {
                let _ = last_phase;
                let _ = last_percent;
            }
            true
        });

        let mut fetch = git2::FetchOptions::new();
        fetch.remote_callbacks(callbacks);
        fetch.depth(1);
        let mut builder = git2::build::RepoBuilder::new();
        builder.fetch_options(fetch);
        builder.branch(branch);
        builder.with_checkout(checkout);

        match builder.clone(repo_url, destination) {
            Ok(repo) => {
                let commit = repo
                    .head()
                    .and_then(|head| head.peel_to_commit())
                    .map_err(|e| e.to_string())?;
                // Rollback: the shallow clone above only has `branch`'s tip, not
                // an arbitrary older commit. Pull that one exact commit on top
                // (most Git hosts allow fetching a reachable SHA directly, even
                // though it wasn't advertised as a branch/tag tip) and check it
                // out instead of the branch tip we just cloned.
                let commit = match target_sha {
                    Some(sha) if sha != commit.id().to_string() => {
                        let mut remote = repo.find_remote("origin").map_err(|e| e.to_string())?;
                        let mut pin_callbacks = git2::RemoteCallbacks::new();
                        if let (Some(pin_username), Some(pin_password)) =
                            (pin_username, pin_password)
                        {
                            pin_callbacks.credentials(move |_url, username_from_url, _allowed| {
                                git2::Cred::userpass_plaintext(
                                    username_from_url.unwrap_or(&pin_username),
                                    &pin_password,
                                )
                            });
                        }
                        let mut pin_fetch = git2::FetchOptions::new();
                        pin_fetch.depth(1);
                        pin_fetch.remote_callbacks(pin_callbacks);
                        git_providers::retry_connect(|| {
                            remote.fetch(&[sha], Some(&mut pin_fetch), None)
                        })
                        .map_err(|e| {
                            format!(
                                "Could not fetch commit {sha}: {e} — the remote may no longer have this commit, or may not allow fetching by exact commit SHA"
                            )
                        })?;
                        let oid = git2::Oid::from_str(sha)
                            .map_err(|e| format!("Invalid commit sha {sha}: {e}"))?;
                        let target_commit = repo.find_commit(oid).map_err(|e| {
                            format!("Commit {sha} was not found in the repository after fetching it: {e}")
                        })?;
                        repo.checkout_tree(
                            target_commit.as_object(),
                            Some(git2::build::CheckoutBuilder::new().force()),
                        )
                        .map_err(|e| e.to_string())?;
                        repo.set_head_detached(oid).map_err(|e| e.to_string())?;
                        target_commit
                    }
                    _ => commit,
                };
                update_submodules(&repo, credentials, &parent_host, allow_private)?;
                pull_lfs_if_needed(destination, credentials)?;
                let author = commit.author();
                return Ok((
                    commit.id().to_string(),
                    commit.summary().ok().flatten().unwrap_or("").to_string(),
                    author.name().ok().map(str::to_string),
                    author.email().ok().map(str::to_string),
                ));
            }
            Err(e) => {
                let msg = e.to_string();
                if git_providers::is_connect_failure(&e)
                    || (msg.contains(".lock") && msg.contains("No such file or directory"))
                {
                    last_err = Some(e);
                    continue;
                }
                return Err(git_providers::sanitize_git_error(&msg, password));
            }
        }
    }
    Err(git_providers::sanitize_git_error(
        &last_err.unwrap().to_string(),
        password,
    ))
}

pub async fn enqueue(
    state: &SharedState,
    organization_id: &str,
    project_id: &str,
    environment_id: &str,
    application_id: &str,
    triggered_by: &str,
    created_by: Option<&str>,
) -> Result<super::queue::DeploymentJobDto, AppError> {
    let source = super::source::get(state, application_id).await?;
    let missing = (!source.source_upload
        && (source.git_url.as_deref().unwrap_or("").trim().is_empty()
            || source.git_branch.as_deref().unwrap_or("").trim().is_empty()))
        || source.container_port.is_none();
    let method_ready = match source.build_method.as_str() {
        "docker" => source
            .dockerfile_path
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty()),
        "compose" => {
            source
                .compose_file_path
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
                && source
                    .compose_public_service
                    .as_deref()
                    .is_some_and(|value| !value.trim().is_empty())
        }
        "railpack" => true,
        _ => false,
    };
    if missing || !method_ready {
        return Err(AppError::ValidationError(
            "Configure the Git source and selected build method before deploying".into(),
        ));
    }
    super::ensure_deployment(state, application_id).await?;
    let (container_name, _) = super::identity(state, application_id).await?;
    let run_id = super::history::start(
        state,
        application_id,
        "git",
        &source.build_method,
        triggered_by,
        source.git_branch.as_deref(),
        created_by,
    )
    .await?;
    let snapshot =
        serde_json::to_string(&source).map_err(|e| AppError::InternalError(e.to_string()))?;
    let conn = crate::git::repositories::db::get_conn(state).await;
    crate::git::repositories::db::retry_on_stale_snapshot(|| async {
        sqlx::query("UPDATE application_deployments SET status = 'deploying', container_name = CASE WHEN deployed_at IS NULL THEN ?1 ELSE container_name END, last_error = NULL, updated_at = ?2 WHERE application_id = ?3")
            .bind(container_name.clone())
            .bind(now_ms())
            .bind(application_id)
            .execute(&conn)
            .await
            .map_err(AppError::from)
    })
    .await?;
    super::queue::enqueue(
        state,
        super::queue::EnqueueJobInput {
            application_id: application_id.into(),
            project_id: project_id.into(),
            environment_id: environment_id.into(),
            organization_id: organization_id.into(),
            source_type: "git".into(),
            source_snapshot: snapshot.clone(),
            build_method: source.build_method.clone(),
            build_snapshot: snapshot,
            run_id,
        },
    )
    .await
}

/// Redeploys the exact commit a previous successful run built, instead of
/// the branch's current tip. Everything else (build method, resource
/// limits, env vars, domains) stays whatever is configured *now* - only the
/// source commit is pinned to the past. `pipeline` does the actual pin via
/// `history::pin_commit`, which it reads back at the top of the clone step.
pub async fn enqueue_rollback(
    state: &SharedState,
    organization_id: &str,
    project_id: &str,
    environment_id: &str,
    application_id: &str,
    target_sha: &str,
    created_by: Option<&str>,
) -> Result<super::queue::DeploymentJobDto, AppError> {
    let source = super::source::get(state, application_id).await?;
    if source.source_upload
        && super::source_archive::version_file(state, application_id, target_sha).is_none()
    {
        return Err(AppError::ValidationError(
            "That version's ZIP is no longer kept (the last 10 uploads are). Upload it again."
                .into(),
        ));
    }
    let missing = (!source.source_upload
        && (source.git_url.as_deref().unwrap_or("").trim().is_empty()
            || source.git_branch.as_deref().unwrap_or("").trim().is_empty()))
        || source.container_port.is_none();
    let method_ready = match source.build_method.as_str() {
        "docker" => source
            .dockerfile_path
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty()),
        "compose" => {
            source
                .compose_file_path
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
                && source
                    .compose_public_service
                    .as_deref()
                    .is_some_and(|value| !value.trim().is_empty())
        }
        "railpack" => true,
        _ => false,
    };
    if missing || !method_ready {
        return Err(AppError::ValidationError(
            "Configure the Git source and selected build method before rolling back".into(),
        ));
    }
    super::ensure_deployment(state, application_id).await?;
    let (container_name, _) = super::identity(state, application_id).await?;
    let run_id = super::history::start(
        state,
        application_id,
        "git",
        &source.build_method,
        "manual_rollback",
        source.git_branch.as_deref(),
        created_by,
    )
    .await?;
    super::history::pin_commit(state, &run_id, target_sha).await?;
    let snapshot =
        serde_json::to_string(&source).map_err(|e| AppError::InternalError(e.to_string()))?;
    let conn = crate::git::repositories::db::get_conn(state).await;
    crate::git::repositories::db::retry_on_stale_snapshot(|| async {
        sqlx::query("UPDATE application_deployments SET status = 'deploying', container_name = CASE WHEN deployed_at IS NULL THEN ?1 ELSE container_name END, last_error = NULL, updated_at = ?2 WHERE application_id = ?3")
            .bind(container_name.clone())
            .bind(now_ms())
            .bind(application_id)
            .execute(&conn)
            .await
            .map_err(AppError::from)
    })
    .await?;
    super::queue::enqueue(
        state,
        super::queue::EnqueueJobInput {
            application_id: application_id.into(),
            project_id: project_id.into(),
            environment_id: environment_id.into(),
            organization_id: organization_id.into(),
            source_type: "git".into(),
            source_snapshot: snapshot.clone(),
            build_method: source.build_method.clone(),
            build_snapshot: snapshot,
            run_id,
        },
    )
    .await
}

pub(crate) async fn run(
    state: SharedState,
    application_id: String,
    run_id: String,
) -> Result<(), String> {
    let outcome = pipeline(&state, &application_id, &run_id).await;
    if let Err(error) = &outcome {
        let _ = super::history::finish(&state, &run_id, "failed", Some(error)).await;
        super::rollout::record_failure(&state, &application_id, error).await;
    } else {
        let _ = super::history::finish(&state, &run_id, "succeeded", None).await;
    }
    // A maintenance companion is parked (or its failure recorded) right here,
    // before anything can route to it.
    super::maintenance_companion::on_build_finished(&state, &application_id, &outcome).await;
    outcome?;
    if super::source::get(&state, &application_id)
        .await
        .map(|source| source.build_method != "compose")
        .unwrap_or(true)
    {
        let _ = std::fs::remove_dir_all(repo_dir(&state, &application_id));
    }
    Ok(())
}

/// Builds a Git Docker application's image (tagged `image_tag`) on an SSH server. The
/// repository is cloned centrally only because its provider credentials live
/// here; the remote host receives a credential-free source archive and all
/// Podman operations below go through `ServerRuntime`.
async fn remote_docker_build(
    state: &SharedState,
    application_id: &str,
    run_id: &str,
    source: &crate::dtos::deployment::SourceConfigDto,
    repo: &Path,
    runtime: &crate::servers::runtime::ServerRuntime,
) -> Result<(), String> {
    let build_environment = decrypted_environment(state, application_id, "build")
        .await
        .map_err(|error| error.to_string())?;
    if !build_environment.is_empty() {
        return Err("Remote Docker builds with build-time variables are not supported yet because build secrets must not be sent as SSH command arguments. Move these values to runtime variables or deploy on the local server.".into());
    }

    let dockerfile_path = source
        .dockerfile_path
        .as_deref()
        .ok_or_else(|| "Dockerfile path is missing".to_string())?;
    let dockerfile = repo.join(dockerfile_path);
    if !dockerfile.is_file() {
        return Err(format!(
            "No Dockerfile found at {dockerfile_path} in the repository"
        ));
    }
    if runtime.is_freebsd() {
        warn_freebsd_base_images(state, run_id, &dockerfile).await;
    }

    // The clone's .git directory can include the source URL; never transfer it
    // to a deployment server once the commit metadata has been recorded.
    let _ = std::fs::remove_dir_all(repo.join(".git"));
    let _ = super::history::append(
        state,
        run_id,
        "info",
        "Uploading build context to the selected server",
    )
    .await;
    let remote_repo = runtime
        .upload_workspace_tree(application_id, repo, "repo")
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "Remote build workspace was not created".to_string())?;
    let remote_dockerfile = safe_repo_path(&remote_repo, dockerfile_path)?;

    let _ = super::history::append(
        state,
        run_id,
        "info",
        "Building Docker image on selected server",
    )
    .await;
    let mut build = vec![
        OsString::from("build"),
        OsString::from("--layers"),
        OsString::from("--force-rm"),
        OsString::from("--file"),
        OsString::from(remote_dockerfile),
        OsString::from("--tag"),
        OsString::from(image_tag(application_id)),
    ];
    if let Some(limits) = resource_limits(source)? {
        build.extend([
            OsString::from("--cpu-period"),
            OsString::from(BUILD_CPU_PERIOD_US.to_string()),
            OsString::from("--cpu-quota"),
            OsString::from(limits.cpu_quota_us.to_string()),
            OsString::from("--memory"),
            OsString::from(limits.memory_bytes.to_string()),
            OsString::from("--memory-swap"),
            OsString::from(limits.memswap_bytes.to_string()),
        ]);
    } else if let Some((memory, memswap)) =
        default_build_memory_for(state, run_id, source, Some(runtime)).await
    {
        build.extend([
            OsString::from("--memory"),
            OsString::from(memory.to_string()),
            OsString::from("--memory-swap"),
            OsString::from(memswap.to_string()),
        ]);
    }
    build.push(OsString::from(&remote_repo));
    // A real Dockerfile build routinely takes minutes; stream it like the
    // Railpack builds instead of the buffered `podman()` shape, which used a
    // 45s SSH-command budget meant for short commands and always timed out
    // on non-trivial images.
    stream_podman_step(
        runtime,
        &build,
        state,
        run_id,
        std::time::Duration::from_secs(30 * 60),
        "Could not build Docker image on selected server",
    )
    .await
}

/// Warns in the deploy log about base images that do not run on FreeBSD; the build
/// still runs, since a later stage may replace the image that fails.
async fn warn_freebsd_base_images(state: &SharedState, run_id: &str, dockerfile: &Path) {
    let contents = std::fs::read_to_string(dockerfile).unwrap_or_default();
    for (image, issue) in crate::servers::freebsd::dockerfile_issues(&contents) {
        let line = format!("Base image {image}: {issue}");
        let _ = super::history::append(state, run_id, "warn", &line).await;
    }
}

/// Runs the same two-stage Railpack build on an SSH server, leaving the image
/// loaded there as `image_tag`. The source
/// clone and generated builder context are transferred through the existing
/// app-scoped SSH workspace; the remote builder never sees litepod's data volume
/// or another application's files.
async fn remote_railpack_build(
    state: &SharedState,
    application_id: &str,
    run_id: &str,
    source: &crate::dtos::deployment::SourceConfigDto,
    repo: &Path,
    runtime: &crate::servers::runtime::ServerRuntime,
) -> Result<(), String> {
    if runtime.is_freebsd() {
        return Err(crate::servers::freebsd::RAILPACK_UNSUPPORTED.into());
    }
    let workspace = runtime
        .ensure_workspace(application_id)
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "Remote Railpack workspace was not created".to_string())?;
    let context = railpack_container_context(&source.railpack_project_path)?;
    let _ = std::fs::remove_dir_all(repo.join(".git"));
    let remote_repo = runtime
        .upload_workspace_tree(application_id, repo, "repo")
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "Remote Railpack repository was not uploaded".to_string())?;
    let builder_context = railpack::stage_builder_context(run_id)?;
    let builder_directory = format!("railpack-builder-{run_id}");
    let remote_builder_context = runtime
        .upload_workspace_tree(application_id, &builder_context, &builder_directory)
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "Remote Railpack builder context was not uploaded".to_string())?;
    let _ = std::fs::remove_dir_all(&builder_context);
    let builder_image = format!("litepod-railpack-builder-{application_id}:{run_id}");
    let _ = super::history::append(
        state,
        run_id,
        "info",
        "Building Railpack worker on the selected server",
    )
    .await;
    stream_podman_step(
        runtime,
        &[
            OsString::from("build"),
            OsString::from("--tag"),
            OsString::from(&builder_image),
            OsString::from("--file"),
            OsString::from(format!(
                "{remote_builder_context}/Dockerfile.railpack-builder"
            )),
            OsString::from(&remote_builder_context),
        ],
        state,
        run_id,
        std::time::Duration::from_secs(30 * 60),
        "Could not build the remote Railpack worker",
    )
    .await?;

    let railpack_root = format!("{workspace}/railpack/{run_id}");
    runtime
        .remote_command(&[
            OsString::from("mkdir"),
            OsString::from("-p"),
            OsString::from(format!("{railpack_root}/out")),
            OsString::from(format!("{railpack_root}/build")),
        ])
        .await
        .map_err(|error| error.to_string())?;
    let mut build_environment = decrypted_environment(state, application_id, "build")
        .await
        .map_err(|error| error.to_string())?;
    railpack::apply_start_command(
        &mut build_environment,
        source.railpack_start_command.as_deref(),
    );
    let build_env =
        crate::servers::ssh::SecretFile::write(&environment_file_contents(&build_environment)?)
            .map_err(|error| error.to_string())?;
    let staged_build_env = runtime
        .upload_workspace_file(application_id, build_env.path(), "railpack.build.env")
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "Remote Railpack build environment was not uploaded".to_string())?;
    runtime
        .remote_command(&[
            OsString::from("mv"),
            OsString::from(staged_build_env),
            OsString::from(format!("{railpack_root}/out/build-env")),
        ])
        .await
        .map_err(|error| error.to_string())?;

    let planner_name = format!("litepod-railpack-prepare-{application_id}-{run_id}");
    let _ = super::history::append(
        state,
        run_id,
        "info",
        "Preparing Railpack build plan on the selected server",
    )
    .await;
    stream_podman_step(
        runtime,
        &[
            OsString::from("run"),
            OsString::from("--rm"),
            OsString::from("--name"),
            OsString::from(&planner_name),
            // `z` relabels for SELinux; the privileged builder below runs unconfined.
            OsString::from("--volume"),
            OsString::from(format!("{remote_repo}:/workspace/source:ro,z")),
            OsString::from("--volume"),
            OsString::from(format!("{railpack_root}:/railpack:z")),
            OsString::from("--env"),
            OsString::from(format!("CONTEXT_DIR={context}")),
            OsString::from("--env"),
            OsString::from("OUT_DIR=/railpack/out"),
            OsString::from(&builder_image),
        ],
        state,
        run_id,
        std::time::Duration::from_secs(5 * 60),
        "Remote Railpack plan preparation failed",
    )
    .await?;

    let builder_name = railpack::builder_name(application_id, run_id);
    let _ = super::history::append(
        state,
        run_id,
        "info",
        "Starting isolated Railpack builder on the selected server",
    )
    .await;
    let mut builder_run = vec![
        OsString::from("run"),
        OsString::from("--rm"),
        OsString::from("--privileged"),
        OsString::from("--name"),
        OsString::from(&builder_name),
        OsString::from("--entrypoint"),
        OsString::from("/usr/local/bin/railpack-build"),
        OsString::from("--volume"),
        OsString::from(format!("{remote_repo}:/workspace/source:ro")),
        OsString::from("--volume"),
        OsString::from(format!("{railpack_root}:/workspace/inputs:ro")),
        OsString::from("--volume"),
        OsString::from(format!("{railpack_root}/build:/output")),
        OsString::from("--env"),
        OsString::from(format!("IMAGE_TAG={}", image_tag(application_id))),
        OsString::from("--env"),
        OsString::from(format!("CONTEXT_DIR={context}")),
        OsString::from("--env"),
        OsString::from("PLAN_DIR=/workspace/inputs/out"),
        OsString::from("--env"),
        OsString::from("OUT_DIR=/output"),
        OsString::from("--env"),
        OsString::from(format!("RAILPACK_CLEAN_BUILD={}", source.clean_build)),
    ];
    if !source.clean_build {
        builder_run.extend([
            OsString::from("--volume"),
            OsString::from(format!(
                "{}:/litepod-cache:nocopy",
                railpack::cache_name(application_id)
            )),
            OsString::from("--env"),
            OsString::from(format!(
                "RAILPACK_CACHE_SCOPE={}",
                railpack::cache_scope(source)
            )),
        ]);
    }
    // Unlike the plain-Docker remote build above, this previously applied no
    // resource limits at all — an unbounded remote Railpack build could
    // saturate the shared server's CPU/RAM.
    if let Some(limits) = resource_limits(source)? {
        builder_run.extend([
            OsString::from("--cpu-period"),
            OsString::from(BUILD_CPU_PERIOD_US.to_string()),
            OsString::from("--cpu-quota"),
            OsString::from(limits.cpu_quota_us.to_string()),
            OsString::from("--memory"),
            OsString::from(limits.memory_bytes.to_string()),
            OsString::from("--memory-swap"),
            OsString::from(limits.memswap_bytes.to_string()),
        ]);
    } else if let Some((memory, memswap)) =
        default_build_memory_for(state, run_id, source, Some(runtime)).await
    {
        builder_run.extend([
            OsString::from("--memory"),
            OsString::from(memory.to_string()),
            OsString::from("--memory-swap"),
            OsString::from(memswap.to_string()),
        ]);
    }
    builder_run.push(OsString::from(&builder_image));
    // A real `bun install && bun run build` (or equivalent) routinely takes
    // minutes; stream it so the deploy log shows progress instead of going
    // dark until it exits.
    if let Err(error) = stream_podman_step(
        runtime,
        &builder_run,
        state,
        run_id,
        std::time::Duration::from_secs(30 * 60),
        "Remote Railpack image build failed",
    )
    .await
    {
        let _ = super::history::append(state, run_id, "error", &error).await;
        return Err(error);
    }
    runtime
        .podman(&[
            OsString::from("load"),
            OsString::from("--input"),
            OsString::from(format!("{railpack_root}/build/image.tar")),
        ])
        .await
        .map_err(|error| format!("Could not load the remote Railpack image: {error}"))?;
    Ok(())
}

/// `(memory_bytes, memswap_bytes)` for a build whose application sets no limit, read from the
/// server that runs it (`remote`, or this host) and noted in the deploy log. `None` when a limit
/// is configured or the server's memory cannot be read.
async fn default_build_memory_for(
    state: &SharedState,
    run_id: &str,
    source: &crate::dtos::deployment::SourceConfigDto,
    remote: Option<&crate::servers::runtime::ServerRuntime>,
) -> Option<(usize, usize)> {
    if source.build_cpu_cores.is_some() || source.build_memory_mib.is_some() {
        return None;
    }
    let reserved = state.queue_runtime.memory.lock().unwrap().limits(run_id);
    let (memory, memswap) = match reserved {
        Some(limits) => limits,
        None => default_build_memory(&super::queue::memory::read(remote).await?)?,
    };
    let line = default_build_memory_log_line(memory, memswap);
    let _ = super::history::append(state, run_id, "info", &line).await;
    Some((memory, memswap))
}

/// Runs a Podman step through `podman_stream` and appends each stdout/stderr
/// line to the run's history as it arrives, instead of the buffered
/// `podman`/`podman_with_timeout` shape (which collects the whole output and
/// only appends it once the process exits). A Railpack build routinely takes
/// minutes, and the deploy log should show progress during that time rather
/// than go dark until it's done. Mirrors `compose::pull::podman_pull`'s
/// streaming shape.
async fn stream_podman_step(
    runtime: &crate::servers::runtime::ServerRuntime,
    args: &[OsString],
    state: &SharedState,
    run_id: &str,
    budget: std::time::Duration,
    failure_label: &str,
) -> Result<(), String> {
    let mut stream = runtime
        .podman_stream(args)
        .await
        .map_err(|error| format!("{failure_label}: {error}"))?;
    let stdout = stream.take_stdout().ok_or("Missing Podman stdout")?;
    let stderr = stream.take_stderr().ok_or("Missing Podman stderr")?;
    // A stuck builder keeps both pipes open. Bound output draining and exit together.
    let step = async {
        tokio::join!(
            stream_step_output(stdout, state, run_id, false),
            stream_step_output(stderr, state, run_id, true),
            stream.wait(),
        )
    };
    let Ok((_, stderr_tail, status)) = tokio::time::timeout(budget, step).await else {
        stream.kill().await;
        return Err(format!(
            "{failure_label}: timed out after {} minutes",
            budget.as_secs() / 60
        ));
    };
    let status = status.map_err(|error| format!("{failure_label}: {error}"))?;
    if !status.success() {
        let detail = if stderr_tail.is_empty() {
            format!("exit code {}", status.code().unwrap_or(-1))
        } else {
            stderr_tail.join("\n")
        };
        return Err(format!("{failure_label}: {detail}"));
    }
    Ok(())
}

async fn stream_step_output<R: tokio::io::AsyncRead + Unpin>(
    reader: R,
    state: &SharedState,
    run_id: &str,
    keep_tail: bool,
) -> Vec<String> {
    let mut reader = BufReader::new(reader);
    let mut line = Vec::new();
    let mut tail = Vec::new();
    let mut skipping = false;
    loop {
        line.clear();
        // Limit allocations even if the build never prints a newline.
        let mut chunk = (&mut reader).take(super::log_filter::MAX_LOG_LINE_BYTES as u64 + 1);
        match chunk.read_until(b'\n', &mut line).await {
            Ok(0) | Err(_) => return tail,
            Ok(_) => {}
        }
        let skip = skipping;
        skipping = !line.ends_with(b"\n");
        if skip {
            continue;
        }
        let text = String::from_utf8_lossy(&line);
        let message = text.trim_end_matches(['\r', '\n']);
        if message.is_empty() {
            continue;
        }
        let _ = super::history::append(state, run_id, "info", message).await;
        if keep_tail {
            tail.push(super::log_filter::truncate_line(message));
            if tail.len() > 40 {
                tail.remove(0);
            }
        }
    }
}

/// The uploaded-ZIP counterpart of the clone: a fresh workspace with the
/// archive's files. The archive's short hash stands in for the commit, so the
/// run history still says which upload was built.
async fn unpack_upload(
    state: &SharedState,
    application_id: &str,
    run_id: &str,
    repo: &Path,
    pinned: Option<&str>,
) -> Result<(), String> {
    let _ = super::history::append(state, run_id, "info", "Unpacking the uploaded archive").await;
    // A rollback names the upload it wants; a normal deploy builds the latest.
    let archive = match pinned {
        Some(id) => super::source_archive::version_file(state, application_id, id)
            .ok_or("That version's ZIP is no longer kept. Upload it again.")?,
        None => super::source_archive::archive_file(state, application_id),
    };
    let destination = repo.to_path_buf();
    let id = tokio::task::spawn_blocking(move || {
        let _ = std::fs::remove_dir_all(&destination);
        super::source_archive::unpack(&archive, &destination)
    })
    .await
    .map_err(|error| format!("Unpack task failed: {error}"))??;
    let _ =
        super::history::set_commit(state, run_id, &id, "Uploaded ZIP archive", None, None).await;
    let _ = super::history::append(state, run_id, "info", "Archive unpacked").await;
    Ok(())
}

async fn pipeline(state: &SharedState, application_id: &str, run_id: &str) -> Result<(), String> {
    let source = super::source::get(state, application_id)
        .await
        .map_err(|e| e.to_string())?;
    // A rollback seeds `commit_sha` on this run (via `history::pin_commit`)
    // before the pipeline ever starts; a normal deploy leaves it unset until
    // the clone below discovers it. Presence here is exactly "pin to this commit".
    let target_sha = super::history::commit_sha(state, run_id)
        .await
        .map_err(|e| e.to_string())?;
    // Checked before the clone so a build that cannot work fails in seconds.
    let build_server = build_server::prepare(state, application_id, &source).await?;
    let repo = repo_dir(state, application_id);
    if source.source_upload {
        let _ = super::history::append(state, run_id, "info", "Preparing source workspace").await;
        unpack_upload(state, application_id, run_id, &repo, target_sha.as_deref()).await?;
    } else {
        let repository_url = source.git_url.as_deref().unwrap_or_default();
        // `allow_private` carries to the submodule guard: private addresses are
        // tolerated only for an explicitly self-hosted provider, never for an
        // anonymous public clone.
        let (credentials, allow_private): (Option<(String, String)>, bool) =
            if let Some(provider_id) = source.git_provider_id.clone() {
                let (provider_host, allow_private) =
                    git_providers::provider_host_url(state, &provider_id)
                        .await
                        .map_err(|e| e.to_string())?;
                crate::security::ssrf::validate_for_host(
                    repository_url,
                    &provider_host,
                    allow_private,
                )
                .await
                .map_err(|e| e.to_string())?;
                let _ = super::history::append(state, run_id, "info", "Resolving Git credentials")
                    .await;
                // Resolved per deploy: GitHub App installation tokens live one hour, so the clone must
                // use a token minted now rather than anything persisted on the provider row.
                let resolved = git_providers::resolve_credentials(state, &provider_id)
                    .await
                    .map_err(|e| e.to_string())?;
                (Some((resolved.username, resolved.secret)), allow_private)
            } else {
                // No saved provider: anonymous public clone, or credentials the user
                // embedded in the pasted URL and that were saved (encrypted) at source-save time.
                crate::security::ssrf::validate_public_url(repository_url)
                    .await
                    .map_err(|e| e.to_string())?;
                let credentials = git_providers::application_git_credentials(state, application_id)
                    .await
                    .map_err(|e| e.to_string())?;
                (credentials, false)
            };
        let _ =
            super::history::append(state, run_id, "info", "Preparing repository workspace").await;
        let _ = super::history::append(state, run_id, "info", "Cloning repository").await;
        // Clone (fresh directory every deploy).
        // Ensure complete cleanup - retry removal if files are temporarily locked (macOS).
        for attempt in 0..5 {
            if !repo.exists() {
                break;
            }
            match std::fs::remove_dir_all(&repo) {
                Ok(()) => break,
                Err(_) if attempt < 4 => std::thread::sleep(std::time::Duration::from_millis(200)),
                Err(e) => return Err(format!("Could not clean repo directory: {e}")),
            }
        }
        // Do NOT pre-create the directory - let git2's clone handle all .git structure creation.
        // Pre-creating can cause race conditions on macOS where git2 tries to write lock files
        // before its internal directory setup completes.
        {
            let url = source.git_url.clone().unwrap();
            let branch = source.git_branch.clone().unwrap();
            let destination = repo.clone();
            let clone_credentials = credentials.clone();
            let clone_target_sha = target_sha.clone();
            let (progress_tx, progress_rx) = std::sync::mpsc::channel();
            let mut clone_task = tokio::task::spawn_blocking(move || {
                clone_repo(
                    &url,
                    &branch,
                    clone_target_sha.as_deref(),
                    clone_credentials
                        .as_ref()
                        .map(|(u, p)| (u.as_str(), p.as_str())),
                    &destination,
                    Some(progress_tx),
                    allow_private,
                )
            });
            let mut progress_tick = tokio::time::interval(std::time::Duration::from_millis(250));
            let clone_result = loop {
                tokio::select! {
                    result = &mut clone_task => break result.map_err(|e| format!("Clone task failed: {e}"))?,
                    _ = progress_tick.tick() => {
                        while let Ok(message) = progress_rx.try_recv() {
                            let _ = super::history::append(state, run_id, "info", &message).await;
                        }
                    }
                }
            };
            while let Ok(message) = progress_rx.try_recv() {
                let _ = super::history::append(state, run_id, "info", &message).await;
            }
            let (commit_sha, commit_message, commit_author_name, commit_author_email) =
                clone_result.map_err(|e| {
                    format!(
                        "Could not clone {}: {e}",
                        source.git_url.as_deref().unwrap_or_default()
                    )
                })?;
            let _ = super::history::set_commit(
                state,
                run_id,
                &commit_sha,
                &commit_message,
                commit_author_name.as_deref(),
                commit_author_email.as_deref(),
            )
            .await;
            let _ = super::history::append(state, run_id, "info", "Repository cloned successfully")
                .await;
        }
    }

    if matches!(
        source.build_method.as_str(),
        "docker" | "railpack" | "compose"
    ) {
        let line = resource_log_line(&source);
        let _ = super::history::append(state, run_id, "info", &line).await;
    }

    // Compose builds inside `up --build`, so its next step is the start itself.
    super::history::step(
        state,
        if source.build_method == "compose" {
            "start"
        } else {
            "build"
        },
    )
    .await;
    if let Some((target, builder)) = build_server {
        return build_server::run(
            state,
            application_id,
            run_id,
            &source,
            &repo,
            target,
            builder,
        )
        .await;
    }
    let runtime = crate::servers::runtime::ServerRuntime::for_application(state, application_id)
        .await
        .map_err(|error| error.to_string())?;
    if runtime.is_remote() {
        return match source.build_method.as_str() {
            "docker" => {
                remote_docker_build(state, application_id, run_id, &source, &repo, &runtime)
                    .await?;
                super::rollout::deploy_image(
                    state,
                    application_id,
                    &source,
                    &image_tag(application_id),
                    &runtime,
                )
                .await
            }
            "compose" => {
                let _ = super::history::append(
                    state,
                    run_id,
                    "info",
                    "Starting Podman Compose services on the selected server",
                )
                .await;
                let _ = super::history::set_status(state, run_id, "deploying").await;
                compose::run(state, application_id, &source, &repo).await
            }
            "railpack" => {
                if !super::managed_volumes::runtime_mounts(state, application_id)
                    .await
                    .map_err(|error| error.to_string())?
                    .is_empty()
                {
                    return Err("Managed-volume mounts for remote Railpack deployments are not ready yet; detach them before deploying this application".into());
                }
                remote_railpack_build(state, application_id, run_id, &source, &repo, &runtime)
                    .await?;
                super::rollout::deploy_image(
                    state,
                    application_id,
                    &source,
                    &image_tag(application_id),
                    &runtime,
                )
                .await
            }
            _ => Err("Unsupported build method".into()),
        };
    }

    match source.build_method.as_str() {
        "compose" => {
            let _ =
                super::history::append(state, run_id, "info", "Starting Docker Compose services")
                    .await;
            let _ = super::history::set_status(state, run_id, "deploying").await;
            return compose::run(state, application_id, &source, &repo).await;
        }
        "railpack" => {
            if runtime.is_freebsd() {
                return Err(crate::servers::freebsd::RAILPACK_UNSUPPORTED.into());
            }
            let _ =
                super::history::append(state, run_id, "info", "Starting Railpack builder").await;
            let _ = super::history::append(
                state,
                run_id,
                "info",
                "Railpack will detect the application stack and generate a build plan",
            )
            .await;
            return railpack::run(state, application_id, run_id, &source).await;
        }
        "docker" => {}
        _ => return Err("Unsupported build method".into()),
    }

    let _ = super::history::append(state, run_id, "info", "Building Docker image").await;
    // Dockerfile must exist at the configured path.
    let dockerfile_path = source.dockerfile_path.clone().unwrap();
    let dockerfile = repo.join(&dockerfile_path);
    if !dockerfile.is_file() {
        return Err(format!(
            "No Dockerfile found at {dockerfile_path} in the repository"
        ));
    }
    if runtime.is_freebsd() {
        warn_freebsd_base_images(state, run_id, &dockerfile).await;
    }

    // Build the image, keeping the tail of the log for error reporting.
    let podman =
        Podman::new(&state.podman_socket).map_err(|e| format!("Invalid Podman socket: {e}"))?;
    let build_args = decrypted_environment(state, application_id, "build")
        .await
        .map_err(|e| e.to_string())?;
    let mut options = containerfile::options(
        &repo,
        &dockerfile_path,
        image_tag(application_id),
        build_args,
    );
    if let Some(limits) = resource_limits(&source)? {
        options = options
            .cpu_period(BUILD_CPU_PERIOD_US)
            .cpu_quota(limits.cpu_quota_us)
            .memory(limits.memory_bytes)
            // Podman interprets this as memory plus swap. The user can extend
            // it past RAM via `build_swap_mib`; otherwise it equals `memory`.
            .memswap(limits.memswap_bytes);
    } else if let Some((memory, memswap)) =
        default_build_memory_for(state, run_id, &source, None).await
    {
        options = options.memory(memory).memswap(memswap);
    }
    let options = options.build();
    let mut last_line = String::new();
    let stream_result = tokio::time::timeout(std::time::Duration::from_secs(30 * 60), async {
        let mut build = containerfile::build(&state.podman_socket, &options)
            .await
            .map_err(|e| format!("Could not start image build: {e}"))?;
        while let Some(chunk) = build.next().await {
            let chunk = chunk.map_err(|e| format!("Image build failed: {last_line}: {e}"))?;
            for line in chunk.lines().filter(|line| !line.is_empty()) {
                last_line = super::log_filter::truncate_line(line);
                tracing::info!("[build {application_id}] {last_line}");
                let _ = super::history::append(state, run_id, "info", &last_line).await;
            }
        }
        if last_line.is_empty() {
            return Err("Podman returned no build output".into());
        }
        Ok::<(), String>(())
    })
    .await;
    match stream_result {
        Ok(inner) => inner?,
        Err(_) => return Err("Image build timed out after 30 minutes".to_string()),
    }

    // Verify the tag before starting the candidate.
    podman
        .images()
        .get(&image_tag(application_id))
        .inspect()
        .await
        .map_err(|e| format!("Image build failed: {last_line}: {e}"))?;

    let _ = super::history::set_status(state, run_id, "deploying").await;

    super::rollout::deploy_image(
        state,
        application_id,
        &source,
        &image_tag(application_id),
        &runtime,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::{clone_repo, pull_lfs_if_needed, railpack_container_context, vet_submodule_url};

    /// Clones from a local port and returns the error and the progress lines.
    fn failed_clone(port: u16) -> (String, Vec<String>) {
        let destination = std::env::temp_dir().join(format!("litepod-clone-{port}"));
        let url = format!("http://127.0.0.1:{port}/acme/app.git");
        let (tx, rx) = std::sync::mpsc::channel();
        let error = clone_repo(&url, "main", None, None, &destination, Some(tx), true).unwrap_err();
        let _ = std::fs::remove_dir_all(destination);
        (error, rx.try_iter().collect())
    }

    #[test]
    fn clone_tries_again_when_the_host_does_not_accept_the_connection() {
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = free.local_addr().unwrap().port();
        drop(free);
        let (error, progress) = failed_clone(port);
        assert!(
            error.starts_with("failed to connect to 127.0.0.1"),
            "{error}"
        );
        assert_eq!(
            progress,
            [
                "Could not connect to 127.0.0.1, trying again (2/3)",
                "Could not connect to 127.0.0.1, trying again (3/3)",
            ]
        );
    }

    #[test]
    fn clone_does_not_repeat_an_answer_from_the_host() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let _ = stream.read(&mut [0; 4096]);
                let _ = stream.write_all(
                    b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
                );
            }
        });
        assert_eq!(failed_clone(port).1, Vec::<String>::new());
    }

    #[test]
    fn submodule_credentials_cross_a_host_boundary_only_when_hosts_match() {
        // Literal public IPs so the test needs no DNS. Same host → creds follow.
        assert_eq!(
            vet_submodule_url("https://93.184.216.34/acme/lib.git", "93.184.216.34", false),
            Ok(true)
        );
        // A third-party host an attacker put in .gitmodules → no token sent.
        assert_eq!(
            vet_submodule_url("https://93.184.216.34/collect", "example.org", false),
            Ok(false)
        );
        // Relative submodule resolves against the parent's remote → same host.
        assert_eq!(
            vet_submodule_url("../sibling.git", "example.org", false),
            Ok(true)
        );
        // scp/ssh-style carries no HTTP token.
        assert_eq!(
            vet_submodule_url("git@github.com:acme/lib.git", "github.com", false),
            Ok(false)
        );
    }

    #[test]
    fn submodule_pointing_at_an_internal_address_is_refused() {
        // Literal private/link-local IPs resolve to themselves (no DNS needed).
        assert!(
            vet_submodule_url(
                "http://169.254.169.254/latest/meta-data",
                "github.com",
                false
            )
            .is_err()
        );
        assert!(vet_submodule_url("http://127.0.0.1/x", "github.com", false).is_err());
        // Allowed when the provider is explicitly self-hosted.
        assert_eq!(
            vet_submodule_url("http://127.0.0.1/x", "127.0.0.1", true),
            Ok(true)
        );
    }

    #[test]
    fn lfs_pull_is_a_no_op_without_a_gitattributes_lfs_filter() {
        let dir = std::env::temp_dir().join(format!("litepod-lfs-test-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let result = pull_lfs_if_needed(&dir, None);
        std::fs::remove_dir_all(&dir).ok();
        assert!(result.is_ok());
    }

    #[test]
    fn lfs_pull_is_skipped_when_gitattributes_has_no_lfs_filter() {
        let dir = std::env::temp_dir().join(format!("litepod-lfs-test-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(".gitattributes"), "* text=auto\n").unwrap();
        let result = pull_lfs_if_needed(&dir, None);
        std::fs::remove_dir_all(&dir).ok();
        assert!(result.is_ok());
    }

    #[test]
    fn remote_railpack_context_is_confined_to_uploaded_source() {
        assert_eq!(
            railpack_container_context(".").unwrap(),
            "/workspace/source"
        );
        assert_eq!(
            railpack_container_context("services/gitea").unwrap(),
            "/workspace/source/services/gitea"
        );
        assert!(railpack_container_context("../outside").is_err());
        assert!(railpack_container_context("/etc").is_err());
    }

    #[tokio::test]
    async fn oversized_build_line_is_bounded_and_the_next_error_survives() {
        let (state, db) = crate::testing::test_state().await;
        let input = format!("{}\nactual error\n", "x".repeat(1024 * 1024));
        let tail = super::stream_step_output(input.as_bytes(), &state, "test", true).await;
        state.queue_runtime.log_buffers.close("test").await;
        state.db.close().await;
        std::fs::remove_file(db).unwrap();
        assert_eq!(tail.len(), 2);
        assert!(tail[0].ends_with("[log line truncated]"));
        assert_eq!(tail[1], "actual error");
    }
}
