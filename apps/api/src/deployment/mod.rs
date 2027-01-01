pub mod basic_auth;
pub mod boot;
pub mod caddy_admin;
pub mod certificates;
pub mod compose;
pub mod compose_retention;
pub mod compose_standalone;
pub mod deploy_hook;
pub mod dns_validation;
pub mod domains;
pub mod error_page;
pub mod git;
pub mod history;
pub mod http_redirect;

pub mod image;
pub mod log_buffer;
pub mod log_filter;
pub mod maintenance;
pub mod maintenance_companion;
#[cfg(test)]
mod maintenance_companion_guard;
pub mod managed_volumes;
pub mod manual_routes;
pub mod network_observability;
pub mod operations;
pub mod previews;
pub mod queue;
pub mod relocation;
pub mod replicas;
pub mod resource_networks;
pub mod rollout;
pub mod runtime_endpoints;
pub(crate) mod secret_providers;
pub mod source;
pub mod source_archive;
pub mod static_deploy;

pub use operations::*;
