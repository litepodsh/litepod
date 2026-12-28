use std::{
    ffi::OsString,
    path::{Component, Path},
};

use tokio::process::Command;

use crate::{
    dtos::{
        deployment::{ComposeProxyRouteDto, SourceConfigDto},
        response::AppError,
    },
    state::state::SharedState,
};

use super::super::{decrypted_environment, domains, managed_volumes};

use super::super::compose::{
    catalog::{ComposeCatalog, ComposeServiceCatalog},
    domain_markers::{RouteTarget, valid_service},
    ingress::IngressOverride,
    proxy_routes,
};

impl SourceConfigDto {
    pub(crate) fn is_git_compose(&self) -> bool {
        self.deploy_type == "git" && self.build_method == "compose"
    }
}

async fn read_checkout(repo: &Path, path: &str) -> Result<Option<String>, String> {
    validate_compose_path(path)?;
    let file = match tokio::fs::canonicalize(repo.join(path)).await {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("Could not locate Compose file: {error}")),
    };
    let root = tokio::fs::canonicalize(repo)
        .await
        .map_err(|e| e.to_string())?;
    if !file.starts_with(root) {
        return Err("Compose file path must stay inside the repository".into());
    }
    tokio::fs::read_to_string(file)
        .await
        .map(Some)
        .map_err(|e| format!("Could not read Compose file {path}: {e}"))
}

pub(crate) async fn catalog(
    state: &SharedState,
    app: &str,
    source: &SourceConfigDto,
) -> Result<Option<ComposeCatalog>, AppError> {
    let Some(path) = source.compose_file_path.as_deref() else {
        return Ok(None);
    };
    let Some(content) = read_checkout(&super::repo_dir(state, app), path)
        .await
        .map_err(AppError::ValidationError)?
    else {
        return Ok(None);
    };
    let services = service_map(&content).map_err(AppError::ValidationError)?;
    let services = services
        .iter()
        .filter_map(|(name, config)| {
            let name = name.as_str().filter(|name| valid_service(name))?;
            Some(ComposeServiceCatalog {
                name: name.into(),
                suggested_internal_ports: super::super::compose_standalone::service_container_ports(
                    config,
                ),
                direct_exposures: Vec::new(),
                host_network: false,
            })
        })
        .collect();
    Ok(Some(ComposeCatalog { services }))
}

/// The service a domain on `port` belongs to when nobody named one, as over MCP:
/// the one exposing the port, then the one it already routes to, then the public
/// one. `None` when the application or the host takes no service.
pub(crate) async fn service_for_domain(
    state: &SharedState,
    app: &str,
    domain_id: Option<&str>,
    host: &str,
    port: i64,
) -> Result<Option<String>, AppError> {
    let source = super::super::source::get(state, app).await?;
    if !source.is_git_compose() || domains::is_local(host) {
        return Ok(None);
    }
    let exposing = catalog(state, app, &source).await?.and_then(|catalog| {
        let port = u16::try_from(port).ok()?;
        catalog
            .services
            .into_iter()
            .find(|service| service.suggested_internal_ports.contains(&port))
    });
    if let Some(service) = exposing {
        return Ok(Some(service.name));
    }
    let current = match domain_id {
        Some(id) => proxy_routes::get(state, app, id).await?,
        None => None,
    };
    Ok(current
        .map(|route| route.service)
        .or(source.compose_public_service))
}

fn service_map(content: &str) -> Result<serde_yaml::Mapping, String> {
    let mut document: serde_yaml::Value =
        serde_yaml::from_str(content).map_err(|e| format!("Invalid Compose file: {e}"))?;
    document.apply_merge().map_err(|e| e.to_string())?;
    document
        .get_mut("services")
        .and_then(serde_yaml::Value::as_mapping_mut)
        .map(std::mem::take)
        .ok_or_else(|| "Invalid Compose file: expected a services mapping".into())
}

/// Redeclaring a `default` network the file already has would fail the merge
/// when its value is null, and is not needed.
fn declares_default_network(content: &str) -> bool {
    serde_yaml::from_str::<serde_yaml::Value>(content).is_ok_and(|document| {
        document
            .get("networks")
            .and_then(serde_yaml::Value::as_mapping)
            .is_some_and(|networks| networks.contains_key("default"))
    })
}

