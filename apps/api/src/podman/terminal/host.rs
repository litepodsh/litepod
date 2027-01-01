use axum::extract::ws::{Message, WebSocket};
use axum::{
    Router,
    extract::{Path, Query, State, WebSocketUpgrade},
    routing::get,
};
use futures_util::SinkExt;
use serde::Deserialize;

use super::host_session::{self, Owner};

/// Login shell for the browser PTY, as a bare name (`bash`, `sh`, `fish`, `nu`, `zsh`, `pwsh`).
/// `SshExecutor::resolve_shell` maps it to the absolute path we actually run, so
/// the request never carries a path and there is nothing to inject through it.
#[derive(Debug, Deserialize)]
pub struct HostTerminalQuery {
    #[serde(default = "default_shell")]
    shell: String,
    /// Session id to reattach to after a dropped socket, instead of a new shell.
    resume: Option<String>,
    /// Bytes of output the client already has, so a reattach replays only the rest.
    offset: Option<u64>,
}

fn default_shell() -> String {
    "bash".into()
}

use crate::{
    dtos::response::AppError,
    security::authz::extract::{RequireOrg, perm},
    servers::{
        model::{ServerState, SshTarget},
        repository,
        ssh::SshExecutor,
        terminal,
    },
    state::state::SharedState,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TerminalKind {
    Local,
    Ssh,
}

struct TerminalLaunch {
    argv: Vec<std::ffi::OsString>,
    secret_files: Vec<crate::servers::ssh::SecretFile>,
    /// Extra env applied to the spawned process. Empty for the SSH paths (ssh
    /// carries the remote env); the direct dev PTY uses it to pin `TERM`.
    env: Vec<(String, String)>,
}

#[derive(Debug, PartialEq, Eq)]
struct LocalSshConfig {
    target: SshTarget,
    private_key: String,
    fingerprint: String,
    known_hosts: String,
}

impl LocalSshConfig {
    fn new(
        host: String,
        port: u16,
        user: String,
        private_key: String,
        fingerprint: String,
        known_hosts: String,
        allow_root: bool,
    ) -> Result<Self, AppError> {
        if user.trim().is_empty()
            || (user.trim() == "root" && !allow_root)
            || private_key.trim().is_empty()
            || fingerprint.trim().is_empty()
            || known_hosts.trim().is_empty()
        {
            return Err(Self::not_configured());
        }
        Ok(Self {
            target: SshTarget::parse(&host, port, &user)?,
            private_key,
            fingerprint,
            known_hosts,
        })
    }

    fn not_configured() -> AppError {
        AppError::ValidationError("Host console SSH is not configured for this installation; rerun or repair the litepod installer".into())
    }

    fn load() -> Result<Self, AppError> {
        let missing = Self::not_configured;
        let host = std::env::var("LITEPOD_LOCAL_SSH_HOST").map_err(|_| missing())?;
        let port = std::env::var("LITEPOD_LOCAL_SSH_PORT")
            .map_err(|_| missing())?
            .parse::<u16>()
            .map_err(|_| missing())?;
        let user = std::env::var("LITEPOD_LOCAL_SSH_USER").map_err(|_| missing())?;
        let private_key_path =
            std::env::var("LITEPOD_LOCAL_SSH_KEY_FILE").map_err(|_| missing())?;
        let known_hosts_path =
            std::env::var("LITEPOD_LOCAL_SSH_KNOWN_HOSTS_FILE").map_err(|_| missing())?;
        let fingerprint = std::env::var("LITEPOD_LOCAL_SSH_FINGERPRINT").map_err(|_| missing())?;
        let private_key = std::fs::read_to_string(private_key_path).map_err(|_| missing())?;
        let known_hosts = std::fs::read_to_string(known_hosts_path).map_err(|_| missing())?;
        let allow_root = std::env::var("LITEPOD_ALLOW_ROOT_CONSOLE").as_deref() == Ok("true");
        Self::new(
            host,
            port,
            user,
            private_key,
            fingerprint,
            known_hosts,
            allow_root,
        )
    }
}

/// `server` with the installer's host SSH identity filled in, so the local
/// server can run the same SSH maintenance commands as a remote one.
pub(crate) fn with_local_ssh(
    mut server: repository::ServerRecord,
) -> Result<repository::ServerRecord, AppError> {
    let config = LocalSshConfig::load()?;
    server.private_key_encrypted = Some(
        crate::utils::security::encrypt_data(
            &config.private_key,
            &crate::utils::security::get_encryption_key(),
        )
        .map_err(|_| AppError::InternalError("Could not prepare host SSH identity".into()))?,
    );
    server.ssh_host = Some(config.target.host);
    server.ssh_port = Some(config.target.port);
    server.ssh_user = Some(config.target.user);
    server.host_key_fingerprint = Some(config.fingerprint);
    server.host_key_known_hosts = Some(config.known_hosts.trim().to_string());
    Ok(server)
}

fn authorize_terminal(
    is_sysadmin: bool,
    server_kind: &str,
    server_state: ServerState,
) -> Result<TerminalKind, AppError> {
    if server_state != ServerState::Ready {
        return Err(AppError::ValidationError(
            "Console requires a ready server".into(),
        ));
    }
    match server_kind {
        "local" if is_sysadmin => Ok(TerminalKind::Local),
        "local" => Err(AppError::InsufficientPermissions),
        "ssh" => Ok(TerminalKind::Ssh),
        _ => Err(AppError::ValidationError(
            "Console is unavailable for this server".into(),
        )),
    }
}

pub fn routes() -> Router<SharedState> {
    Router::new().route(
        "/api/v1/organizations/{organization_id}/servers/{server_id}/terminal/ws",
        get(handler),
    )
}

pub async fn handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerTerminal>,
    Path((_organization_id, server_id)): Path<(String, String)>,
    Query(query): Query<HostTerminalQuery>,
    headers: axum::http::HeaderMap,
    ws: WebSocketUpgrade,
) -> Result<axum::response::Response, AppError> {
    // A cross-site page can open this WebSocket and ride the admin's session
    // cookie (WebSockets are not CORS-gated), so the Origin must be one of the
    // allowed UI origins before any shell is prepared.
    if !crate::security::middleware::csrf::websocket_origin_allowed(&state, &headers).await {
        tracing::warn!(server = %server_id, "terminal: rejected cross-origin WebSocket upgrade");
        return Err(AppError::InsufficientPermissions);
    }
    let server = repository::get_for_server_route(&state, &server_id, &org.organization_id)
        .await?
        .ok_or(AppError::ResourceNotFound)?;
    let terminal_kind = authorize_terminal(org.user.is_sysadmin, &server.kind, server.state)?;
    let owner = Owner {
        organization_id: org.organization_id.clone(),
        server_id: server.id.clone(),
        user_id: org.user.user_id.clone(),
    };
    if let Some(id) = query.resume.as_deref() {
        let session = host_session::find(id, &owner);
        tracing::info!(server = %server_id, session = %id, found = session.is_some(), "terminal: resuming server console");
        let offset = query.offset;
        return Ok(ws.on_upgrade(move |mut ws| async move {
            match session {
                Some(session) => host_session::serve(ws, session, offset).await,
                None => {
                    let _ = ws.send(host_session::session_ended()).await;
                    let _ = ws.close().await;
                }
            }
        }));
    }
    tracing::info!(
        server = %server_id,
        kind = ?terminal_kind,
        shell = %query.shell,
        user = %org.user.email,
        "terminal: opening server console"
    );
    let launch = match build_launch(terminal_kind, &server, &query.shell).await {
        Ok(launch) => launch,
        Err(error) => {
            tracing::error!(
                server = %server_id,
                kind = ?terminal_kind,
                shell = %query.shell,
                error = %error,
                "terminal: could not prepare launch (websocket will not upgrade)"
            );
            return Err(error);
        }
    };
    let session = match terminal::start_session(&state, &org.organization_id, &server.id, &org.user)
        .await
    {
        Ok(session) => session,
        Err(error) => {
            tracing::error!(server = %server_id, error = %error, "terminal: start_session failed");
            return Err(error);
        }
    };
    terminal::record_connection_event(
        &state,
        &org.organization_id,
        &org.user,
        &server,
        "server.terminal_opened",
    )
    .await;
    Ok(ws.on_upgrade(move |ws| bridge(ws, state, session, owner, launch)))
}

