use axum::{
    Extension, Json,
    extract::{Path, State},
    response::IntoResponse,
};
use serde_json::from_str;
use std::sync::LazyLock;
use uuid::Uuid;

use crate::security::authz::extract::{RequireOrg, perm};
use crate::security::middleware::org_scope::OrgScope;
use crate::{
    dtos::{
        response::{AppError, accepted, created, ok},
        server::{
            CapacityDto, ConfirmHostKeyRequest, CreateServerRequest, RemoteServerCapacityDto,
            RenameServerRequest, ServerAssignedApplicationDto, ServerDto, ServerErrorDto,
            ServerFactsDto, ServerGeoDto, ServerJobDto, ServerMaintenanceResultDto,
            ServerPreflightDto, ServerPublicKeyDto, ServerRegistrationDto, ServerSummaryDto,
            ServerTestDeployDto,
        },
    },
    security::middleware::auth::AuthUser,
    servers::{
        geoip::{self, ServerGeo, Unlocated},
        model::{IngressMode, PodmanMode, ServerState, SshTarget},
        repository::{self, ServerJobRecord, ServerRecord},
        setup::{self, ServerFacts},
        ssh::{SshExecutor, validate_imported_private_key},
        terminal::record_connection_event,
    },
    state::state::SharedState,
    utils::security::{encrypt_data, get_encryption_key},
};

#[cfg(any(target_os = "linux", test))]
fn memory_bytes_from_meminfo(meminfo: &str) -> Option<u64> {
    meminfo
        .lines()
        .find_map(|line| line.strip_prefix("MemTotal:"))?
        .split_whitespace()
        .next()?
        .parse::<u64>()
        .ok()?
        .checked_mul(1024)
}

#[cfg(target_os = "linux")]
fn local_memory_bytes() -> Option<u64> {
    memory_bytes_from_meminfo(&std::fs::read_to_string("/proc/meminfo").ok()?)
}

#[cfg(any(target_os = "macos", target_os = "freebsd", target_os = "openbsd"))]
fn local_memory_bytes() -> Option<u64> {
    let key = if cfg!(target_os = "macos") {
        "hw.memsize"
    } else {
        "hw.physmem"
    };
    std::process::Command::new("sysctl")
        .args(["-n", key])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .and_then(|bytes| bytes.trim().parse().ok())
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "freebsd",
    target_os = "openbsd"
)))]
fn local_memory_bytes() -> Option<u64> {
    None
}

// Optional host snapshot. Never mount the administrative Incus socket here.
fn incus_snapshot(path: &str) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    if file
        .metadata()
        .ok()?
        .modified()
        .ok()?
        .elapsed()
        .ok()?
        .as_secs()
        > 120
    {
        return None;
    }
    let mut data = String::new();
    use std::io::Read;
    file.take(65).read_to_string(&mut data).ok()?;
    let version = data.trim();
    (data.len() <= 64
        && version.starts_with(|c: char| c.is_ascii_digit())
        && version
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-+".contains(&c)))
    .then(|| version.to_owned())
}

fn visible_iommu_groups(path: &str) -> Option<usize> {
    let mut count = 0;
    for entry in std::fs::read_dir(path).ok()? {
        if entry.ok()?.file_name().to_str()?.parse::<u32>().is_ok() {
            count += 1;
        }
    }
    Some(count)
}

fn cpu_topology(info: &str) -> (Option<usize>, Option<usize>) {
    let mut cores = std::collections::HashSet::new();
    let mut threads = 0;
    let mut complete = true;
    for block in info.split("\n\n") {
        let mut socket = None;
        let mut core = None;
        let mut processor = false;
        for (key, value) in block.lines().filter_map(|line| line.split_once(':')) {
            match key.trim() {
                "processor" => processor = value.trim().parse::<u32>().is_ok(),
                "physical id" => socket = value.trim().parse::<u32>().ok(),
                "core id" => core = value.trim().parse::<u32>().ok(),
                _ => {}
            }
        }
        if !processor {
            continue;
        }
        threads += 1;
        if let (Some(socket), Some(core)) = (socket, core) {
            cores.insert((socket, core));
        } else {
            complete = false;
        }
    }
    (
        (complete && threads > 0).then_some(cores.len()),
        (threads > 0).then_some(threads),
    )
}

fn cpu_identity(info: &str) -> (Option<String>, Option<&'static str>) {
    let mut model = None;
    let mut extension = None;
    for line in info.lines().take_while(|line| !line.is_empty()) {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        match key.trim() {
            "model name" if !value.trim().is_empty() => model = Some(value.trim().to_owned()),
            "flags" => {
                extension = value.split_whitespace().find_map(|flag| match flag {
                    "svm" => Some("AMD-V"),
                    "vmx" => Some("Intel VT-x"),
                    _ => None,
                });
            }
            _ => {}
        }
    }
    (model, extension)
}

fn dto_with_count(
    state: &SharedState,
    server: ServerRecord,
    assigned_application_count: u64,
) -> ServerDto {
    let is_local = server.kind == "local";
    let mut facts = from_str::<ServerFacts>(&server.facts_json).unwrap_or_default();
    if is_local {
        facts.cpu_cores = std::thread::available_parallelism()
            .ok()
            .map(|count| count.get() as f64);
        facts.memory_bytes = local_memory_bytes();
    }
    let local_linux = is_local && !state.is_cloud && cfg!(target_os = "linux");
    let info = if local_linux {
        std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default()
    } else {
        String::new()
    };
    let (cpu_model, cpu_virtualization) = cpu_identity(&info);
    let (cpu_physical_cores, cpu_threads) = cpu_topology(&info);
    let helper = crate::dtos::server::helper_dto(server.ingress_mode, &server.kind, &facts);
    ServerDto {
        id: server.id,
        kind: server.kind,
        // On cloud the local server is the control plane host; the stock name would mislead.
        name: if is_local && state.is_cloud && server.name == "Local server" {
            "Cloud server".into()
        } else {
            server.name
        },
        ingress_mode: server.ingress_mode,
        podman_mode: server.podman_mode,
        state: server.state,
        public_address: if is_local {
            Some(state.public_ip.clone())
        } else {
            server.public_address
        },
        facts: ServerFactsDto {
            helper,
            swap_recommended: setup::swap_recommended(&facts),
            os: facts.os,
            version: facts.version,
            architecture: facts.architecture,
            cpu_model,
            cpu_physical_cores,
            cpu_threads,
            cpu_virtualization,
            incus_version: local_linux
                .then(|| incus_snapshot("/run/litepod-host/incus-version"))
                .flatten(),
            kvm_access: local_linux.then(|| {
                std::fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open("/dev/kvm")
                    .is_ok()
            }),
            iommu_groups: if local_linux {
                visible_iommu_groups("/sys/kernel/iommu_groups")
            } else {
                None
            },
            podman_version: facts.podman_version,
            caddy_version: facts.caddy_version,
            swap_bytes: facts.swap_bytes,
            capacity: CapacityDto {
                cpu_cores: facts.cpu_cores,
                memory_bytes: facts.memory_bytes,
                disk_free_bytes: facts.disk_free_bytes,
            },
        },
        last_error: server
            .last_error_code
            .zip(server.last_error_message)
            .map(|(code, message)| ServerErrorDto { code, message }),
        assigned_application_count,
        reverse_ssh: server.reverse_ssh,
        require_pq_kex: server.require_pq_kex,
        ssh_kex_post_quantum: facts
            .ssh_kex
            .as_deref()
            .map(crate::servers::ssh::post_quantum_kex),
        ssh_kex: facts.ssh_kex,
        ssh_key_algorithm: facts.ssh_key_algorithm,
        ssh_host: if server.reverse_ssh {
            None
        } else {
            server.ssh_host
        },
        ssh_port: if server.reverse_ssh {
            None
        } else {
            server.ssh_port
        },
        ssh_user: server.ssh_user,
        host_key_fingerprint: server.host_key_fingerprint,
        organization_id: server.organization_id,
        role: server.role,
        vulnerabilities: None,
    }
}

