use anyhow::{Result, bail};
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [mode, bind, services @ ..] if mode == "panel" => {
            litepod_relay::panel(
                bind.parse()?,
                services
                    .iter()
                    .map(|s| s.parse())
                    .collect::<Result<Vec<_>, _>>()?,
            )
            .await
        }
        [mode, endpoint, ports @ ..] if mode == "agent" => {
            litepod_relay::agent(
                endpoint.parse()?,
                ports
                    .iter()
                    .map(|s| s.parse())
                    .collect::<Result<Vec<_>, _>>()?,
            )
            .await
        }
        _ => bail!("panel WG_BIND SERVICE_BIND... | agent WG_ENDPOINT LOOPBACK_PORT..."),
    }
}