/// Resolves the SSH argv for either the host console or a remote server. Kept
/// separate from `handler` so every failure path is logged with the step that
/// produced it instead of vanishing into a bare `?`.
async fn build_launch(
    kind: TerminalKind,
    server: &repository::ServerRecord,
    shell: &str,
) -> Result<TerminalLaunch, AppError> {
    match kind {
        TerminalKind::Local => {
            let config = match LocalSshConfig::load() {
                Ok(config) => config,
                Err(error) => {
                    // Dev fallback: with no installer-provisioned host-SSH identity
                    // (`LITEPOD_LOCAL_SSH_*`), a debug build opens a PTY directly
                    // as the API process user — no SSH hop, no isolation. Release
                    // builds hard-fail and tell the operator to run the installer.
                    if cfg!(debug_assertions) {
                        let shell_path = SshExecutor::resolve_local_shell(shell)?;
                        tracing::warn!(
                            shell = ?shell_path,
                            reason = %error,
                            "terminal: host console SSH not configured — DEBUG fallback to a \
                             direct local PTY as the API user (no SSH isolation; not for production)"
                        );
                        // Login + interactive so the dev gets their real shell:
                        // /etc/profile, ~/.bash_profile, ~/.bashrc (env vars,
                        // aliases, prompt, atuin, brew, …) all load, same as a
                        // normal terminal on this host.
                        let argv: Vec<std::ffi::OsString> =
                            vec![shell_path.into(), "-l".into(), "-i".into()];
                        return Ok(TerminalLaunch {
                            argv,
                            secret_files: vec![],
                            // xterm.js speaks xterm, not whatever TERM the API
                            // inherited from its own launching terminal (e.g. foot).
                            env: vec![("TERM".into(), "xterm-256color".into())],
                        });
                    }
                    tracing::error!(error = %error, "terminal: LocalSshConfig::load failed");
                    return Err(error);
                }
            };
            let encrypted_private_key = crate::utils::security::encrypt_data(
                &config.private_key,
                &crate::utils::security::get_encryption_key(),
            )
            .map_err(|_| {
                AppError::InternalError("Could not prepare host console SSH identity".into())
            })?;
            let (argv, key, hosts) = SshExecutor::interactive_shell_argv(
                &config.target,
                &encrypted_private_key,
                &config.fingerprint,
                Some(config.known_hosts.trim()),
                shell,
            )
            .await
            .inspect_err(|error| {
                tracing::error!(error = %error, "terminal: interactive_shell_argv (local) failed");
            })?;
            Ok(TerminalLaunch {
                argv,
                secret_files: vec![key, hosts],
                env: vec![],
            })
        }
        TerminalKind::Ssh => {
            let target = crate::servers::setup::target(server)?;
            let (argv, key, hosts) = SshExecutor::interactive_shell_argv(
                &target,
                server.private_key_encrypted.as_deref().ok_or_else(|| {
                    AppError::InternalError("Remote server SSH credential is unavailable".into())
                })?,
                server.host_key_fingerprint.as_deref().ok_or_else(|| {
                    AppError::ValidationError("Remote server SSH host key is not confirmed".into())
                })?,
                server.host_key_known_hosts.as_deref(),
                shell,
            )
            .await
            .inspect_err(|error| {
                tracing::error!(error = %error, "terminal: interactive_shell_argv (ssh) failed");
            })?;
            Ok(TerminalLaunch {
                argv,
                secret_files: vec![key, hosts],
                env: vec![],
            })
        }
    }
}