async fn dto(state: &SharedState, server: ServerRecord) -> Result<ServerDto, AppError> {
    let count = repository::count_assigned_applications(state, &server.id).await?;
    Ok(dto_with_count(state, server, count))
}

fn job_dto(job: ServerJobRecord) -> ServerJobDto {
    ServerJobDto {
        id: job.id,
        server_id: job.server_id,
        kind: job.kind,
        status: job.status,
        phase: job.phase,
        log: job.log,
        error: job
            .error_code
            .zip(job.error_message)
            .map(|(code, message)| ServerErrorDto { code, message }),
        created_at: job.created_at,
        started_at: job.started_at,
        finished_at: job.finished_at,
    }
}

fn summary(server: ServerRecord) -> ServerSummaryDto {
    let facts = from_str::<ServerFacts>(&server.facts_json).unwrap_or_default();
    crate::dtos::server::server_summary(&server, &facts)
}

pub async fn list_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerRead>,
) -> Result<impl IntoResponse, AppError> {
    let include_local = org.user.is_sysadmin;
    let organization_id = org.organization_id;
    let counts = repository::assigned_counts(&state).await?;
    let mut vulnerabilities = crate::servers::vulnerabilities::summaries(&state).await?;
    let servers = repository::list_for_organization(&state, &organization_id, include_local)
        .await?
        .into_iter()
        .map(|server| {
            let count = counts.get(&server.id).copied().unwrap_or(0);
            let summary = vulnerabilities.remove(&server.id);
            ServerDto {
                vulnerabilities: summary,
                ..dto_with_count(&state, server, count)
            }
        })
        .collect::<Vec<_>>();
    Ok(ok(servers))
}