pub(crate) fn container_for_service(
    public_container: &str,
    public_service: &str,
    service: &str,
) -> String {
    if service == public_service {
        public_container.to_owned()
    } else {
        let runtime = public_container
            .strip_suffix("-public")
            .unwrap_or(public_container);
        format!("{runtime}-svc-{service}")
    }
}

struct GitRoutes {
    public_container: String,
    targets: Vec<(String, String, i64)>,
    yaml: String,
}

impl GitRoutes {
    fn build<'a>(
        runtime: &str,
        public: &RouteTarget,
        domains: impl IntoIterator<Item = &'a str>,
        routes: &[ComposeProxyRouteDto],
        content: &str,
        network: Option<&str>,
        publish: bool,
    ) -> Result<Self, String> {
        let services = &service_map(content)?;
        let public_container = format!("{runtime}-public");
        let mut ingress = IngressOverride::new(network);
        if !declares_default_network(content) {
            ingress.declare_default_network();
        }
        let mut targets = Vec::new();
        let mut remote_ports = std::collections::HashMap::new();
        let mut attach = |service: &str, port: u16| -> Result<String, String> {
            if !valid_service(service) || !services.contains_key(service) {
                return Err(format!("Compose service '{service}' was not found"));
            }
            if network.is_none()
                && remote_ports
                    .insert(port, service.to_owned())
                    .is_some_and(|old| old != service)
            {
                return Err(format!(
                    "Remote Compose services cannot share container port {port}"
                ));
            }
            let container = container_for_service(&public_container, &public.service, service);
            let alias = if service == public.service {
                runtime
            } else {
                &container
            };
            let config = ingress.service(service, container.clone(), network.map(|_| alias));
            if network.is_some() {
                config.preserve_networks(&services[service]["networks"]);
            }
            if publish {
                config.publish(0, port);
            }
            Ok(container)
        };
        attach(&public.service, public.port)?;
        for id in domains {
            let (service, port) = routes
                .iter()
                .find(|route| route.domain_id == id)
                .map(|route| (route.service.as_str(), route.container_port))
                .unwrap_or((&public.service, public.port));
            let container = attach(service, port)?;
            targets.push((id.to_owned(), container, i64::from(port)));
        }
        Ok(Self {
            public_container,
            targets,
            yaml: ingress.render()?,
        })
    }
}

fn validate_compose_path(configured_path: &str) -> Result<(), String> {
    let path = Path::new(configured_path);
    if path.as_os_str().is_empty()
        || path
            .components()
            .any(|component| !matches!(component, Component::CurDir | Component::Normal(_)))
    {
        return Err("Compose file path must stay inside the repository".into());
    }
    Ok(())
}

