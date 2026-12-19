//! Keep the published port separate from the API. The updater starts the new
//! API before retiring the old one, so they cannot both bind the same host port.
use crate::{
    dtos::response::AppError, podman::podman_socket::podman_client, state::state::SharedState,
};
use podman_api::{
    models,
    opts::{ContainerCreateOpts, ContainerDeleteOpts, ContainerListOpts, ContainerRestartPolicy},
};
use std::{sync::Arc, time::Duration};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::Semaphore,
};

const LABEL: &str = "sh.litepod.ssh-gateway";
// Gateways created before the port was configurable have no label and publish 2222.
const PORT_LABEL: &str = "sh.litepod.ssh-gateway.port";

#[tokio::main(flavor = "current_thread")]
pub async fn run(api: String, port: u16) -> std::io::Result<()> {
    let listener = TcpListener::bind(("0.0.0.0", port)).await?;
    let slots = Arc::new(Semaphore::new(512));
    loop {
        let (mut client, _) = listener.accept().await?;
        let Ok(slot) = slots.clone().try_acquire_owned() else {
            continue;
        };
        let api = api.clone();
        tokio::spawn(async move {
            let _slot = slot;
            if let Ok(Ok(mut upstream)) = tokio::time::timeout(
                Duration::from_secs(10),
                TcpStream::connect((api.as_str(), port)),
            )
            .await
            {
                let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
            }
        });
    }
}

fn options(name: &str, image: &str, api: &str, network: &str, port: u16) -> ContainerCreateOpts {
    ContainerCreateOpts::builder()
        .name(name)
        .image(image)
        .entrypoint(["/app/api"])
        .command(["ssh-gateway", api, &port.to_string()])
        .labels([(LABEL, api.to_owned()), (PORT_LABEL, port.to_string())])
        .user("65534:65534")
        .read_only_fs(true)
        .drop_capabilities(["ALL"])
        .restart_policy(ContainerRestartPolicy::UnlessStopped)
        .net_namespace(models::Namespace {
            nsmode: Some("bridge".into()),
            value: None,
        })
        .networks([(
            network.to_owned(),
            models::PerNetworkOptions {
                aliases: None,
                interface_name: None,
                static_ips: None,
                static_mac: None,
            },
        )])
        .portmappings([models::PortMapping {
            container_port: Some(port),
            host_port: Some(port),
            host_ip: None,
            protocol: Some("tcp".into()),
            range: None,
        }])
        .build()
}

/// Names the container already publishing `port`, so the error says what to move.
async fn holder(podman: &podman_api::Podman, port: u16) -> Option<String> {
    podman
        .containers()
        .list(&ContainerListOpts::builder().build())
        .await
        .ok()?
        .into_iter()
        .find(|c| {
            c.ports.iter().flatten().any(|p| {
                p.host_port.is_some_and(|start| {
                    (start..=start.saturating_add(p.range.unwrap_or(1).saturating_sub(1)))
                        .contains(&port)
                })
            })
        })
        .and_then(|c| c.names?.into_iter().next())
}

/// `Some(port)` publishes the receiver on that host port; `None` removes the gateway.
pub async fn configure(state: &SharedState, port: Option<u16>) -> Result<(), AppError> {
    // Native installations already listen in the host network namespace.
    if state.stack_env_file.is_none()
        && (state.dev_mode || !std::path::Path::new("/run/.containerenv").exists())
    {
        return Ok(());
    }
    let podman = podman_client(state)?;
    let api = &state.container_name;
    let name = format!("{api}-ssh-gateway");
    let containers = podman.containers();
    let gateway = containers.get(&name);
    let error = |e: podman_api::Error| AppError::InternalError(format!("Reverse SSH gateway: {e}"));
    let mut created = false;
    let mut existing = None;
    if gateway.exists().await.map_err(error)? {
        let info = gateway.inspect().await.map_err(error)?;
        let labels = info.config.and_then(|c| c.labels).unwrap_or_default();
        if labels.get(LABEL) != Some(api) {
            return Err(AppError::ResourceInUse(format!(
                "Container {name} already exists"
            )));
        }
        let published = labels
            .get(PORT_LABEL)
            .map_or(Some(2222), |p| p.parse::<u16>().ok());
        let id = info.id.ok_or(AppError::ResourceNotFound)?;
        if port.is_some() && published == port {
            if info.state.is_some_and(|s| s.running == Some(true)) {
                return Ok(());
            }
            existing = Some(id);
        } else {
            containers
                .get(&id)
                .delete(&ContainerDeleteOpts::builder().force(true).build())
                .await
                .map_err(error)?;
        }
    }
    let Some(port) = port else {
        return Ok(());
    };
    let id = if let Some(id) = existing {
        id
    } else {
        let image = containers
            .get(api)
            .inspect()
            .await
            .map_err(error)?
            .image
            .ok_or(AppError::ResourceNotFound)?;
        created = true;
        containers
            .create(&options(&name, &image, api, &state.podman_network, port))
            .await
            .map_err(error)?
            .id
    };
    let owned = containers.get(&id);
    if let Err(e) = owned.start(None).await {
        if created {
            let _ = owned.remove().await;
        }
        return Err(AppError::ResourceInUse(match holder(&podman, port).await {
            Some(other) => format!(
                "TCP {port} is already published by container {}. Choose another reverse SSH port or move that container",
                other.trim_start_matches('/')
            ),
            None => format!("Could not publish TCP {port}: {e}"),
        }));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn gateway_only_forwards_the_receiver_port_without_api_secrets() {
        let opts = super::options("gateway", "image", "litepod-api", "litepod-network", 7022);
        let opts: serde_json::Value = serde_json::from_str(&opts.serialize().unwrap()).unwrap();
        assert_eq!(opts["portmappings"][0]["host_port"], 7022);
        assert_eq!(opts["portmappings"][0]["container_port"], 7022);
        assert_eq!(
            opts["command"],
            serde_json::json!(["ssh-gateway", "litepod-api", "7022"])
        );
        assert_eq!(opts["labels"][super::PORT_LABEL], "7022");
        assert!(opts.get("mounts").is_none() && opts.get("env").is_none());
    }
}