pub async fn get_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerRead>,
    // The extractor covers `organization_id`.
    Path((_, server_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, AppError> {
    let organization_id = org.organization_id;
    Ok(ok(dto(
        &state,
        repository::get_for_server_route(&state, &server_id, &organization_id)
            .await?
            .ok_or(AppError::ResourceNotFound)?,
    )
    .await?))
}

pub async fn tunnel_command_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerManage>,
    Path((_, server_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, AppError> {
    let server = repository::get_for_server_route(&state, &server_id, &org.organization_id)
        .await?
        .ok_or(AppError::ResourceNotFound)?;
    let command = crate::servers::reverse_ssh::command(&state, &server).await?;
    Ok((
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        ok(command),
    ))
}

/// Recomputes the public key so a sysadmin can install it on the host after the one-time
/// registration response is gone. The private key never leaves the API.
pub async fn public_key_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerManage>,
    // The extractor covers `organization_id`.
    Path((_, server_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, AppError> {
    let organization_id = org.organization_id;
    let server = repository::get_for_server_route(&state, &server_id, &organization_id)
        .await?
        .ok_or(AppError::ResourceNotFound)?;
    if server.kind != "ssh" {
        return Err(AppError::ValidationError(
            "The local server has no SSH key".into(),
        ));
    }
    let public_key = SshExecutor::public_keys(&server).await?;
    Ok(ok(ServerPublicKeyDto {
        authorized_keys_command: format!(
            "mkdir -p ~/.ssh && chmod 700 ~/.ssh && printf '\\n%s\\n' '{public_key}' >> ~/.ssh/authorized_keys && chmod 600 ~/.ssh/authorized_keys"
        ),
        public_key,
    }))
}

pub async fn delete_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerManage>,
    // The extractor covers `organization_id`.
    Path((_, server_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, AppError> {
    let organization_id = org.organization_id;
    let server = repository::get_for_server_route(&state, &server_id, &organization_id)
        .await?
        .ok_or(AppError::ResourceNotFound)?;
    if server.kind != "ssh" {
        return Err(AppError::ValidationError(
            "The local server cannot be removed".into(),
        ));
    }
    if repository::has_active_setup_job(&state, &server_id).await? {
        return Err(AppError::ResourceInUse(
            "A Setup or Repair job is still running for this server".into(),
        ));
    }
    let assigned = repository::count_assigned_applications(&state, &server_id).await?;
    if assigned > 0 {
        return Err(AppError::ResourceInUse(format!(
            "{assigned} application(s) are still assigned to this server. Move or delete them first."
        )));
    }
    repository::delete(&state, &server_id).await?;
    crate::git::repositories::audit_log::record(
        &state,
        &organization_id,
        &org.user,
        "server.deleted",
        Some("server"),
        Some(&server_id),
        Some(&server.name),
        None,
        None,
        None,
        None,
    )
    .await
    .ok();
    Ok(ok(()))
}

/// Registry logins build servers push with and deploy servers pull with.
pub async fn list_registry_credentials_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerRead>,
) -> Result<impl IntoResponse, AppError> {
    Ok(ok(crate::servers::registries::list(
        &state,
        &org.organization_id,
    )
    .await?))
}

pub async fn save_registry_credential_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerManage>,
    Json(request): Json<crate::dtos::server::SaveRegistryCredentialRequest>,
) -> Result<impl IntoResponse, AppError> {
    let saved = crate::servers::registries::save(&state, &org.organization_id, request).await?;
    crate::git::repositories::audit_log::record(
        &state,
        &org.organization_id,
        &org.user,
        "registry_credential.saved",
        Some("registry_credential"),
        Some(&saved.id),
        Some(&saved.registry),
        None,
        None,
        None,
        None,
    )
    .await
    .ok();
    Ok(ok(saved))
}

pub async fn delete_registry_credential_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerManage>,
    Path((_, credential_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, AppError> {
    crate::servers::registries::delete(&state, &org.organization_id, &credential_id).await?;
    crate::git::repositories::audit_log::record(
        &state,
        &org.organization_id,
        &org.user,
        "registry_credential.deleted",
        Some("registry_credential"),
        Some(&credential_id),
        None,
        None,
        None,
        None,
        None,
    )
    .await
    .ok();
    Ok(ok(serde_json::json!({ "deleted": true })))
}

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub enum RunnerAction {
    List {},
    Create {
        name: String,
        iso: String,
        cpu: u8,
        memory: u8,
        disk: u16,
        windows: bool,
    },
    Start {
        name: String,
    },
    Stop {
        name: String,
    },
    Eject {
        name: String,
    },
}

fn vm_name(name: &str) -> bool {
    (2..=32).contains(&name.len())
        && !matches!(name, "runner" | "iso")
        && name.as_bytes()[0].is_ascii_lowercase()
        && !name.ends_with('-')
        && name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

impl RunnerAction {
    fn validate(&self) -> bool {
        match self {
            Self::List {} => true,
            Self::Start { name } | Self::Stop { name } | Self::Eject { name } => vm_name(name),
            Self::Create {
                name,
                iso,
                cpu,
                memory,
                disk,
                ..
            } => {
                vm_name(name)
                    && (1..=16).contains(cpu)
                    && (1..=32).contains(memory)
                    && (8..=512).contains(disk)
                    && (5..=100).contains(&iso.len())
                    && iso.ends_with(".iso")
                    && iso.as_bytes()[0].is_ascii_alphanumeric()
                    && iso
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
            }
        }
    }
}

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub enum IsoRequest {
    List {},
    Download {
        name: String,
        url: String,
        sha256: String,
    },
    Upload {
        name: String,
        total: u64,
        #[serde(default)]
        sha256: String,
    },
    Chunk {
        name: String,
        offset: u64,
        data: String,
    },
    Cancel {
        name: String,
    },
}

pub async fn iso_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerManage>,
    Path((_, server_id)): Path<(String, String)>,
    Json(request): Json<IsoRequest>,
) -> Result<impl IntoResponse, AppError> {
    if !org.user.is_sysadmin || state.is_cloud || server_id != "local" {
        return Err(AppError::ResourceNotFound);
    }
    let server = repository::get_for_server_route(&state, &server_id, &org.organization_id)
        .await?
        .filter(|s| s.kind == "local" && s.state == ServerState::Ready)
        .ok_or(AppError::ResourceNotFound)?;
    let event = match &request {
        IsoRequest::Download { .. } => Some("iso.download_requested"),
        IsoRequest::Upload { .. } => Some("iso.upload_requested"),
        IsoRequest::Cancel { .. } => Some("iso.cancel_requested"),
        _ => None,
    };
    if let Some(event) = event {
        record_connection_event(&state, &org.organization_id, &org.user, &server, event).await;
    }
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(15),
        host_request("/run/litepod-host/iso.sock", request),
    )
    .await
    .ok()
    .and_then(Result::ok)
    .ok_or_else(|| AppError::InternalError("ISO library unavailable".into()))?;
    Ok(ok(result))
}

#[cfg(unix)]
async fn host_request(
    path: &str,
    request: impl serde::Serialize,
) -> std::io::Result<serde_json::Value> {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    let mut socket = tokio::net::UnixStream::connect(path).await?;
    let mut bytes = serde_json::to_vec(&request)?;
    bytes.push(b'\n');
    socket.write_all(&bytes).await?;
    let mut reply = Vec::new();
    BufReader::new(socket.take(1024 * 1024))
        .read_until(b'\n', &mut reply)
        .await?;
    Ok(serde_json::from_slice(&reply)?)
}

#[cfg(not(unix))]
async fn host_request(_: &str, _: impl serde::Serialize) -> std::io::Result<serde_json::Value> {
    Err(std::io::Error::other("Requires Unix socket"))
}

pub async fn display_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerTerminal>,
    Path((_, server_id, vm)): Path<(String, String, String)>,
    headers: axum::http::HeaderMap,
    ws: axum::extract::ws::WebSocketUpgrade,
) -> Result<axum::response::Response, AppError> {
    if !org.user.is_sysadmin
        || state.is_cloud
        || server_id != "local"
        || !vm_name(&vm)
        || !headers.contains_key("origin")
        || !crate::security::middleware::csrf::websocket_origin_allowed(&state, &headers).await
    {
        return Err(AppError::InsufficientPermissions);
    }
    let server = repository::get_for_server_route(&state, &server_id, &org.organization_id)
        .await?
        .filter(|s| s.kind == "local" && s.state == ServerState::Ready)
        .ok_or(AppError::ResourceNotFound)?;
    let inventory = vm_request(RunnerAction::List {}).await?;
    if !inventory["vms"].as_array().is_some_and(|vms| {
        vms.iter()
            .any(|v| v["name"] == vm && v["status"] == "Running")
    }) {
        return Err(AppError::ResourceNotFound);
    }
    record_connection_event(
        &state,
        &org.organization_id,
        &org.user,
        &server,
        "vm.display_requested",
    )
    .await;
    Ok(ws
        .max_message_size(1024 * 1024)
        .on_upgrade(move |socket| async move {
            #[cfg(unix)]
            let _ = tokio::time::timeout(
                std::time::Duration::from_secs(3600),
                display_bridge(socket, vm),
            )
            .await;
            #[cfg(not(unix))]
            drop(socket);
        }))
}

#[cfg(unix)]
async fn display_bridge(mut ws: axum::extract::ws::WebSocket, vm: String) -> std::io::Result<()> {
    use axum::extract::ws::Message;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut vnc = tokio::net::UnixStream::connect(format!("/run/litepod-host/{vm}.sock")).await?;
    let mut buffer = vec![0; 65536];
    loop {
        tokio::select! {
            data = vnc.read(&mut buffer) => {
                let n = data?;
                if n == 0 || ws.send(Message::Binary(buffer[..n].to_vec().into())).await.is_err() { break; }
            }
            frame = ws.recv() => match frame {
                Some(Ok(Message::Binary(data))) => vnc.write_all(&data).await?,
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => (),
                _ => break,
            }
        }
    }
    Ok(())
}

#[test]
fn iso_protocol() {
    let chunk =
        serde_json::json!({"action":"chunk","name":"linux.iso","offset":524288,"data":"YWJj"});
    let req = serde_json::from_value::<IsoRequest>(chunk.clone()).unwrap();
    assert_eq!(serde_json::to_value(req).unwrap(), chunk);
    assert!(serde_json::from_str::<IsoRequest>(r#"{"action":"list","path":"/"}"#).is_err());
}

pub async fn runner_vm_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerManage>,
    Path((_, server_id)): Path<(String, String)>,
    Json(action): Json<RunnerAction>,
) -> Result<impl IntoResponse, AppError> {
    if !org.user.is_sysadmin || state.is_cloud || server_id != "local" {
        return Err(AppError::ResourceNotFound);
    }
    let server = repository::get_for_server_route(&state, &server_id, &org.organization_id)
        .await?
        .filter(|s| s.kind == "local" && s.state == ServerState::Ready)
        .ok_or(AppError::ResourceNotFound)?;
    if !action.validate() {
        return Err(AppError::ValidationError("Invalid VM settings".into()));
    }
    let event = match &action {
        RunnerAction::List {} => None,
        RunnerAction::Start { .. } => Some("vm.start_requested"),
        RunnerAction::Stop { .. } => Some("vm.stop_requested"),
        RunnerAction::Eject { .. } => Some("vm.eject_requested"),
        RunnerAction::Create { .. } => Some("vm.create_requested"),
    };
    if let Some(event) = event {
        record_connection_event(&state, &org.organization_id, &org.user, &server, event).await;
    }
    Ok(ok(vm_request(action).await?))
}

async fn vm_request(action: RunnerAction) -> Result<serde_json::Value, AppError> {
    let reply = tokio::time::timeout(
        std::time::Duration::from_secs(60),
        host_request("/run/litepod-host/runner.sock", action),
    )
    .await
    .ok()
    .and_then(Result::ok)
    .ok_or_else(|| AppError::InternalError("VM service unavailable".into()))?;
    if reply.get("error").is_some() {
        return Err(AppError::ValidationError(
            "VM operation rejected by host".into(),
        ));
    }
    if !reply["vms"].is_array() {
        return Err(AppError::InternalError("Invalid VM inventory".into()));
    }
    Ok(reply)
}

#[test]
fn vm_settings() {
    for invalid in [
        "iso",
        "runner",
        "../vm",
        "a/../runner",
        "bad-",
        "-bad",
        "",
        "vm.sock",
    ] {
        assert!(!vm_name(invalid));
    }
    let valid = serde_json::json!({"action":"create","name":"linux-01","iso":"ubuntu.iso","cpu":2,"memory":4,"disk":32,"windows":false});
    for (key, value) in [
        ("cpu", 0.into()),
        ("memory", 33.into()),
        ("disk", 513.into()),
        ("iso", "../secret.iso".into()),
    ] {
        let mut bad = valid.clone();
        bad[key] = value;
        assert!(
            !serde_json::from_value::<RunnerAction>(bad)
                .unwrap()
                .validate()
        );
    }
    let action = serde_json::from_value::<RunnerAction>(valid.clone()).unwrap();
    assert!(action.validate());
    assert_eq!(serde_json::to_value(action).unwrap(), valid);
}

#[cfg(all(test, unix))]
#[tokio::test]
async fn runner_vm_protocol() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let path = format!("/tmp/lp-{}.sock", Uuid::new_v4());
    let listener = tokio::net::UnixListener::bind(&path).unwrap();
    let peer = async {
        let (mut client, _) = listener.accept().await.unwrap();
        let expected = b"{\"action\":\"list\"}\n";
        let mut buf = vec![0; expected.len()];
        client.read_exact(&mut buf).await.unwrap();
        assert_eq!(buf, expected);
        client.write_all(b"{\"vms\":[]}\n").await.unwrap();
    };
    let (_, result) = tokio::join!(peer, host_request(&path, RunnerAction::List {}));
    assert_eq!(result.unwrap(), serde_json::json!({"vms":[]}));
    std::fs::remove_file(path).unwrap();
}

pub async fn rename_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerManage>,
    // The extractor covers `organization_id`.
    Path((_, server_id)): Path<(String, String)>,
    Json(request): Json<RenameServerRequest>,
) -> Result<impl IntoResponse, AppError> {
    let organization_id = org.organization_id;
    let server = repository::get_for_server_route(&state, &server_id, &organization_id)
        .await?
        .ok_or(AppError::ResourceNotFound)?;
    if server.kind != "ssh" && !(server.kind == "local" && org.user.is_sysadmin) {
        return Err(AppError::ValidationError(
            "Only a system administrator can rename the local server".into(),
        ));
    }
    if request.name.trim().is_empty() || request.name.trim().len() > 100 {
        return Err(AppError::ValidationError(
            "Server name must be between 1 and 100 characters".into(),
        ));
    }
    let previous_name = server.name.clone();
    let updated = repository::update_name(&state, &server_id, request.name.trim()).await?;
    crate::git::repositories::audit_log::record(
        &state,
        &organization_id,
        &org.user,
        "server.renamed",
        Some("server"),
        Some(&server_id),
        Some(request.name.trim()),
        Some(&serde_json::json!({ "from": previous_name, "to": request.name.trim() }).to_string()),
        None,
        None,
        None,
    )
    .await
    .ok();
    Ok(ok(dto(&state, updated).await?))
}

/// Backs the removal dialog: a server that still hosts applications cannot be removed, so the
/// user is told which ones to move or delete rather than just how many.
pub async fn assigned_applications_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerRead>,
    // The extractor covers `organization_id`.
    Path((_, server_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, AppError> {
    let organization_id = org.organization_id;
    repository::get_for_server_route(&state, &server_id, &organization_id)
        .await?
        .ok_or(AppError::ResourceNotFound)?;
    Ok(ok(repository::assigned_applications(
        &state,
        &server_id,
        &organization_id,
    )
    .await?
    .into_iter()
    .map(|application| ServerAssignedApplicationDto {
        id: application.id,
        name: application.name,
        environment_id: application.environment_id,
        environment_name: application.environment_name,
        project_id: application.project_id,
        project_name: application.project_name,
        deploy_type: application.deploy_type,
        template_kind: application.template_kind,
        icon_url: application.icon_url,
        catalog_icon_url: application.catalog_icon_url,
    })
    .collect::<Vec<_>>()))
}

/// Every host port an application on this server publishes, from every source
/// litepod knows about (the app's own Compose `ports:`, the Ports-section
/// overrides, and litepod's own managed loopback endpoint) - so a collision
/// between two apps is visible before it becomes a Podman deploy failure.
pub async fn ports_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerRead>,
    // The extractor covers `organization_id`.
    Path((_, server_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, AppError> {
    let organization_id = org.organization_id;
    repository::get_for_server_route(&state, &server_id, &organization_id)
        .await?
        .ok_or(AppError::ResourceNotFound)?;
    Ok(ok(crate::servers::ports::list_for_server(
        &state,
        &server_id,
        &organization_id,
    )
    .await?))
}

/// Placement choices for this organization: no SSH host, key fingerprint, key
/// material, or Caddy details, and never a server another organization owns.
pub async fn available_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerRead>,
) -> Result<impl IntoResponse, AppError> {
    let organization_id = org.organization_id;
    Ok(ok(repository::list_ready_for_organization(
        &state,
        &organization_id,
    )
    .await?
    .into_iter()
    .map(summary)
    .collect::<Vec<_>>()))
}

/// A located server is not going to move; a lookup that produced nothing is
/// worth retrying sooner, in case the address or the upstream data changed.
const LOCATED_TTL_MS: i64 = 30 * 24 * 60 * 60 * 1000;
const UNLOCATED_TTL_MS: i64 = 24 * 60 * 60 * 1000;

/// The address the fleet map should geolocate a remote server by. `public_address`
/// is the one the server advertises; `ssh_host` is how the control plane reaches it.
fn geo_address(server: &ServerRecord) -> Option<&str> {
    server
        .public_address
        .as_deref()
        .or(server.ssh_host.as_deref())
}

/// Why a server has no coordinates, decided without touching the network. Used
/// for cached failures, where the reason was never stored.
fn offline_reason(state: &SharedState, server: &ServerRecord) -> Unlocated {
    let address = if server.kind == "local" {
        Some(state.public_ip.as_str())
    } else {
        geo_address(server)
    };
    match address {
        None => Unlocated::NoAddress,
        Some(address) => match address.parse::<std::net::IpAddr>() {
            Ok(ip) if !crate::security::ssrf::is_public(ip) => Unlocated::PrivateAddress,
            _ => Unlocated::LookupFailed,
        },
    }
}

/// A stored lookup that is still worth trusting, if there is one.
fn cached_geo(
    state: &SharedState,
    server: &ServerRecord,
    now: i64,
) -> Option<Result<ServerGeo, Unlocated>> {
    let age = now - server.geo_resolved_at?;
    match (server.latitude, server.longitude) {
        // Country-only answers (no city) are retried like failures, in case a
        // provider now knows more.
        (Some(_), Some(_)) if server.geo_city.is_none() && age >= UNLOCATED_TTL_MS => None,
        (Some(latitude), Some(longitude)) if age < LOCATED_TTL_MS => Some(Ok(ServerGeo {
            latitude,
            longitude,
            city: server.geo_city.clone(),
            country: server.geo_country.clone(),
            timezone: server.geo_timezone.clone(),
            asn: server.geo_asn.clone(),
        })),
        (Some(_), Some(_)) => None,
        _ if age < UNLOCATED_TTL_MS => Some(Err(offline_reason(state, server))),
        _ => None,
    }
}

async fn resolve_geo(
    state: &SharedState,
    server: &ServerRecord,
    now: i64,
) -> Result<ServerGeo, Unlocated> {
    if let Some(cached) = cached_geo(state, server, now) {
        return cached;
    }
    let outcome = if server.kind == "local" {
        match geoip::for_host(&state.public_ip).await {
            // `LITEPOD_PUBLIC_IP` is a placeholder on a dev box or behind NAT.
            // With no path, ip.guide answers about the caller, which is this host.
            Err(Unlocated::PrivateAddress | Unlocated::NoAddress) => geoip::for_self().await,
            other => other,
        }
    } else {
        match geo_address(server) {
            Some(address) => geoip::for_host(address).await,
            None => Err(Unlocated::NoAddress),
        }
    };
    // Recorded either way: a failed lookup that is not remembered is repeated on
    // every request. A write failure only costs a redundant lookup next time.
    let _ = repository::set_geo(state, &server.id, outcome.as_ref().ok()).await;
    outcome
}

fn geo_dto(server: &ServerRecord, outcome: Result<ServerGeo, Unlocated>) -> ServerGeoDto {
    let located = outcome.as_ref().ok();
    ServerGeoDto {
        server_id: server.id.clone(),
        name: server.name.clone(),
        kind: server.kind.clone(),
        state: server.state,
        ingress_mode: server.ingress_mode,
        is_main: server.kind == "local",
        latitude: located.map(|geo| geo.latitude),
        longitude: located.map(|geo| geo.longitude),
        city: located.and_then(|geo| geo.city.clone()),
        country: located.and_then(|geo| geo.country.clone()),
        timezone: located.and_then(|geo| geo.timezone.clone()),
        asn: located.and_then(|geo| geo.asn.clone()),
        unlocated_reason: outcome.err().map(|reason| reason.as_str().to_string()),
    }
}

/// The litepod control plane has no `servers` row to cache a lookup in, so its
/// location is memoized in-process for the same 30-day window a server's stored
/// lookup gets (`LOCATED_TTL_MS`).
static CLOUD_GEO_CACHE: LazyLock<std::sync::Mutex<Option<(i64, ServerGeo)>>> =
    LazyLock::new(|| std::sync::Mutex::new(None));

/// The control plane's own location, resolved once per long window. `None` when
/// it cannot be placed, in which case cloud fleets simply have no anchor pin.
async fn resolve_cloud_geo() -> Option<ServerGeo> {
    let now = crate::utils::now_ms();
    if let Ok(cache) = CLOUD_GEO_CACHE.lock() {
        if let Some((resolved_at, geo)) = cache.as_ref() {
            if now - *resolved_at < LOCATED_TTL_MS {
                return Some(geo.clone());
            }
        }
    }
    let geo = geoip::for_self().await.ok()?;
    if let Ok(mut cache) = CLOUD_GEO_CACHE.lock() {
        *cache = Some((now, geo.clone()));
    }
    Some(geo)
}

/// The anchor pin of a cloud fleet. Cloud mode has no `local` server to be
/// `is_main`, so the control plane itself fills that role: every signed-up
/// organization's globe shows one fixed "Litepod Cloud" hub where litepod runs,
/// with the org's own servers around it.
fn cloud_geo_dto(geo: ServerGeo) -> ServerGeoDto {
    ServerGeoDto {
        server_id: "cloud".into(),
        name: "Litepod Cloud".into(),
        kind: "cloud".into(),
        state: ServerState::Ready,
        ingress_mode: IngressMode::Central,
        is_main: true,
        latitude: Some(geo.latitude),
        longitude: Some(geo.longitude),
        city: geo.city,
        country: geo.country,
        timezone: geo.timezone,
        asn: geo.asn,
        unlocated_reason: None,
    }
}

/// Every server this organization can see, placed on the map. Geolocation never
/// fails the request: a server that cannot be placed comes back with null
/// coordinates and a reason, so the fleet list stays complete.
pub async fn geo_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerRead>,
) -> Result<impl IntoResponse, AppError> {
    let servers = repository::list_for_organization(&state, &org.organization_id, false).await?;
    let now = crate::utils::now_ms();
    let outcomes = futures_util::future::join_all(
        servers
            .iter()
            .map(|server| resolve_geo(&state, server, now)),
    )
    .await;
    let mut dtos = servers
        .iter()
        .zip(outcomes)
        .map(|(server, outcome)| geo_dto(server, outcome))
        .collect::<Vec<_>>();
    // Cloud mode has no `local` server to anchor the fleet map, so the control
    // plane itself becomes the anchor: one fixed "Litepod Cloud" hub in the same
    // spot for every organization, with that organization's own servers around it.
    if state.is_cloud {
        if let Some(geo) = resolve_cloud_geo().await {
            dtos.insert(0, cloud_geo_dto(geo));
        }
    }
    Ok(ok(dtos))
}

/// Cloud capacity is owned by the organization payer, not by the member viewing
/// this page. Creation repeats this check as the authoritative guard.
pub async fn remote_capacity_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerManage>,
) -> Result<impl IntoResponse, AppError> {
    let result: Result<(), AppError> = if crate::billing::entitlement::requires_server_entitlement(
        state.is_cloud,
        org.user.is_sysadmin,
    ) {
        crate::billing::entitlement::require_active_subscription_for_server(
            &state,
            &org.organization_id,
        )
        .await
        .map(|_| ())
    } else {
        Ok(())
    };
    Ok(ok(match result {
        Ok(_) => RemoteServerCapacityDto {
            available: true,
            reason: None,
        },
        Err(error) => RemoteServerCapacityDto {
            available: false,
            reason: Some(error.to_string()),
        },
    }))
}

fn validate_registration_ingress(
    is_cloud: bool,
    ingress: IngressMode,
    public_address: Option<&str>,
) -> Result<(), AppError> {
    if is_cloud && ingress != IngressMode::PublicEdge {
        return Err(AppError::ValidationError(
            "Cloud remote servers must use public_edge ingress".into(),
        ));
    }
    if ingress == IngressMode::Central {
        return Err(AppError::ValidationError(
            "Remote servers must use public_edge, private_relay, or private_only ingress".into(),
        ));
    }
    if ingress == IngressMode::PublicEdge
        && public_address.is_none_or(|value| value.trim().is_empty())
    {
        return Err(AppError::ValidationError(
            "Public-edge servers require their public IP address or hostname".into(),
        ));
    }
    if ingress != IngressMode::PublicEdge && public_address.is_some() {
        return Err(AppError::ValidationError(
            "Only public-edge servers accept a public address".into(),
        ));
    }
    Ok(())
}

pub async fn ssh_key_types_handler(
    RequireOrg(_, _): RequireOrg<perm::ServerManage>,
) -> Result<impl IntoResponse, AppError> {
    Ok(ok(SshExecutor::key_types().await?))
}

pub async fn create_handler(
    State(state): State<SharedState>,
    Extension(_user): Extension<AuthUser>,
    RequireOrg(org, _): RequireOrg<perm::ServerManage>,
    Json(request): Json<CreateServerRequest>,
) -> Result<impl IntoResponse, AppError> {
    let OrgScope {
        organization_id,
        user,
        ..
    } = org;
    if crate::billing::entitlement::requires_server_entitlement(state.is_cloud, user.is_sysadmin) {
        crate::billing::entitlement::require_active_subscription_for_server(
            &state,
            &organization_id,
        )
        .await?;
    }
    if request.name.trim().is_empty() || request.name.trim().len() > 100 {
        return Err(AppError::ValidationError(
            "Server name must be between 1 and 100 characters".into(),
        ));
    }
    let mut target = if request.reverse_ssh {
        crate::servers::reverse_ssh::target(&state, &request).await?
    } else {
        SshTarget::parse(&request.host, request.port.unwrap_or(22), &request.user)?
    };
    target.require_pq_kex = request.require_pq_kex;
    let role = request.role.as_deref().unwrap_or("deploy");
    match role {
        // A build server serves no traffic, so it needs no Caddy or public address.
        "build" if request.ingress_mode != IngressMode::PrivateOnly => {
            return Err(AppError::ValidationError(
                "Build servers use private_only ingress".into(),
            ));
        }
        // Cloud's public_edge rule is about serving apps, so it does not apply here.
        "build" => validate_registration_ingress(
            false,
            request.ingress_mode,
            request.public_address.as_deref(),
        )?,
        "deploy" => validate_registration_ingress(
            state.is_cloud,
            request.ingress_mode,
            request.public_address.as_deref(),
        )?,
        _ => {
            return Err(AppError::ValidationError(
                "Server role must be 'deploy' or 'build'".into(),
            ));
        }
    }
    if matches!(request.podman_mode, PodmanMode::Rootless) && target.user == "root" {
        return Err(AppError::ValidationError("Rootless Podman needs a non-root SSH user. Use an unprivileged user, or choose rootful.".into()));
    }
    use crate::dtos::server::ServerCredentialInput;
    let mut fallback_keys = Vec::new();
    let (private_key_encrypted, generated_public_key) = match request.credential {
        ServerCredentialInput::Import { private_key } => {
            validate_imported_private_key(&private_key)?;
            (
                encrypt_data(&private_key, &get_encryption_key())
                    .map_err(AppError::InternalError)?,
                None,
            )
        }
        credential => {
            let kind = match credential {
                ServerCredentialInput::Generate { key_type } => Some(key_type),
                _ => None,
            };
            let keys = SshExecutor::generate_keys(&target, kind).await?;
            let public = keys
                .iter()
                .map(|key| key.public_key.trim())
                .collect::<Vec<_>>()
                .join("\n");
            let mut encrypted = keys.into_iter().map(|key| key.private_key_encrypted);
            let first = encrypted
                .next()
                .ok_or_else(|| AppError::InternalError("No SSH key generated".into()))?;
            fallback_keys.extend(encrypted);
            (first, Some(public))
        }
    };
    let record = repository::insert_pending(
        &state,
        &Uuid::now_v7().to_string(),
        &organization_id,
        request.name.trim(),
        &target,
        &fallback_keys,
        &private_key_encrypted,
        request.ingress_mode,
        request.podman_mode,
        request.public_address.as_deref(),
        role,
        request.reverse_ssh,
    )
    .await?;
    crate::git::repositories::audit_log::record(
        &state,
        &organization_id,
        &user,
        "server.created",
        Some("server"),
        Some(&record.id),
        Some(&record.name),
        None,
        None,
        None,
        None,
    )
    .await
    .ok();
    Ok(created(ServerRegistrationDto {
        server: dto_with_count(&state, record, 0),
        generated_public_key,
    }))
}

pub async fn preflight_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerManage>,
    // The extractor covers `organization_id`.
    Path((_, server_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, AppError> {
    let organization_id = org.organization_id;
    let server = repository::get_for_server_route(&state, &server_id, &organization_id)
        .await?
        .ok_or(AppError::ResourceNotFound)?;
    if server.kind == "local" {
        return Err(AppError::ValidationError(
            "The local server does not need SSH preflight".into(),
        ));
    }
    if server.host_key_fingerprint.is_none() {
        let target = setup::target(&server)?;
        let observed = match SshExecutor::discover_host_key(&target).await {
            Ok(observed) => observed,
            Err(error) => {
                record_connection_event(
                    &state,
                    &organization_id,
                    &org.user,
                    &server,
                    "server.connection_failed",
                )
                .await;
                return Err(error);
            }
        };
        let server = dto(&state, server).await?;
        return Ok(ok(ServerPreflightDto {
            server,
            observed_host_key_fingerprint: Some(observed.value),
        }));
    }
    let server = repository::ensure_host_key_known_hosts(&state, server).await?;
    match setup::preflight(&server).await {
        Ok((facts, next)) => {
            record_connection_event(
                &state,
                &organization_id,
                &org.user,
                &server,
                "server.connection_verified",
            )
            .await;
            let facts_json = serde_json::to_string(&facts)
                .map_err(|error| AppError::InternalError(error.to_string()))?;
            let updated =
                repository::set_facts_and_state(&state, &server.id, &facts_json, next).await?;
            Ok(ok(ServerPreflightDto {
                server: dto(&state, updated).await?,
                observed_host_key_fingerprint: None,
            }))
        }
        Err(error) => {
            record_connection_event(
                &state,
                &organization_id,
                &org.user,
                &server,
                "server.connection_failed",
            )
            .await;
            let message = error.to_string();
            let _ = repository::set_state_error(
                &state,
                &server.id,
                ServerState::Offline,
                "preflight_failed",
                &message,
            )
            .await;
            Err(error)
        }
    }
}

pub async fn confirm_host_key_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerManage>,
    // The extractor covers `organization_id`.
    Path((_, server_id)): Path<(String, String)>,
    Json(request): Json<ConfirmHostKeyRequest>,
) -> Result<impl IntoResponse, AppError> {
    let organization_id = org.organization_id;
    let server = repository::get_for_server_route(&state, &server_id, &organization_id)
        .await?
        .ok_or(AppError::ResourceNotFound)?;
    if server.kind != "ssh" || server.state != ServerState::NeedsVerification {
        return Err(AppError::ValidationError(
            "This server is not waiting for host-key verification".into(),
        ));
    }
    let target = setup::target(&server)?;
    let observed = SshExecutor::discover_host_key(&target).await?;
    if request.fingerprint.trim() != observed.value {
        return Err(AppError::ValidationError("The submitted fingerprint does not match the SSH host currently reachable at this address".into()));
    }
    let selected = SshExecutor::select_key(&server, &target, &observed).await?;
    let confirmed = repository::confirm_host_key(
        &state,
        &server.id,
        &observed.value,
        observed.known_hosts_line(),
        selected,
    )
    .await?;
    record_connection_event(
        &state,
        &organization_id,
        &org.user,
        &confirmed,
        "server.host_key_confirmed",
    )
    .await;
    Ok(ok(dto(&state, confirmed).await?))
}

pub async fn healthcheck_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerManage>,
    // The extractor covers `organization_id`.
    Path((_, server_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, AppError> {
    let organization_id = org.organization_id;
    let server = repository::get_for_server_route(&state, &server_id, &organization_id)
        .await?
        .ok_or(AppError::ResourceNotFound)?;
    if server.kind != "ssh" {
        return Err(AppError::ValidationError(
            "The local server is checked by litepod's normal API health endpoint".into(),
        ));
    }
    if server.host_key_fingerprint.is_none() {
        return Err(AppError::ValidationError(
            "Confirm the SSH host fingerprint before running a health check".into(),
        ));
    }
    let server = repository::ensure_host_key_known_hosts(&state, server).await?;
    match setup::health_check(&server).await {
        Ok((facts, next)) => {
            let facts_json = serde_json::to_string(&facts)
                .map_err(|error| AppError::InternalError(error.to_string()))?;
            let updated =
                repository::set_facts_and_state(&state, &server.id, &facts_json, next).await?;
            Ok(ok(dto(&state, updated).await?))
        }
        Err(error) => {
            let message = crate::servers::ssh::redact(&error.to_string());
            let _ = repository::set_state_error(
                &state,
                &server.id,
                ServerState::Degraded,
                "health_check_failed",
                &message,
            )
            .await;
            Err(error)
        }
    }
}

async fn maintenance_server(
    state: &SharedState,
    organization_id: &str,
    server_id: &str,
) -> Result<ServerRecord, AppError> {
    let server = repository::get_for_server_route(state, server_id, organization_id)
        .await?
        .ok_or(AppError::ResourceNotFound)?;
    if server.kind != "ssh" {
        return Err(AppError::ValidationError(
            "Maintenance actions are available for remote servers only".into(),
        ));
    }
    if server.host_key_fingerprint.is_none() {
        return Err(AppError::ValidationError(
            "Confirm the SSH host fingerprint before running maintenance".into(),
        ));
    }
    repository::ensure_host_key_known_hosts(state, server).await
}

/// Disk actions also reach the local server, which is the host itself, so like
/// its console they are limited to a sysadmin.
async fn disk_maintenance_server(
    state: &SharedState,
    organization_id: &str,
    is_sysadmin: bool,
    server_id: &str,
) -> Result<ServerRecord, AppError> {
    let server = repository::get_for_server_route(state, server_id, organization_id)
        .await?
        .ok_or(AppError::ResourceNotFound)?;
    if server.kind != "local" {
        return maintenance_server(state, organization_id, server_id).await;
    }
    if !is_sysadmin {
        return Err(AppError::InsufficientPermissions);
    }
    crate::podman::terminal::host::with_local_ssh(server)
}

fn maintenance_dto(result: setup::MaintenanceOutcome) -> ServerMaintenanceResultDto {
    ServerMaintenanceResultDto {
        action: result.action,
        success: result.success,
        stdout: result.stdout,
        stderr: result.stderr,
        duration_ms: result.duration_ms,
    }
}

pub async fn maintenance_update_packages_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerManage>,
    // The extractor covers `organization_id`.
    Path((_, server_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, AppError> {
    let organization_id = org.organization_id;
    let server = maintenance_server(&state, &organization_id, &server_id).await?;
    let outcome = setup::update_packages(&server).await?;
    if outcome.success {
        crate::servers::vulnerabilities::scan_after_package_update(&state, server).await;
    }
    Ok(ok(maintenance_dto(outcome)))
}

pub async fn maintenance_restart_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerManage>,
    // The extractor covers `organization_id`.
    Path((_, server_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, AppError> {
    let organization_id = org.organization_id;
    let server = maintenance_server(&state, &organization_id, &server_id).await?;
    let result = setup::restart_server(&server).await?;
    if result.success {
        repository::set_state(&state, &server.id, ServerState::Offline).await?;
    }
    record_connection_event(
        &state,
        &organization_id,
        &org.user,
        &server,
        "server.restarted",
    )
    .await;
    Ok(ok(maintenance_dto(result)))
}

pub async fn maintenance_prune_images_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerManage>,
    // The extractor covers `organization_id`.
    Path((_, server_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, AppError> {
    let server = disk_maintenance_server(
        &state,
        &org.organization_id,
        org.user.is_sysadmin,
        &server_id,
    )
    .await?;
    if repository::has_active_deployment(&state, &server.id).await? {
        return Err(AppError::ValidationError(
            "A deployment is running on this server. Try again when it finishes.".into(),
        ));
    }
    Ok(ok(maintenance_dto(setup::prune_images(&server).await?)))
}

pub async fn maintenance_restart_podman_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerManage>,
    // The extractor covers `organization_id`.
    Path((_, server_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, AppError> {
    let organization_id = org.organization_id;
    let server = maintenance_server(&state, &organization_id, &server_id).await?;
    let result = setup::restart_podman(&server).await?;
    record_connection_event(
        &state,
        &organization_id,
        &org.user,
        &server,
        "server.podman_restarted",
    )
    .await;
    Ok(ok(maintenance_dto(result)))
}

pub async fn maintenance_check_disk_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerManage>,
    // The extractor covers `organization_id`.
    Path((_, server_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, AppError> {
    let server = disk_maintenance_server(
        &state,
        &org.organization_id,
        org.user.is_sysadmin,
        &server_id,
    )
    .await?;
    Ok(ok(maintenance_dto(setup::check_disk(&server).await?)))
}

/// Reinstalls `serverctl` from this build and records the version it now reports. Nothing else
/// on the server changes, so unlike Repair it is safe to run on a server that is serving traffic.
pub async fn maintenance_update_helper_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerManage>,
    // The extractor covers `organization_id`.
    Path((_, server_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, AppError> {
    let organization_id = org.organization_id;
    let server = maintenance_server(&state, &organization_id, &server_id).await?;
    if !matches!(server.ingress_mode, IngressMode::PublicEdge) {
        return Err(AppError::ValidationError(
            "Only public-edge servers run the Caddy helper".into(),
        ));
    }
    let started = std::time::Instant::now();
    let installed = setup::install_caddy_helper(&server).await;
    let version = crate::servers::helper::installed_version(&server).await;
    let mut facts = from_str::<ServerFacts>(&server.facts_json).unwrap_or_default();
    facts.helper_version = version;
    let facts_json = serde_json::to_string(&facts)
        .map_err(|error| AppError::InternalError(error.to_string()))?;
    repository::set_facts_and_state(&state, &server.id, &facts_json, server.state).await?;
    if installed.is_ok() {
        // Routes that were refused for want of a newer helper can be written now.
        let _guard = crate::servers::ingress::lock_reconciliation().await;
        if let Err(error) = crate::servers::ingress::sync_server_routes(&state, &server).await {
            tracing::warn!(server = %server.name, %error, "could not sync routes after the helper update");
        }
    }
    Ok(ok(match installed {
        Ok(()) => ServerMaintenanceResultDto {
            action: "update-helper".into(),
            success: version == Some(crate::servers::helper::HELPER_VERSION),
            stdout: format!(
                "serverctl is now v{}",
                version.map_or("?".to_string(), |v| v.to_string())
            ),
            stderr: String::new(),
            duration_ms: started.elapsed().as_millis() as u64,
        },
        Err(error) => ServerMaintenanceResultDto {
            action: "update-helper".into(),
            success: false,
            stdout: String::new(),
            stderr: crate::servers::ssh::redact(&error.to_string()),
            duration_ms: started.elapsed().as_millis() as u64,
        },
    }))
}

pub async fn maintenance_create_swap_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerManage>,
    // The extractor covers `organization_id`.
    Path((_, server_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, AppError> {
    let organization_id = org.organization_id;
    let server = maintenance_server(&state, &organization_id, &server_id).await?;
    Ok(ok(maintenance_dto(setup::create_swap(&server).await?)))
}

pub async fn security_audit_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerManage>,
    // The extractor covers `organization_id`.
    Path((_, server_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, AppError> {
    let server = maintenance_server(&state, &org.organization_id, &server_id).await?;
    Ok(ok(crate::servers::security::audit(&server).await?))
}

pub async fn security_apply_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerManage>,
    // The extractor covers `organization_id`.
    Path((_, server_id)): Path<(String, String)>,
    Json(request): Json<crate::servers::security::ApplySecurityRequest>,
) -> Result<impl IntoResponse, AppError> {
    let organization_id = org.organization_id;
    let server = maintenance_server(&state, &organization_id, &server_id).await?;
    let result = crate::servers::security::apply(&server, request.action).await?;
    if result.success {
        record_connection_event(
            &state,
            &organization_id,
            &org.user,
            &server,
            "server.hardened",
        )
        .await;
    }
    Ok(ok(maintenance_dto(result)))
}

pub async fn vulnerabilities_get_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerManage>,
    // The extractor covers `organization_id`.
    Path((_, server_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, AppError> {
    let server = maintenance_server(&state, &org.organization_id, &server_id).await?;
    Ok(ok(
        crate::servers::vulnerabilities::get(&state, &server.id).await?
    ))
}

/// Also what turns scanning on: the first scan is the moment the user accepts the disk it takes.
pub async fn vulnerabilities_scan_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerManage>,
    // The extractor covers `organization_id`.
    Path((_, server_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, AppError> {
    let organization_id = org.organization_id;
    let server = maintenance_server(&state, &organization_id, &server_id).await?;
    let was_enabled = crate::servers::vulnerabilities::get(&state, &server.id)
        .await?
        .enabled;
    if !was_enabled {
        record_connection_event(
            &state,
            &organization_id,
            &org.user,
            &server,
            "server.vulnerability_scan_enabled",
        )
        .await;
    }
    Ok(ok(crate::servers::vulnerabilities::scan_now(
        &state, server,
    )
    .await?))
}

pub async fn vulnerabilities_disable_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerManage>,
    // The extractor covers `organization_id`.
    Path((_, server_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, AppError> {
    let organization_id = org.organization_id;
    let server = maintenance_server(&state, &organization_id, &server_id).await?;
    let disk_freed = crate::servers::vulnerabilities::disable(&state, &server).await?;
    record_connection_event(
        &state,
        &organization_id,
        &org.user,
        &server,
        "server.vulnerability_scan_disabled",
    )
    .await;
    Ok(ok(serde_json::json!({ "disk_freed": disk_freed })))
}

/// Proves the server can actually pull an image and run a container, which a health check only
/// implies. The server's state is deliberately left alone: a registry the host cannot reach is
/// not a reason to stop deploying to it.
pub async fn test_deploy_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerManage>,
    // The extractor covers `organization_id`.
    Path((_, server_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, AppError> {
    let organization_id = org.organization_id;
    let server = repository::get_for_server_route(&state, &server_id, &organization_id)
        .await?
        .ok_or(AppError::ResourceNotFound)?;
    if server.kind != "ssh" {
        return Err(AppError::ValidationError(
            "Test deploys run on remote servers; the local server already runs litepod itself"
                .into(),
        ));
    }
    if server.host_key_fingerprint.is_none() {
        return Err(AppError::ValidationError(
            "Confirm the SSH host fingerprint before running a test deploy".into(),
        ));
    }
    let server = repository::ensure_host_key_known_hosts(&state, server).await?;
    let outcome = setup::test_deploy(&server).await?;
    Ok(ok(ServerTestDeployDto {
        success: outcome.exit_code == 0,
        image: setup::TEST_IMAGE.to_string(),
        exit_code: outcome.exit_code,
        stdout: outcome.stdout,
        stderr: outcome.stderr,
        duration_ms: outcome.duration_ms,
    }))
}

async fn execute_setup_job(state: SharedState, server_id: String, job_id: String) {
    let _ = repository::start_job(&state, &job_id, "starting").await;
    let _ = repository::set_state(&state, &server_id, ServerState::SettingUp).await;
    let result = async {
        // Background worker: ownership was already checked when the job was
        // queued, and there is no caller here to scope the lookup against.
        let server = repository::get(&state, &server_id)
            .await?
            .ok_or(AppError::ResourceNotFound)?;
        let server = repository::ensure_host_key_known_hosts(&state, server).await?;
        let facts = setup::run_setup(&server, |phase, message| {
            let state = state.clone();
            let job_id = job_id.clone();
            async move { repository::append_job_log(&state, &job_id, phase, &message).await }
        })
        .await?;
        let facts_json = serde_json::to_string(&facts)
            .map_err(|error| AppError::InternalError(error.to_string()))?;
        repository::set_facts_and_state(&state, &server_id, &facts_json, ServerState::Ready)
            .await?;
        Ok::<(), AppError>(())
    }
    .await;
    match result {
        Ok(()) => {
            let _ = repository::finish_job(&state, &job_id, true, "complete", None).await;
        }
        Err(error) => {
            let message = crate::servers::ssh::redact(&error.to_string());
            let _ = repository::append_job_log(&state, &job_id, "failed", &message).await;
            let _ = repository::set_state_error(
                &state,
                &server_id,
                ServerState::Degraded,
                "setup_failed",
                &message,
            )
            .await;
            let _ = repository::finish_job(
                &state,
                &job_id,
                false,
                "failed",
                Some(("setup_failed", &message)),
            )
            .await;
        }
    }
}

async fn queue_setup(
    state: SharedState,
    user: AuthUser,
    organization_id: String,
    server_id: String,
    kind: &'static str,
) -> Result<impl IntoResponse, AppError> {
    let server = repository::get_for_server_route(&state, &server_id, &organization_id)
        .await?
        .ok_or(AppError::ResourceNotFound)?;
    if server.kind != "ssh" {
        return Err(AppError::ValidationError(
            "The local server cannot be set up over SSH".into(),
        ));
    }
    if server.host_key_fingerprint.is_none() {
        return Err(AppError::ValidationError(
            "Confirm the SSH host fingerprint before Setup or Repair".into(),
        ));
    }
    if repository::has_active_setup_job(&state, &server_id).await? {
        return Err(AppError::ResourceInUse(
            "A Setup or Repair job is already running for this server".into(),
        ));
    }
    let job = repository::create_job(&state, &server_id, &user.user_id, kind).await?;
    record_connection_event(
        &state,
        &organization_id,
        &user,
        &server,
        if kind == "setup" {
            "server.setup_started"
        } else {
            "server.repair_started"
        },
    )
    .await;
    tokio::spawn(execute_setup_job(state, server_id, job.id.clone()));
    Ok(accepted(job_dto(job)))
}

pub async fn setup_handler(
    State(state): State<SharedState>,
    Extension(_user): Extension<AuthUser>,
    RequireOrg(org, _): RequireOrg<perm::ServerManage>,
    // The extractor covers `organization_id`.
    Path((_, server_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, AppError> {
    let OrgScope {
        organization_id,
        user,
        ..
    } = org;
    queue_setup(state, user, organization_id, server_id, "setup").await
}

pub async fn repair_handler(
    State(state): State<SharedState>,
    Extension(_user): Extension<AuthUser>,
    RequireOrg(org, _): RequireOrg<perm::ServerManage>,
    // The extractor covers `organization_id`.
    Path((_, server_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, AppError> {
    let OrgScope {
        organization_id,
        user,
        ..
    } = org;
    queue_setup(state, user, organization_id, server_id, "repair").await
}

pub async fn list_jobs_handler(
    State(state): State<SharedState>,
    RequireOrg(org, _): RequireOrg<perm::ServerRead>,
    // The extractor covers `organization_id`.
    Path((_, server_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, AppError> {
    let organization_id = org.organization_id;
    repository::get_for_server_route(&state, &server_id, &organization_id)
        .await?
        .ok_or(AppError::ResourceNotFound)?;
    Ok(ok(repository::list_jobs(&state, &server_id)
        .await?
        .into_iter()
        .map(job_dto)
        .collect::<Vec<_>>()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incus_snapshot_checks_age_and_content() {
        let path = std::env::temp_dir().join(format!("incus-{}", std::process::id()));
        let name = path.to_str().unwrap();
        let file = std::fs::File::create_new(name).unwrap();
        std::fs::write(name, "6.0.3\n").unwrap();
        assert_eq!(incus_snapshot(name).as_deref(), Some("6.0.3"));
        file.set_modified(std::time::UNIX_EPOCH).unwrap();
        assert_eq!(incus_snapshot(name), None);
        std::fs::write(name, "not installed").unwrap();
        assert_eq!(incus_snapshot(name), None);
        std::fs::remove_file(name).unwrap();
    }

    #[test]
    fn iommu_missing_is_not_zero() {
        assert_eq!(visible_iommu_groups(""), None);
    }

    #[test]
    fn cpu_topology_counts_smt_and_separate_sockets() {
        let info = "processor: 0\nphysical id: 0\ncore id: 0\n\n\
                    processor: 1\nphysical id: 0\ncore id: 0\n\n\
                    processor: 2\nphysical id: 1\ncore id: 0";
        assert_eq!(cpu_topology(info), (Some(2), Some(3)));
        let partial = format!("{info}\n\nprocessor: 3");
        assert_eq!(cpu_topology(&partial), (None, Some(4)));
        assert_eq!(cpu_topology(""), (None, None));
    }

    #[test]
    fn cpu_identity_reports_only_advertised_extensions() {
        let info = "model name\t: AMD Ryzen\nflags : aes svm sse\n\nprocessor : 1";
        assert_eq!(
            cpu_identity(info),
            (Some("AMD Ryzen".into()), Some("AMD-V"))
        );
        assert_eq!(cpu_identity("flags: vmx").1, Some("Intel VT-x"));
        assert_eq!(cpu_identity("flags: svm_lock"), (None, None));
        assert_eq!(cpu_identity(""), (None, None));
    }

    #[test]
    fn cloud_registration_requires_public_edge_and_address() {
        assert!(
            validate_registration_ingress(true, IngressMode::PrivateRelay, Some("198.51.100.10"))
                .is_err()
        );
        assert!(validate_registration_ingress(true, IngressMode::PublicEdge, None).is_err());
        assert!(
            validate_registration_ingress(true, IngressMode::PublicEdge, Some("198.51.100.10"))
                .is_ok()
        );
    }

    #[test]
    fn self_hosted_registration_keeps_existing_remote_ingress_choices() {
        assert!(validate_registration_ingress(false, IngressMode::PrivateRelay, None).is_ok());
        assert!(validate_registration_ingress(false, IngressMode::PrivateOnly, None).is_ok());
    }

    #[test]
    fn reads_host_memory_from_meminfo() {
        assert_eq!(
            memory_bytes_from_meminfo("MemTotal:       16384 kB\n"),
            Some(16_777_216)
        );
    }

    #[test]
    fn cloud_geo_dto_anchors_the_fleet_on_the_control_plane() {
        let geo = ServerGeo {
            latitude: 50.4777,
            longitude: 12.3649,
            city: Some("Falkenstein".into()),
            country: Some("Germany".into()),
            timezone: Some("Europe/Berlin".into()),
            asn: Some("AS24940 HETZNER-AS Hetzner Online GmbH".into()),
        };
        let dto = cloud_geo_dto(geo);
        assert_eq!(dto.server_id, "cloud");
        assert_eq!(dto.kind, "cloud");
        assert!(dto.is_main, "the cloud hub must be the globe's anchor pin");
        assert_eq!(dto.state, ServerState::Ready);
        assert_eq!(dto.latitude, Some(50.4777));
        assert_eq!(dto.longitude, Some(12.3649));
        assert_eq!(dto.city.as_deref(), Some("Falkenstein"));
        assert_eq!(dto.unlocated_reason, None);
    }
}