async fn bridge(
    mut ws: WebSocket,
    state: SharedState,
    session: String,
    owner: Owner,
    launch: TerminalLaunch,
) {
    let TerminalLaunch {
        argv,
        secret_files,
        env,
    } = launch;

    // The full argv is only the ssh binary, its flags, the pinned-key/known-hosts
    // temp paths, the target, and the login shell — no secrets — so logging it is
    // what makes "connection closed" debuggable.
    let command_line = argv
        .iter()
        .map(|part| part.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(" ");
    tracing::info!(session = %session, command = %command_line, "terminal: spawning PTY");

    match host_session::spawn(
        state.clone(),
        session.clone(),
        owner,
        argv,
        env,
        secret_files,
    )
    .await
    {
        Ok(live) => host_session::serve(ws, live, None).await,
        Err(reason) => {
            tracing::error!(session = %session, reason = %reason, "terminal: could not start PTY");
            let _ = ws
                .send(Message::Binary(
                    format!("\r\n[litepod] terminal failed to start: {reason}\r\n")
                        .into_bytes()
                        .into(),
                ))
                .await;
            let _ = ws.close().await;
            terminal::finish_session(&state, &session, "failed", Some(&reason)).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{LocalSshConfig, TerminalKind, authorize_terminal};
    use crate::{dtos::response::AppError, servers::model::ServerState};

    #[test]
    fn local_console_requires_sysadmin_and_ready_local_server() {
        assert_eq!(
            authorize_terminal(true, "local", ServerState::Ready).unwrap(),
            TerminalKind::Local,
        );
        assert!(matches!(
            authorize_terminal(false, "local", ServerState::Ready),
            Err(AppError::InsufficientPermissions)
        ));
        assert!(authorize_terminal(true, "local", ServerState::Offline).is_err());
    }

    #[test]
    fn remote_console_keeps_existing_ready_ssh_policy() {
        assert_eq!(
            authorize_terminal(false, "ssh", ServerState::Ready).unwrap(),
            TerminalKind::Ssh,
        );
        assert_eq!(
            authorize_terminal(false, "ssh", ServerState::Ready).unwrap(),
            TerminalKind::Ssh,
        );
        assert!(authorize_terminal(true, "ssh", ServerState::Offline).is_err());
    }

    #[test]
    fn local_ssh_configuration_requires_explicit_root_and_key_material() {
        let config = |user: &str, key: &str, allow_root: bool| {
            LocalSshConfig::new(
                "host.containers.internal".into(),
                22,
                user.into(),
                key.into(),
                "SHA256:pinned".into(),
                "host.containers.internal ssh-ed25519 AAAA".into(),
                allow_root,
            )
        };
        assert!(config("root", "private", false).is_err());
        assert!(config("root", "private", true).is_ok());
        assert!(config("root", "", true).is_err());
        assert!(config("installer", "", false).is_err());
        assert_eq!(
            config("installer", "private", false).unwrap().target.user,
            "installer"
        );
    }
}