pub(super) fn remote_generated_path(
    workspace: &str,
    compose_path: &str,
    filename: &str,
) -> Result<String, String> {
    validate_compose_path(compose_path)?;
    let path = Path::new(compose_path);
    let parent = path
        .parent()
        .unwrap_or_else(|| Path::new(""))
        .components()
        .filter_map(|component| match component {
            Component::Normal(value) => value.to_str(),
            Component::CurDir => None,
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/");
    if parent.is_empty() {
        Ok(format!("{workspace}/repo/{filename}"))
    } else {
        Ok(format!("{workspace}/repo/{parent}/{filename}"))
    }
}

pub(super) fn env_file_contents(environment: &[(String, String)]) -> Result<String, String> {
    environment
        .iter()
        .map(|(name, value)| {
            if value.contains(['\n', '\r']) {
                Err(format!(
                    "Runtime variable {name} contains a newline and cannot be used in a Compose env file"
                ))
            } else {
                Ok(format!("{name}={value}\n"))
            }
        })
        .collect()
}

fn tail(output: &[u8]) -> String {
    String::from_utf8_lossy(output)
        .lines()
        .rev()
        .take(40)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join("\n")
}

/// The Compose override that joins this application's services to the networks
/// of the database resources it is linked to, and creates those networks on the
/// server first. Empty when the application has no links.
async fn resource_networks_override(
    state: &SharedState,
    application_id: &str,
    content: &str,
    runtime: &crate::servers::runtime::ServerRuntime,
) -> Result<String, String> {
    super::super::resource_networks::ensure_for_deploy(state, runtime, application_id)
        .await
        .map_err(|error| error.to_string())?;
    let services = super::super::compose::pull::extract_service_images(content)?
        .into_iter()
        .map(|service| service.name)
        .collect::<Vec<_>>();
    super::super::resource_networks::compose_override(state, application_id, &services)
        .await
        .map_err(|error| error.to_string())
}

async fn compose_command(
    state: &SharedState,
    application_id: &str,
    source: &SourceConfigDto,
    repo: &Path,
    action: &[&str],
    project: &str,
) -> Result<(), String> {
    let path = source
        .compose_file_path
        .as_deref()
        .ok_or_else(|| "Compose file path is missing".to_string())?;
    let override_path = repo.join("litepod.compose.override.yml");
    let managed_override_path = repo.join("litepod.managed-volumes.override.yml");
    let networks_override_path = repo.join("litepod.networks.override.yml");
    let environment = decrypted_environment(state, application_id, "runtime")
        .await
        .map_err(|error| error.to_string())?;
    let mut command = Command::new("podman");
    #[cfg(target_os = "linux")]
    command.arg("--url").arg(&state.podman_socket);
    command
        .arg("compose")
        .arg("--project-name")
        .arg(project)
        .arg("--file")
        .arg(path)
        .arg("--file")
        .arg(&override_path);
    if managed_override_path.exists() {
        command.arg("--file").arg(&managed_override_path);
    }
    if networks_override_path.exists() {
        command.arg("--file").arg(&networks_override_path);
    }
    command.args(action).current_dir(repo).envs(environment);
    // Cancelling a queued deployment drops this future; without `kill_on_drop`
    // the provider would keep running unsupervised after the Stop button.
    command.kill_on_drop(true);
    // After `envs`, so an application variable can never shadow it: the compose
    // provider spawns its own `podman` children, and they only find the mounted
    // socket through `CONTAINER_HOST`.
    #[cfg(target_os = "linux")]
    command.env("CONTAINER_HOST", &state.podman_socket);
    let output = command
        .output()
        .await
        .map_err(|error| format!("Could not run podman compose: {error}"))?;
    for line in String::from_utf8_lossy(&output.stdout)
        .lines()
        .chain(String::from_utf8_lossy(&output.stderr).lines())
    {
        tracing::info!(application_id, "[compose] {line}");
    }
    if output.status.success() {
        Ok(())
    } else {
        Err(format!("Podman Compose failed: {}", tail(&output.stderr)))
    }
}

async fn project_containers(
    runtime: &crate::servers::runtime::ServerRuntime,
    project: &str,
) -> Result<Vec<String>, String> {
    let output = runtime
        .podman(&[
            "ps".into(),
            "--all".into(),
            "--filter".into(),
            format!("label=io.podman.compose.project={project}").into(),
            "--format".into(),
            "{{.Names}}".into(),
        ])
        .await
        .map_err(|error| error.to_string())?;
    let containers = output
        .stdout
        .lines()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .collect::<Vec<_>>();
    if containers.is_empty() {
        return Err("Compose created no containers".into());
    }
    Ok(containers)
}

async fn finish_candidate(
    runtime: &crate::servers::runtime::ServerRuntime,
    rollout: &crate::deployment::rollout::Rollout,
    result: Result<(), String>,
) -> Result<(), String> {
    if result
        .as_ref()
        .is_err_and(|error| !error.contains("ingress rollback failed"))
    {
        rollout.cleanup_candidate(runtime).await;
    }
    result
}

async fn run_remote(
    state: &SharedState,
    application_id: &str,
    routes: &GitRoutes,
    repo: &Path,
    compose_path: &str,
    content: &str,
    rollout: &crate::deployment::rollout::Rollout,
) -> Result<(), String> {
    if !managed_volumes::runtime_mounts(state, application_id)
        .await
        .map_err(|error| error.to_string())?
        .is_empty()
    {
        return Err("Managed-volume mounts for remote Git Compose deployments are not ready yet; detach them before deploying this application".into());
    }
    let runtime = crate::servers::runtime::ServerRuntime::for_application(state, application_id)
        .await
        .map_err(|error| error.to_string())?;
    let workspace = runtime
        .ensure_workspace(application_id)
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "Remote Git Compose workspace was not created".to_string())?;

    // Provider credentials are not copied to the slave. The clone metadata is
    // no longer needed once litepod recorded the commit, so exclude .git before
    // transferring the build context.
    let _ = std::fs::remove_dir_all(repo.join(".git"));
    runtime
        .upload_workspace_tree(application_id, repo, "repo")
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "Remote Git Compose workspace was not created".to_string())?;

    let sanitized = super::super::compose_standalone::prepare_remote_compose(content)?;
    let compose_parent = Path::new(compose_path)
        .parent()
        .unwrap_or_else(|| Path::new(""));
    let sanitized_path = repo
        .join(compose_parent)
        .join("litepod.git.remote.compose.yml");
    tokio::fs::write(&sanitized_path, sanitized)
        .await
        .map_err(|error| format!("Could not write remote Git Compose file: {error}"))?;
    let override_path = repo
        .join(compose_parent)
        .join("litepod.git.remote.override.yml");
    tokio::fs::write(&override_path, &routes.yaml)
        .await
        .map_err(|error| format!("Could not write remote Git ingress override: {error}"))?;
    // Empty when this application is linked to no database resource, in which
    // case no third file is uploaded and the command below is unchanged.
    let networks_override =
        resource_networks_override(state, application_id, content, &runtime).await?;
    let networks_path = repo
        .join(compose_parent)
        .join("litepod.git.remote.networks.yml");
    if !networks_override.is_empty() {
        tokio::fs::write(&networks_path, networks_override)
            .await
            .map_err(|error| {
                format!("Could not write remote resource network override: {error}")
            })?;
    }
    let remote_sanitized_stage = runtime
        .upload_workspace_file(
            application_id,
            &sanitized_path,
            "litepod.git.remote.compose.yml",
        )
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "Remote Git Compose file was not uploaded".to_string())?;
    let remote_override_stage = runtime
        .upload_workspace_file(
            application_id,
            &override_path,
            "litepod.git.remote.override.yml",
        )
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "Remote Git ingress override was not uploaded".to_string())?;
    let remote_sanitized =
        remote_generated_path(&workspace, compose_path, "litepod.git.remote.compose.yml")?;
    let remote_override =
        remote_generated_path(&workspace, compose_path, "litepod.git.remote.override.yml")?;
    runtime
        .remote_command(&[
            OsString::from("mv"),
            OsString::from(remote_sanitized_stage),
            OsString::from(&remote_sanitized),
        ])
        .await
        .map_err(|error| error.to_string())?;
    runtime
        .remote_command(&[
            OsString::from("mv"),
            OsString::from(remote_override_stage),
            OsString::from(&remote_override),
        ])
        .await
        .map_err(|error| error.to_string())?;
    let remote_networks = if networks_path.exists() {
        let stage = runtime
            .upload_workspace_file(
                application_id,
                &networks_path,
                "litepod.git.remote.networks.yml",
            )
            .await
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "Remote resource network override was not uploaded".to_string())?;
        let target =
            remote_generated_path(&workspace, compose_path, "litepod.git.remote.networks.yml")?;
        runtime
            .remote_command(&[
                OsString::from("mv"),
                OsString::from(stage),
                OsString::from(&target),
            ])
            .await
            .map_err(|error| error.to_string())?;
        Some(target)
    } else {
        None
    };
    let environment = decrypted_environment(state, application_id, "runtime")
        .await
        .map_err(|error| error.to_string())?;
    let env_file = crate::servers::ssh::SecretFile::write(&env_file_contents(&environment)?)
        .map_err(|error| error.to_string())?;
    let remote_env = runtime
        .upload_workspace_file(application_id, env_file.path(), "litepod.git.runtime.env")
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "Remote Git runtime environment was not uploaded".to_string())?;
    let project = &rollout.project;
    // Keep this vector closed and explicit: no user-provided Compose path can
    // reach SSH argv, and the only variable part is the optional override that
    // this deploy generated itself.
    let mut up = vec![
        OsString::from("compose"),
        OsString::from("--project-name"),
        OsString::from(project),
        OsString::from("--env-file"),
        OsString::from(remote_env),
        OsString::from("--file"),
        OsString::from(remote_sanitized),
        OsString::from("--file"),
        OsString::from(remote_override),
    ];
    if let Some(remote_networks) = remote_networks {
        up.push(OsString::from("--file"));
        up.push(OsString::from(remote_networks));
    }
    up.extend([
        OsString::from("up"),
        OsString::from("--detach"),
        OsString::from("--build"),
        OsString::from("--force-recreate"),
    ]);
    let candidate = async {
        runtime
            .podman(&up)
            .await
            .map_err(|error| format!("Remote Podman Compose failed: {error}"))?;
        let containers = project_containers(&runtime, project).await?;
        rollout
            .promote(
                state,
                application_id,
                &runtime,
                &routes.public_container,
                &routes.targets,
                &containers,
            )
            .await
    }
    .await;
    finish_candidate(&runtime, rollout, candidate).await?;
    Ok(())
}

