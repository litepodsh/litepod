//! Keep the published port separate from the API. The updater starts the new
//! API before retiring the old one, so they cannot both bind the same host port.
use crate::{
    dtos::response::AppError, podman::podman_socket::podman_client, state::state::SharedState,
};
use podman_api::{
    models,
    opts::{ContainerCreateOpts, ContainerDeleteOpts, ContainerRestartPolicy},
};
use std::{sync::Arc, time::Duration};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::Semaphore,
};

const LABEL: &str = "sh.litepod.ssh-gateway";

#[tokio::main(flavor = "current_thread")]
pub async fn run(api: String) -> std::io::Result<()> {
    let listener = TcpListener::bind(("0.0.0.0", 2222)).await?;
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
                TcpStream::connect((api.as_str(), 2222)),
            )
            .await
            {
                let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
            }
        });
    }
}

fn options(name: &str, image: &str, api: &str, network: &str) -> ContainerCreateOpts {
    ContainerCreateOpts::builder()
        .name(name)
        .image(image)
        .entrypoint(["/app/api"])
        .command(["ssh-gateway", api])
        .labels([(LABEL, api)])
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
            container_port: Some(2222),
            host_port: Some(2222),
            host_ip: None,
            protocol: Some("tcp".into()),
            range: None,
        }])
        .build()
}

pub async fn configure(state: &SharedState, enable: bool) -> Result<(), AppError> {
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
    let id = if gateway.exists().await.map_err(error)? {
        let info = gateway.inspect().await.map_err(error)?;
        if info
            .config
            .and_then(|c| c.labels)
            .and_then(|labels| labels.get(LABEL).cloned())
            .as_ref()
            != Some(api)
        {
            return Err(AppError::ResourceInUse(format!(
                "Container {name} already exists"
            )));
        }
        if enable && info.state.is_some_and(|s| s.running == Some(true)) {
            return Ok(());
        }
        info.id.ok_or(AppError::ResourceNotFound)?
    } else {
        if !enable {
            return Ok(());
        }
        let image = containers
            .get(api)
            .inspect()
            .await
            .map_err(error)?
            .image
            .ok_or(AppError::ResourceNotFound)?;
        created = true;
        containers
            .create(&options(&name, &image, api, &state.podman_network))
            .await
            .map_err(error)?
            .id
    };
    let owned = containers.get(&id);
    if !enable {
        return owned
            .delete(&ContainerDeleteOpts::builder().force(true).build())
            .await
            .map_err(error);
    }
    if let Err(e) = owned.start(None).await {
        if created {
            let _ = owned.remove().await;
        }
        return Err(AppError::ResourceInUse(format!(
            "Could not publish TCP 2222: {e}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn gateway_only_forwards_the_receiver_port_without_api_secrets() {
        let opts = super::options("gateway", "image", "litepod-api", "litepod-network");
        let opts: serde_json::Value = serde_json::from_str(&opts.serialize().unwrap()).unwrap();
        assert_eq!(opts["portmappings"][0]["host_port"], 2222);
        assert_eq!(
            opts["command"],
            serde_json::json!(["ssh-gateway", "litepod-api"])
        );
        assert!(opts.get("mounts").is_none() && opts.get("env").is_none());
    }
}
