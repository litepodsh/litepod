//! Everything the assistant may do, and nothing else.
//!
//! These two lists are the whole allowlist. The tool definitions the model sees
//! are built from them, a call naming anything else is refused, and a pending
//! proposal is checked against them again when someone confirms it. They live
//! in code on purpose: no setting, request or account can widen them, only a
//! release can. To take something away from the assistant, delete its line.

/// The `get` resources the assistant may read.
pub const RESOURCES: &[&str] = &[
    "organizations",
    "projects",
    "environments",
    "applications",
    "environment",
    "deployments",
    "wait",
    "wait_deployment",
    "deployment_logs",
    "containers",
    "container_logs",
    "source",
    "source_archive",
    "previews",
    "domains",
    "servers",
    "usage",
    "git_providers",
    "repositories",
    "url",
    "web_search",
    "compose",
    "templates",
    "template",
    "instance_update",
    "registries",
];

/// The `exec` actions the assistant may propose.
pub const ACTIONS: &[&str] = &[
    "set_environment_variable",
    "delete_environment_variable",
    "redeploy",
    "start",
    "stop",
    "restart",
    "rollback",
    "set_compose_file",
    "update_application",
    "set_source",
    "add_domain",
    "update_domain",
    "delete_domain",
    "set_maintenance",
    "set_previews",
    "create_project",
    "create_application",
    "update_project",
    "delete_project",
    "delete_application",
    "deploy_static_site",
    "create_from_template",
    "deploy_compose",
    "deploy_zip",
    "deploy_repository",
    "link_database",
    "set_build_server",
    "move_application",
    "update_instance",
];

pub fn resource_allowed(resource: &str) -> bool {
    RESOURCES.contains(&resource)
}

pub fn action_allowed(action: &str) -> bool {
    ACTIONS.contains(&action)
}

/// The `exec` actions the MCP endpoint runs on the spot instead of storing.
///
/// Only there, never in the in-app chat: an MCP client asks its human before a
/// destructive tool call, and `start` and `stop` undo each other.
/// `update_instance` is instance-wide, not an organization's: it has no
/// proposal to store, only a sysadmin can run it, and it goes through the same
/// checks as the System info button. Everything else is proposed and then
/// confirmed by the MCP endpoint itself (`mcp_auto_confirm`).
pub const MCP_DIRECT: &[&str] = &["start", "stop", "update_instance"];

pub fn mcp_direct(action: &str) -> bool {
    MCP_DIRECT.contains(&action)
}

/// Whether the MCP endpoint confirms this `exec` action itself, as the token's
/// user, right after proposing it: every allowed action that does not already
/// run directly, deletes included. Nobody approves MCP changes in Litepod; the
/// agent's own client asks its human before a tool call (`exec` is advertised as
/// destructive), and the audit log keeps every step.
///
/// Confirming goes through the same `actions::confirm` as a person's click, so
/// validation and permissions are unchanged. A `deploy_static_site`, `deploy_zip`
/// or icon whose file was not sent inline applies when its upload lands
/// (`actions::confirm_mcp_upload`): there is nothing to apply before that.
pub fn mcp_auto_confirm(action: &str) -> bool {
    action_allowed(action) && !mcp_direct(action)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_mcp_runs_directly_is_a_subset_of_the_allowlist() {
        for action in MCP_DIRECT {
            assert!(
                action_allowed(action),
                "{action} must also be an allowed action"
            );
        }
        assert_eq!(
            MCP_DIRECT,
            &["start", "stop", "update_instance"],
            "widening this is a security decision"
        );
        assert!(!mcp_direct("redeploy"));
        assert!(!mcp_direct("delete_project"));
        // Maintenance mode is reachable over MCP the same way as any other
        // change: auto-confirmed as the token's user, never run on the spot.
        assert!(action_allowed("set_maintenance"));
        assert!(!mcp_direct("set_maintenance"));
        assert!(mcp_auto_confirm("set_maintenance"));
    }

    #[test]
    fn mcp_confirms_every_allowed_action_it_does_not_run_directly() {
        for action in ACTIONS {
            assert_eq!(mcp_auto_confirm(action), !mcp_direct(action), "{action}");
        }
        assert!(action_allowed("delete_application"));
        assert!(mcp_auto_confirm("delete_application"));
        assert!(!mcp_direct("delete_application"));
        assert!(!mcp_auto_confirm("run_shell"));
    }

    #[test]
    fn nothing_outside_the_lists_is_allowed() {
        assert!(!action_allowed("run_shell"));
        assert!(!action_allowed("redeploy_application"));
        assert!(!resource_allowed("secrets"));
    }
}