pub async fn run(
    state: &SharedState,
    application_id: &str,
    source: &SourceConfigDto,
    repo: &Path,
) -> Result<(), String> {
    let compose_path = source
        .compose_file_path
        .as_deref()
        .ok_or_else(|| "Compose file path is missing".to_string())?;
    let service = source
        .compose_public_service
        .as_deref()
        .ok_or_else(|| "Compose public service is missing".to_string())?;
    let content = read_checkout(repo, compose_path)
        .await?
        .ok_or_else(|| format!("Compose file {compose_path} was not found"))?;
    // The repository is tenant input like the editor, checked on every deploy
    // (the first one included). A webhook carries no user, so never privileged.
    crate::deployment::compose::validate_tenant_compose(&content, false)?;
    let services = service_map(&content)?;
    let managed_services = managed_volumes::attached_compose_services(state, application_id)
        .await
        .map_err(|error| error.to_string())?;
    for managed_service in managed_services {
        if !services.contains_key(managed_service.as_str()) {
            return Err(format!(
                "Managed volume service '{managed_service}' was not found"
            ));
        }
    }
    let runtime = crate::servers::runtime::ServerRuntime::for_application(state, application_id)
        .await
        .map_err(|error| error.to_string())?;
    let rollout =
        crate::deployment::rollout::Rollout::prepare(state, application_id, &runtime, true).await?;
    if rollout.previous_exists {
        crate::deployment::rollout::validate_stateless_compose(&content)?;
    }
    let mounts = managed_volumes::runtime_mounts(state, application_id)
        .await
        .map_err(|error| error.to_string())?;
    rollout
        .check_replaceable(&runtime, !mounts.is_empty(), false)
        .await?;
    let _cleanup = rollout.cleanup_on_drop(&runtime);
    if domains::needs_default_domain(state, application_id)
        .await
        .map_err(|error| error.to_string())?
    {
        domains::generate(state, application_id)
            .await
            .map_err(|error| error.to_string())?;
    }
    let public = RouteTarget {
        service: service.to_owned(),
        port: source
            .container_port
            .and_then(|port| u16::try_from(port).ok())
            .filter(|port| *port > 0)
            .ok_or("Compose container port must be between 1 and 65535")?,
    };
    let domains = domains::list(state, application_id)
        .await
        .map_err(|e| e.to_string())?;
    let saved = proxy_routes::list(state, application_id)
        .await
        .map_err(|e| e.to_string())?;
    let routes = GitRoutes::build(
        &rollout.name,
        &public,
        domains
            .iter()
            .filter(|domain| !domain.is_local)
            .map(|domain| domain.id.as_str()),
        &saved,
        &content,
        (!runtime.is_remote()).then_some(&state.podman_network),
        runtime.is_remote() || state.dev_mode,
    )?;
    if runtime.is_remote() {
        return run_remote(
            state,
            application_id,
            &routes,
            repo,
            compose_path,
            &content,
            &rollout,
        )
        .await;
    }
    std::fs::write(repo.join("litepod.compose.override.yml"), &routes.yaml)
        .map_err(|error| format!("Could not prepare Compose override: {error}"))?;
    let managed_override_path = repo.join("litepod.managed-volumes.override.yml");
    let managed_override = managed_volumes::compose_override(state, application_id)
        .await
        .map_err(|error| error.to_string())?;
    if managed_override.is_empty() {
        let _ = std::fs::remove_file(&managed_override_path);
    } else {
        std::fs::write(&managed_override_path, managed_override)
            .map_err(|error| format!("Could not prepare managed volume override: {error}"))?;
    }
    let networks_override_path = repo.join("litepod.networks.override.yml");
    let networks_override =
        resource_networks_override(state, application_id, &content, &runtime).await?;
    if networks_override.is_empty() {
        let _ = std::fs::remove_file(&networks_override_path);
    } else {
        std::fs::write(&networks_override_path, networks_override)
            .map_err(|error| format!("Could not prepare resource network override: {error}"))?;
    }
    // `podman compose up` re-pulls only when it thinks an image is stale, so a
    // fresh `:latest` push is happily ignored. Pulling the registry images
    // ourselves beforehand makes the redeploy actually swap the container for
    // the new digest; the failure also has to fail the deploy, otherwise the
    // user is left with a stale 1.4.0 process and a green dashboard.
    super::super::compose::pull::pull_compose_images(
        &runtime,
        state,
        application_id,
        None,
        &content,
    )
    .await?;
    let candidate = async {
        compose_command(
            state,
            application_id,
            source,
            repo,
            &["up", "--detach", "--build"],
            &rollout.project,
        )
        .await?;
        let containers = project_containers(&runtime, &rollout.project).await?;
        rollout
            .promote(
                state,
                application_id,
                &runtime,
                &routes.public_container,
                &routes.targets,
                &containers,
            )
            .await
    }
    .await;
    finish_candidate(&runtime, &rollout, candidate).await?;
    Ok(())
}

