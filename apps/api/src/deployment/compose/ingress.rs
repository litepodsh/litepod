use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use serde_json::{Value, json};

/// Only explicitly routed services join the shared proxy network. Remote
/// ingress uses loopback bindings instead, and development can use both.
#[derive(Default, Serialize)]
pub(crate) struct IngressOverride {
    services: BTreeMap<String, ServiceOverride>,
    #[serde(skip_serializing_if = "Option::is_none")]
    networks: Option<Value>,
}

#[derive(Default, Serialize)]
pub(crate) struct ServiceOverride {
    container_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    networks: Option<Value>,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    ports: BTreeSet<String>,
}

impl IngressOverride {
    pub fn new(network: Option<&str>) -> Self {
        Self {
            networks: network
                .map(|name| json!({"litepod_proxy": {"external": true, "name": name}})),
            ..Self::default()
        }
    }

    /// A service that names `default` needs it declared at the top level too:
    /// podman-compose 1.3 only creates it by itself when no other network is.
    pub fn declare_default_network(&mut self) {
        if let Some(networks) = &mut self.networks {
            networks["default"] = json!({});
        }
    }

    pub fn service(
        &mut self,
        name: &str,
        container: String,
        alias: Option<&str>,
    ) -> &mut ServiceOverride {
        self.services
            .entry(name.to_owned())
            .or_insert_with(|| ServiceOverride {
                container_name: container,
                networks: alias.map(|alias| json!({"litepod_proxy": {"aliases": [alias]}})),
                ..ServiceOverride::default()
            })
    }

    pub fn render(&self) -> Result<String, String> {
        serde_yaml::to_string(self)
            .map_err(|error| format!("Could not render ingress override: {error}"))
    }
}

impl ServiceOverride {
    pub fn preserve_networks(&mut self, original: &serde_yaml::Value) {
        if original.is_sequence() {
            // podman-compose only merges lists with lists. Caddy dials container_name.
            self.networks = Some(json!(["litepod_proxy"]));
        } else if original.is_null()
            && let Some(networks) = &mut self.networks
        {
            // Explicit proxy membership would otherwise detach the service from its peers.
            networks["default"] = json!({});
        }
    }

    pub fn publish(&mut self, host_port: u16, container_port: u16) {
        let host = if host_port == 0 {
            String::new()
        } else {
            host_port.to_string()
        };
        self.ports
            .insert(format!("127.0.0.1:{host}:{container_port}/tcp"));
    }
}
