//! The portable project file. Everything here is instance-neutral: no IDs, no
//! servers, no SSH keys, no provider credentials. Secret values only ever appear
//! sealed with the exporter's passphrase (`Secrets::Encrypted`) or not at all.

use serde::{Deserialize, Serialize};

use crate::deployment::compose::domain_markers::CatalogPort;
use crate::deployment::compose::store::PortMapping;
use crate::dtos::health_check::UpdateHealthCheckRequest;

pub const FORMAT: &str = "litepod.project";
pub const VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectArchive {
    pub format: String,
    pub version: u32,
    pub exported_at: i64,
    /// `self_hosted` or `cloud`, the edition the file came from.
    pub edition: String,
    pub secrets: Secrets,
    pub project: ArchivedProject,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Secrets {
    /// Values were left out; only names travel.
    Placeholders,
    /// Values are sealed with a key derived from a passphrase. `check` seals a
    /// known string so a wrong passphrase is reported before anything is created.
    Encrypted { salt: String, check: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchivedProject {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub environments: Vec<ArchivedEnvironment>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchivedEnvironment {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub is_production: bool,
    pub applications: Vec<ArchivedApplication>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchivedApplication {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub template_kind: Option<String>,
    pub source: ArchivedSource,
    #[serde(default)]
    pub catalog: Option<ArchivedCatalog>,
    #[serde(default)]
    pub compose: Option<ArchivedCompose>,
    #[serde(default)]
    pub variables: Vec<ArchivedVariable>,
    #[serde(default)]
    pub domains: Vec<ArchivedDomain>,
    #[serde(default)]
    pub health_check: Option<UpdateHealthCheckRequest>,
    /// Names of database resources in the same environment this app is linked to.
    #[serde(default)]
    pub links: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ArchivedSource {
    pub deploy_type: String,
    pub build_method: String,
    pub git_url: Option<String>,
    pub git_branch: Option<String>,
    /// The provider the repository was linked through; re-matched by type and host.
    pub git_provider: Option<ArchivedGitProvider>,
    #[serde(default)]
    pub auto_deploy: bool,
    pub watch_paths: Option<String>,
    pub dockerfile_path: Option<String>,
    pub compose_file_path: Option<String>,
    pub compose_public_service: Option<String>,
    pub container_port: Option<i64>,
    pub railpack_project_path: Option<String>,
    pub railpack_start_command: Option<String>,
    pub image_url: Option<String>,
    pub restart_policy: Option<String>,
    pub build_cpu_cores: Option<f64>,
    pub build_memory_mib: Option<i64>,
    pub build_swap_mib: Option<i64>,
    #[serde(default)]
    pub clean_build: bool,
    pub runtime_cpu_cores: Option<f64>,
    pub runtime_memory_mib: Option<i64>,
    /// The source was an uploaded ZIP, which is not carried in the file.
    #[serde(default)]
    pub source_upload: bool,
    pub registry_username: Option<String>,
    /// Sealed; `None` in placeholder mode.
    pub registry_password: Option<String>,
    pub git_username: Option<String>,
    /// Sealed; `None` in placeholder mode.
    pub git_password: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchivedGitProvider {
    pub name: String,
    pub provider_type: String,
    pub host_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchivedCatalog {
    pub template_id: String,
    pub icon_url: Option<String>,
    pub primary_port: Option<u16>,
    #[serde(default)]
    pub ports: Vec<CatalogPort>,
    #[serde(default)]
    pub requires_https: bool,
    #[serde(default)]
    pub url_persisted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchivedCompose {
    pub content: String,
    #[serde(default)]
    pub port_mappings: Vec<PortMapping>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchivedVariable {
    /// `runtime` or `build`.
    pub scope: String,
    pub name: String,
    /// Sealed; `None` in placeholder mode.
    pub value: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchivedDomain {
    pub host: String,
    pub port: i64,
    #[serde(default)]
    pub https: bool,
    #[serde(default = "yes")]
    pub https_redirect: bool,
    #[serde(default)]
    pub is_primary: bool,
    pub path: Option<String>,
    /// `http` or `grpc`; archives from before gRPC domains have none.
    #[serde(default)]
    pub protocol: Option<String>,
}

fn yes() -> bool {
    true
}