pub async fn down(
    state: &SharedState,
    application_id: &str,
    source: &SourceConfigDto,
) -> Result<(), String> {
    let runtime = crate::servers::runtime::ServerRuntime::for_application(state, application_id)
        .await
        .map_err(|error| error.to_string())?;
    if runtime.is_remote() {
        let workspace = runtime
            .ensure_workspace(application_id)
            .await
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "Remote Git Compose workspace was not created".to_string())?;
        let compose_path = source
            .compose_file_path
            .as_deref()
            .ok_or_else(|| "Compose file path is missing".to_string())?;
        let remote_compose =
            remote_generated_path(&workspace, compose_path, "litepod.git.remote.compose.yml")?;
        let remote_override =
            remote_generated_path(&workspace, compose_path, "litepod.git.remote.override.yml")?;
        let args = vec![
            OsString::from("compose"),
            OsString::from("--project-name"),
            OsString::from(
                crate::deployment::rollout::active_project(state, application_id).await?,
            ),
            OsString::from("--env-file"),
            OsString::from(format!("{workspace}/litepod.git.runtime.env")),
            OsString::from("--file"),
            OsString::from(remote_compose),
            OsString::from("--file"),
            OsString::from(remote_override),
            OsString::from("down"),
            OsString::from("--remove-orphans"),
        ];
        // Keep this vector closed and explicit: no user-provided Compose path
        // or command can reach SSH argv at lifecycle time.
        runtime
            .podman(&args)
            .await
            .map_err(|error| format!("Remote Podman Compose stop failed: {error}"))?;
        return Ok(());
    }
    let repo = super::repo_dir(state, application_id);
    if !repo.exists() {
        return Ok(());
    }
    let result = compose_command(
        state,
        application_id,
        source,
        &repo,
        &["down", "--remove-orphans"],
        &crate::deployment::rollout::active_project(state, application_id).await?,
    )
    .await;
    let _ = std::fs::remove_dir_all(repo);
    result
}

pub async fn remove(
    state: &SharedState,
    application_id: &str,
    source: &SourceConfigDto,
) -> Result<(), String> {
    let runtime = crate::servers::runtime::ServerRuntime::for_application(state, application_id)
        .await
        .map_err(|error| error.to_string())?;
    if runtime.is_remote() {
        let workspace = runtime
            .ensure_workspace(application_id)
            .await
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "Remote Git Compose workspace was not created".to_string())?;
        let compose_path = source
            .compose_file_path
            .as_deref()
            .ok_or_else(|| "Compose file path is missing".to_string())?;
        let remote_compose =
            remote_generated_path(&workspace, compose_path, "litepod.git.remote.compose.yml")?;
        let remote_override =
            remote_generated_path(&workspace, compose_path, "litepod.git.remote.override.yml")?;
        runtime
            .podman(&[
                OsString::from("compose"),
                OsString::from("--project-name"),
                OsString::from(
                    crate::deployment::rollout::active_project(state, application_id).await?,
                ),
                OsString::from("--env-file"),
                OsString::from(format!("{workspace}/litepod.git.runtime.env")),
                OsString::from("--file"),
                OsString::from(remote_compose),
                OsString::from("--file"),
                OsString::from(remote_override),
                OsString::from("down"),
                OsString::from("--remove-orphans"),
                OsString::from("--volumes"),
            ])
            .await
            .map_err(|error| format!("Remote Podman Compose removal failed: {error}"))?;
        return Ok(());
    }
    let repo = super::repo_dir(state, application_id);
    if !repo.exists() {
        return Ok(());
    }
    let result = compose_command(
        state,
        application_id,
        source,
        &repo,
        &["down", "--remove-orphans", "--volumes"],
        &crate::deployment::rollout::active_project(state, application_id).await?,
    )
    .await;
    let _ = std::fs::remove_dir_all(repo);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn git_routes_preserve_public_and_isolate_other_services() {
        let public = RouteTarget {
            service: "web".into(),
            port: 3000,
        };
        let routes = ["api-1", "api-2"].map(|id| ComposeProxyRouteDto {
            domain_id: id.into(),
            application_id: "app".into(),
            service: "backend".into(),
            container_port: 8080,
        });
        let content = "services:\n  web: {}\n  backend: {}\n  db: {}\n";
        let build = |content: &str, network| {
            GitRoutes::build(
                "app-release-123456abcdef",
                &public,
                ["web-1", "api-1", "api-2"],
                &routes,
                content,
                network,
                true,
            )
        };
        let listed = build(
            "services: {web: {}, backend: {networks: [internal]}}",
            Some("proxy"),
        )
        .unwrap();
        let yaml: serde_yaml::Value = serde_yaml::from_str(&listed.yaml).unwrap();
        assert_eq!(yaml["services"]["backend"]["networks"][0], "litepod_proxy");
        let local = build(content, Some("proxy")).unwrap();
        assert_eq!(
            local.targets[0],
            (
                "web-1".into(),
                "app-release-123456abcdef-public".into(),
                3000
            )
        );
        assert_eq!(
            local.targets[1],
            (
                "api-1".into(),
                "app-release-123456abcdef-svc-backend".into(),
                8080
            )
        );
        let yaml: serde_yaml::Value = serde_yaml::from_str(&local.yaml).unwrap();
        assert_eq!(yaml["networks"]["litepod_proxy"]["name"], "proxy");
        // podman-compose 1.3 rejects a service network missing at the top level.
        assert!(yaml["networks"]["default"].is_mapping());
        let declared = build(&format!("{content}networks:\n  default:\n"), Some("proxy")).unwrap();
        let yaml_declared: serde_yaml::Value = serde_yaml::from_str(&declared.yaml).unwrap();
        assert!(yaml_declared["networks"].get("default").is_none());
        assert!(yaml["services"].get("db").is_none());
        assert!(yaml["services"]["backend"]["networks"]["default"].is_mapping());
        assert!(yaml["services"]["backend"]["ports"].is_sequence());
        assert_eq!(
            yaml["services"]["backend"]["container_name"],
            local.targets[1].1
        );
        assert_eq!(
            yaml["services"]["web"]["networks"]["litepod_proxy"]["aliases"][0],
            "app-release-123456abcdef"
        );
        let remote = build(content, None).unwrap();
        assert_eq!(remote.targets, local.targets);
        assert!(!remote.yaml.contains("litepod_proxy"));
        assert_eq!(remote.yaml.matches("127.0.0.1::8080/tcp").count(), 1);
        assert!(remote.yaml.contains("127.0.0.1::3000/tcp"));
        assert!(build("services: {web: {}}", None).is_err());
        assert!(build("services: {backend: {}}", None).is_err());
        assert!(build("services: [bad]", None).is_err());
        let same_port = RouteTarget {
            service: "web".into(),
            port: 8080,
        };
        assert!(
            GitRoutes::build(
                "candidate",
                &same_port,
                ["api-1"],
                &routes,
                content,
                None,
                true
            )
            .is_err()
        );
        assert!(
            GitRoutes::build(
                "candidate",
                &same_port,
                ["api-1"],
                &routes,
                content,
                Some("proxy"),
                false
            )
            .is_ok()
        );
    }

    #[test]
    fn remote_compose_path_rejects_traversal() {
        assert!(validate_compose_path("./compose.yml").is_ok());
        assert!(validate_compose_path("../compose.yml").is_err());
        assert_eq!(
            remote_generated_path(
                ".local/share/litepod/apps/a",
                "infra/compose.yml",
                "litepod.git.remote.compose.yml"
            )
            .unwrap(),
            ".local/share/litepod/apps/a/repo/infra/litepod.git.remote.compose.yml"
        );
    }
}
